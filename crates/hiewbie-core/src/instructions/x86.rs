use crate::references::{InstructionReference, PointerProbeBudget, ReferenceKind};
use iced_x86::{
    Code, ConstantOffsets, Decoder, DecoderError, DecoderOptions, EncodingKind, FlowControl,
    FormatMnemonicOptions, Formatter, FormatterOutput, FormatterTextKind, Instruction,
    IntelFormatter, MemorySizeOptions, Mnemonic, OpCodeOperandKind, OpKind, Register,
};

use super::{
    AddressOperand, BranchTarget, DecodeMode, DecodeStatus, DecodedInstruction, InstructionProfile,
    MAX_INSTRUCTION_BYTES, ReturnAddress, TextBuffer, WordBranch, X86CsBranchSlot, X86FarBranch,
    fallback, fallback_span, fallback_with_reason, instruction,
};
use crate::formats::{DosAddress, Executable, FileRange, NeAddress, VirtualAddress};
use crate::{Error, FileOffset};

mod catalog;
mod hiew;

impl FormatterOutput for TextBuffer {
    fn write(&mut self, text: &str, _kind: FormatterTextKind) {
        self.append(text);
    }
}

pub(super) fn describe(instruction: &DecodedInstruction, mode: DecodeMode) -> Option<String> {
    let decoded = Decoder::with_ip(
        mode.bitness(),
        instruction.bytes(),
        instruction.address.get(),
        DecoderOptions::NONE,
    )
    .decode();
    if decoded.is_invalid() {
        return None;
    }
    use iced_x86::{Code, FlowControl, OpKind};
    if decoded.mnemonic() == Mnemonic::Mov
        && decoded.op0_kind() == OpKind::Register
        && let Ok(value) = decoded.try_immediate(1)
    {
        return Some(format!("Writes {value} to {:?}.", decoded.op0_register()));
    }
    let text = match decoded.code() {
        Code::Retnw | Code::Retnw_imm16 => "Returns using a 16-bit offset from the stack.",
        Code::Retnd | Code::Retnd_imm16 => "Returns using a 32-bit offset from the stack.",
        Code::Retnq | Code::Retnq_imm16 => "Returns using a 64-bit address from the stack.",
        _ => match decoded.flow_control() {
            FlowControl::Call | FlowControl::IndirectCall
                if decoded.mnemonic() == Mnemonic::Call =>
            {
                "Saves the return address on the stack and calls the destination."
            }
            FlowControl::UnconditionalBranch | FlowControl::IndirectBranch
                if decoded.mnemonic() == Mnemonic::Jmp =>
            {
                "Branches to the destination."
            }
            FlowControl::ConditionalBranch
                if decoded.condition_code() != iced_x86::ConditionCode::None =>
            {
                "Branches if the condition flags match."
            }
            _ if decoded.mnemonic() == Mnemonic::Nop => "Performs no operation.",
            _ => return None,
        },
    };
    Some(text.to_owned())
}

fn intel_formatter() -> IntelFormatter {
    let mut formatter = IntelFormatter::new();
    let options = formatter.options_mut();
    options.set_hex_prefix("0x");
    options.set_hex_suffix("");
    options.set_uppercase_hex(false);
    options.set_small_hex_numbers_in_decimal(false);
    formatter
}

/// Assembler text that comes from the encoded operands.
pub(crate) enum X86Source {
    Vex(String),
    Legacy(String),
}

/// Prefill VEX instructions and SSE comparisons from their encoded operands.
/// A RIP-relative memory operand has its address. No other form counts from EIP,
/// so such an operand keeps the register and the displacement.
pub(crate) fn x86_assembly_source(
    mode: DecodeMode,
    instruction: &DecodedInstruction,
) -> Option<X86Source> {
    let bytes = instruction.bytes();
    let decoded = Decoder::with_ip(
        mode.bitness(),
        bytes,
        instruction.address.get(),
        DecoderOptions::NONE,
    )
    .decode();
    let encoding = decoded.encoding();
    let comparison = matches!(
        (encoding, decoded.mnemonic()),
        (
            EncodingKind::Legacy,
            Mnemonic::Cmpps | Mnemonic::Cmppd | Mnemonic::Cmpss | Mnemonic::Cmpsd
        ) | (
            EncodingKind::VEX,
            Mnemonic::Vcmpps | Mnemonic::Vcmppd | Mnemonic::Vcmpss | Mnemonic::Vcmpsd
        )
    );
    if decoded.is_invalid()
        || decoded.len() != bytes.len()
        || (!comparison && encoding != EncodingKind::VEX && !decoded.is_ip_rel_memory_operand())
    {
        return None;
    }
    let mut formatter = intel_formatter();
    let from_eip = decoded.memory_base() == Register::EIP;
    formatter.options_mut().set_rip_relative_addresses(from_eip);
    // IntelFormatter uses a comparison alias only when the full immediate has
    // a name. The numeric fallback preserves any stored high predicate bits.
    formatter.options_mut().set_use_pseudo_ops(comparison);
    let mut text = TextBuffer::new();
    let destination = decoded.op0_register();
    if destination.is_gpr64()
        && matches!(
            decoded.mnemonic(),
            Mnemonic::Vmovmskps | Mnemonic::Vmovmskpd
        )
    {
        // IntelFormatter uses the 32-bit spelling even for the encoded W=1
        // form. The assembler uses the register width to select that form.
        format_register_destination(&mut formatter, &decoded, destination, &mut text);
    } else {
        formatter.format(&decoded, &mut text);
    }
    let text = text.finish();
    Some(if encoding == EncodingKind::VEX {
        X86Source::Vex(text)
    } else {
        X86Source::Legacy(text)
    })
}

fn format_register_destination(
    formatter: &mut IntelFormatter,
    instruction: &Instruction,
    destination: Register,
    text: &mut TextBuffer,
) {
    formatter.format_mnemonic(instruction, text);
    text.append(" ");
    text.append(formatter.format_register(destination));
    text.append(",");
    let _ = formatter.format_operand(instruction, text, 1);
}

pub(super) fn decode(
    bytes: &[u8],
    address: VirtualAddress,
    profile: InstructionProfile,
) -> DecodedInstruction {
    let mode = profile.mode;
    if let Some(row) = hiew::fixed_row(bytes, profile) {
        let bytes = &bytes[..row.length];
        if row.operands.is_some()
            && !instruction_span_fits(mode, address, row.length)
            && let Some(reason) = address_span_diagnostic(mode, address)
        {
            return fallback_with_reason(bytes, address, DecodeStatus::Unsupported, reason);
        }
        return instruction(bytes, address, row.text(), row.status, None);
    }
    let mut scratch = [0; MAX_INSTRUCTION_BYTES];
    let (mut decoder, prefix) = decoder_at(bytes, address.get(), profile, &mut scratch);
    let decoded = decoder.decode();
    let length = decoded.len() + prefix.ignored;
    let error = decoder.last_error();
    let recovered = hiew::reserved_3dnow(bytes, address.get(), profile, length, error);
    let reserved_3dnow = recovered.is_some();
    let decoded = recovered.map_or(decoded, |(operands, _)| operands);
    if decoded.is_invalid() || decoded.len() == 0 || length > bytes.len() {
        return match refusal(bytes, address, profile, error) {
            Refusal::Undefined(length, text) => instruction(
                &bytes[..length],
                address,
                text.to_owned(),
                DecodeStatus::InvalidEncoding,
                None,
            ),
            Refusal::Cut => fallback_span(bytes, address, DecodeStatus::Truncated),
            Refusal::Other(status) => fallback(bytes, address, mode, status),
        };
    }
    if let Some(message) = prefix.rejection {
        return instruction(
            &bytes[..length],
            address,
            message.to_owned(),
            DecodeStatus::InvalidEncoding,
            None,
        );
    }
    let length = if decoded.mnemonic() == Mnemonic::Nop {
        hiew::prefixed_nop_length(bytes, length, profile)
    } else {
        length
    };
    let source_fits = instruction_span_fits(mode, address, length);
    if !source_fits && let Some(reason) = address_span_diagnostic(mode, address) {
        return fallback_with_reason(&bytes[..length], address, DecodeStatus::Unsupported, reason);
    }
    let mut formatter = intel_formatter();
    if profile.hiew_x86
        && (mode == DecodeMode::X86_32 && decoded.mnemonic() == Mnemonic::Bound
            || matches!(
                decoded.code(),
                Code::Cvtsi2sd_xmm_rm32 | Code::Cvtsi2ss_xmm_rm32
            ))
    {
        formatter
            .options_mut()
            .set_memory_size_options(MemorySizeOptions::Never);
    }
    let mut text = TextBuffer::new();
    if profile.hiew_x86
        && matches!(
            decoded.mnemonic(),
            Mnemonic::Pclmulqdq
                | Mnemonic::Vpclmulqdq
                | Mnemonic::Faddp
                | Mnemonic::Fmulp
                | Mnemonic::Fsubp
                | Mnemonic::Fsubrp
                | Mnemonic::Fdivp
                | Mnemonic::Fdivrp
        )
    {
        // HIEW shows the immediate or stack operands even for pseudo-op encodings.
        formatter.options_mut().set_use_pseudo_ops(false);
    }
    let mut displayed = hiew::display_instruction(decoded, profile, bytes);
    if profile.hiew_x86 && displayed.segment_prefix() != Register::None {
        // HIEW writes each stored prefix in front of the memory operand, also
        // the default segment and one that long mode ignores.
        formatter
            .options_mut()
            .set_always_show_segment_register(true);
    }
    if let Some(waiting_code) = prefix.waiting_code {
        displayed.set_code(waiting_code);
        formatter
            .options_mut()
            .set_memory_size_options(MemorySizeOptions::Never);
    }
    if profile.hiew_x86 && displayed.has_lock_prefix() {
        if prefix.display_only_lock || displayed.has_xacquire_prefix() {
            displayed.set_has_xacquire_prefix(false);
        }
        if prefix.display_only_lock || displayed.has_xrelease_prefix() {
            displayed.set_has_xrelease_prefix(false);
        }
    }
    // IntelFormatter spells both Group 2 shift selectors SHL.
    let mnemonic = prefix
        .mnemonic
        .or((profile.hiew_x86 && displayed.mnemonic() == Mnemonic::Sal).then_some("sal"));
    let unknown_mmx_source = hiew::d3now_unknown_source(&bytes[..length], &decoded, profile);
    if reserved_3dnow || unknown_mmx_source {
        if reserved_3dnow {
            text.append("#3D");
        } else {
            formatter.format_mnemonic(&displayed, &mut text);
        }
        text.append(" ");
        if unknown_mmx_source {
            let _ = formatter.format_operand(&displayed, &mut text, 0);
            text.append(",mm?");
        } else {
            formatter.format_all_operands(&displayed, &mut text);
        }
    } else if let Some(destination) =
        hiew::wide_mask_destination(&bytes[..length], &decoded, profile)
    {
        format_register_destination(&mut formatter, &displayed, destination, &mut text);
    } else if let Some((destination, source)) = hiew::selector_operands(&decoded, profile) {
        formatter.format_mnemonic(&displayed, &mut text);
        text.append(" ");
        text.append(formatter.format_register(destination));
        text.append(",");
        text.append(formatter.format_register(source));
    } else if profile.hiew_x86
        && displayed.segment_prefix() == Register::DS
        && (displayed.is_jmp_near_indirect() || displayed.is_call_near_indirect())
    {
        // HIEW has no name for the prefix that turns off branch tracking.
        formatter.format_mnemonic_options(
            &displayed,
            &mut text,
            FormatMnemonicOptions::NO_PREFIXES,
        );
        text.append(" ");
        formatter.format_all_operands(&displayed, &mut text);
    } else if let Some(mnemonic) = mnemonic {
        formatter.format_mnemonic_options(
            &displayed,
            &mut text,
            FormatMnemonicOptions::NO_MNEMONIC,
        );
        if !text.text.is_empty() {
            text.append(" ");
        }
        text.append(mnemonic);
        text.append(" ");
        formatter.format_all_operands(&displayed, &mut text);
    } else {
        formatter.format(&displayed, &mut text);
    }
    let (status, direct_branch) = if prefix.display_only_lock || reserved_3dnow {
        (DecodeStatus::InvalidEncoding, None)
    } else {
        (
            DecodeStatus::Decoded,
            near_branch(&decoded)
                .filter(|_| source_fits)
                .map(|address| BranchTarget { address, mode }),
        )
    };
    let mut result = instruction(
        &bytes[..length],
        address,
        text.finish(),
        status,
        direct_branch,
    );
    result.ends_preview_block =
        decoded.flow_control() != FlowControl::Next || decoded.mnemonic() == Mnemonic::Hlt;
    if status == DecodeStatus::Decoded
        && matches!(decoded.mnemonic(), Mnemonic::Ret | Mnemonic::Retf)
    {
        result.return_address = Some(ReturnAddress::Stack);
    }
    let constants = recovered.map_or_else(
        || decoder.get_constant_offsets(&decoded),
        |(_, offsets)| offsets,
    );
    if status == DecodeStatus::Decoded && source_fits {
        result.address_operand = address_operand(&decoded);
        result.x86_address_immediate = address_immediate(&decoded, mode);
        result.x86_address_displacement = address_displacement(&decoded, mode, constants);
        result.x86_rip_relative = decoded.is_ip_rel_memory_operand();
        result.x86_trailing_rel32 =
            mode == DecodeMode::X86_32 && trailing_rel32(&decoded, constants);
        let far_indirect = decoded.is_call_far_indirect() || decoded.is_jmp_far_indirect();
        let near_indirect = decoded.is_call_near_indirect() || decoded.is_jmp_near_indirect();
        result.indirect_branch = far_indirect || near_indirect;
        if mode == DecodeMode::X86_16 {
            result.x86_cs_branch_slot = cs_branch_slot(&decoded);
        }
        result.x86_branch16 = near_branch(&decoded)
            .filter(|_| mode == DecodeMode::X86_32 && word_branch(&decoded).is_some())
            .and_then(|address| address.get().try_into().ok());
        result.x86_word_branch = word_branch(&decoded).filter(|_| mode == DecodeMode::X86_16);
        result.x86_far_branch = far_branch_offset(&decoded).map(|offset| X86FarBranch {
            segment: decoded.far_branch_selector(),
            offset,
            segment_byte: prefix.ignored + constants.immediate_offset2(),
        });
    }
    result.x86_displacement_bytes = constants.displacement_size();
    result.x86_immediate_bytes = constants.immediate_size();
    if let Some(cpu) = profile.cpu {
        catalog::qualify(&mut result, mode, cpu);
    }
    result
}

fn decoder_at<'a>(
    bytes: &'a [u8],
    address: u64,
    profile: InstructionProfile,
    scratch: &'a mut [u8; MAX_INSTRUCTION_BYTES],
) -> (Decoder<'a>, hiew::PrefixOverride) {
    let bytes = &bytes[..bytes.len().min(MAX_INSTRUCTION_BYTES)];
    let (bytes, prefix) = hiew::decoder_bytes(bytes, profile, scratch);
    let options = if prefix.display_only_lock {
        DecoderOptions::NO_INVALID_CHECK
    } else {
        DecoderOptions::NONE
    };
    // Keep the decoded next IP at the end of the full input encoding.
    let decoder = Decoder::with_ip(
        profile.mode.bitness(),
        bytes,
        address.wrapping_add(prefix.ignored as u64),
        options,
    );
    (decoder, prefix)
}

fn static_memory_address(instruction: &Instruction) -> Option<VirtualAddress> {
    if matches!(instruction.segment_prefix(), Register::FS | Register::GS) {
        return None;
    }
    if instruction.is_ip_rel_memory_operand() {
        return Some(VirtualAddress::new(instruction.ip_rel_memory_address()));
    }
    (instruction.memory_base() == Register::None && instruction.memory_index() == Register::None)
        .then(|| VirtualAddress::new(instruction.memory_displacement64()))
}

fn indirect_memory_width(instruction: &Instruction) -> Option<usize> {
    (instruction.is_jmp_near_indirect() || instruction.is_call_near_indirect())
        .then(|| instruction.memory_size().size())
}

fn cs_branch_slot(instruction: &Instruction) -> Option<X86CsBranchSlot> {
    if instruction.segment_prefix() != Register::CS || instruction.op0_kind() != OpKind::Memory {
        return None;
    }
    let far = instruction.is_call_far_indirect() || instruction.is_jmp_far_indirect();
    let offset_width = if far {
        instruction.memory_size().size().checked_sub(2)?
    } else {
        indirect_memory_width(instruction)?
    };
    if !matches!(offset_width, 2 | 4) {
        return None;
    }
    Some(X86CsBranchSlot {
        offset: static_memory_address(instruction)?.get(),
        offset_width,
        far,
    })
}

pub(crate) fn x86_flat_span_fits(mode: DecodeMode, start: VirtualAddress, width: usize) -> bool {
    width
        .checked_sub(1)
        .and_then(|last_byte| start.get().checked_add(last_byte as u64))
        .is_some_and(|last| match mode {
            DecodeMode::X86_32 => u32::try_from(last).is_ok(),
            DecodeMode::X86_64 => true,
            _ => false,
        })
}

fn instruction_span_fits(mode: DecodeMode, start: VirtualAddress, width: usize) -> bool {
    // The 16-bit decoder's operand width does not specify a segment limit.
    // DOS and NE validate their segmented sources against the active range.
    mode == DecodeMode::X86_16 || x86_flat_span_fits(mode, start, width)
}

fn address_span_diagnostic(mode: DecodeMode, address: VirtualAddress) -> Option<&'static str> {
    if mode == DecodeMode::X86_64 {
        Some("instruction crosses the 64-bit address space")
    } else if u32::try_from(address.get()).is_ok() {
        Some("instruction crosses the 32-bit address space")
    } else {
        None
    }
}

fn address_operand(instruction: &Instruction) -> Option<AddressOperand> {
    if instruction.op_kinds().any(|kind| kind == OpKind::Memory) {
        let address = static_memory_address(instruction)?;
        if let Some(width) = indirect_memory_width(instruction) {
            return Some(AddressOperand::Indirect {
                slot: address,
                width,
            });
        }
        return Some(AddressOperand::Memory(address));
    }
    if instruction.mnemonic() == Mnemonic::Mov
        && instruction.op_count() == 2
        && matches!(
            instruction.op1_kind(),
            OpKind::Immediate16
                | OpKind::Immediate32
                | OpKind::Immediate64
                | OpKind::Immediate32to64
        )
    {
        return Some(AddressOperand::Literal(VirtualAddress::new(
            instruction.immediate(1),
        )));
    }
    None
}

/// The value of an immediate that can hold an address: 16 bits in 16-bit code,
/// 32 bits in 32-bit code, and 32 or 64 bits in 64-bit code. HIEW 8.63 checks
/// it for the instructions that load, store, push, combine or compare it.
fn address_immediate(instruction: &Instruction, mode: DecodeMode) -> Option<VirtualAddress> {
    if !matches!(
        instruction.mnemonic(),
        Mnemonic::Mov
            | Mnemonic::Push
            | Mnemonic::Add
            | Mnemonic::Or
            | Mnemonic::Adc
            | Mnemonic::Sbb
            | Mnemonic::And
            | Mnemonic::Sub
            | Mnemonic::Xor
            | Mnemonic::Cmp
            | Mnemonic::Test
            | Mnemonic::Imul
    ) {
        return None;
    }
    let last = instruction.op_count().checked_sub(1)?;
    match instruction.op_kind(last) {
        OpKind::Immediate16 => mode == DecodeMode::X86_16,
        OpKind::Immediate32 | OpKind::Immediate64 | OpKind::Immediate32to64 => {
            mode != DecodeMode::X86_16
        }
        _ => false,
    }
    .then(|| VirtualAddress::new(instruction.immediate(last)))
}

/// A 32-bit displacement next to a base or index register. A shorter one is
/// an offset, never an address.
fn address_displacement(
    instruction: &Instruction,
    mode: DecodeMode,
    constants: ConstantOffsets,
) -> Option<VirtualAddress> {
    if mode == DecodeMode::X86_16
        || constants.displacement_size() != 4
        || !instruction.op_kinds().any(|kind| kind == OpKind::Memory)
        || static_memory_address(instruction).is_some()
        || matches!(instruction.segment_prefix(), Register::FS | Register::GS)
    {
        return None;
    }
    Some(VirtualAddress::new(instruction.memory_displacement64()))
}

fn opcode_start(bytes: &[u8], mode: DecodeMode) -> Option<usize> {
    bytes.iter().position(|&byte| {
        let legacy_prefix = matches!(
            byte,
            0x26 | 0x2e | 0x36 | 0x3e | 0x64 | 0x65 | 0x66 | 0x67 | 0xf0 | 0xf2 | 0xf3
        );
        let rex_prefix = mode == DecodeMode::X86_64 && (0x40..=0x4f).contains(&byte);
        !(legacy_prefix || rex_prefix)
    })
}

/// Why the backend gives no instruction for some bytes.
enum Refusal {
    /// The architecture does not define the opcode: the length and the text of
    /// its row.
    Undefined(usize, &'static str),
    /// The instruction needs more bytes. All that are left are one row.
    Cut,
    /// The row is one byte with the mark of this status.
    Other(DecodeStatus),
}

fn refusal(
    bytes: &[u8],
    address: VirtualAddress,
    profile: InstructionProfile,
    error: DecoderError,
) -> Refusal {
    if profile.mode == DecodeMode::X86_64 && recognized_legacy_only(bytes, address) {
        // For an otherwise undefined opcode the backend may report
        // NoMoreBytes at EOF even when the legacy encoding is complete.
        return Refusal::Other(DecodeStatus::InvalidForMode);
    }
    if error == DecoderError::NoMoreBytes && !undefined_with_any_operand(bytes, profile.mode) {
        return Refusal::Cut;
    }
    // The portable listing has the marks of the HIEW rows, each at one byte.
    match hiew::rejected_opcode(bytes, profile.mode) {
        Some((length, text)) => Refusal::Undefined(if profile.hiew_x86 { length } else { 1 }, text),
        None => Refusal::Other(DecodeStatus::Unknown),
    }
}

/// Whether an opcode without its operand has no meaning with any ModR/M byte.
fn undefined_with_any_operand(bytes: &[u8], mode: DecodeMode) -> bool {
    let Some(start) = opcode_start(bytes, mode) else {
        return false;
    };
    // The second byte of a 3DNow! instruction is not the end of its opcode.
    let whole = matches!(
        bytes[start..],
        [0x0f, 0x38 | 0x3a, _] | [0x0f, 0x00..=0x0e | 0x10..=0x37 | 0x39 | 0x3b..=0xff]
    );
    whole
        && (0..=0xff).all(|operand| {
            let mut padded = [0; MAX_INSTRUCTION_BYTES];
            let Some((stored, rest)) = padded.split_at_mut_checked(bytes.len()) else {
                return false;
            };
            stored.copy_from_slice(bytes);
            let Some(next) = rest.first_mut() else {
                return false;
            };
            *next = operand;
            let mut decoder = Decoder::new(mode.bitness(), &padded, DecoderOptions::NONE);
            decoder.decode().is_invalid()
        })
}

fn recognized_legacy_only(bytes: &[u8], address: VirtualAddress) -> bool {
    // Look past legacy prefixes only. A REX byte would instead decode as an
    // unrelated INC or DEC when checked in a legacy mode.
    let Some(opcode) = opcode_start(bytes, DecodeMode::X86_32).map(|start| bytes[start]) else {
        return false;
    };
    // These opcodes have no long-mode meaning. Shared opcode space such as
    // BOUND/EVEX and LES or LDS/VEX stays subject to the backend's diagnostic.
    matches!(
        opcode,
        0x06 | 0x07
            | 0x0e
            | 0x16
            | 0x17
            | 0x1e
            | 0x1f
            | 0x27
            | 0x2f
            | 0x37
            | 0x3f
            | 0x60
            | 0x61
            | 0x9a
            | 0xce
            | 0xd4
            | 0xd5
            | 0xea
    ) && [32, 16].into_iter().any(|bitness| {
        let instruction =
            Decoder::with_ip(bitness, bytes, address.get(), DecoderOptions::NONE).decode();
        !instruction.is_invalid()
    })
}

fn far_branch_offset(instruction: &Instruction) -> Option<u32> {
    match instruction.op0_kind() {
        OpKind::FarBranch16 => Some(u32::from(instruction.far_branch16())),
        OpKind::FarBranch32 => Some(instruction.far_branch32()),
        _ => None,
    }
}

/// The displacement of a near branch whose target has only 16 bits.
fn word_branch(instruction: &Instruction) -> Option<WordBranch> {
    let short = instruction.code().op_code().op0_kind() == OpCodeOperandKind::br16_1;
    instruction
        .op_kinds()
        .any(|kind| kind == OpKind::NearBranch16)
        .then_some(if short {
            WordBranch::Short
        } else {
            WordBranch::Near
        })
}

fn near_branch(instruction: &Instruction) -> Option<VirtualAddress> {
    instruction
        .op_kinds()
        .any(|kind| {
            matches!(
                kind,
                OpKind::NearBranch16 | OpKind::NearBranch32 | OpKind::NearBranch64
            )
        })
        .then(|| VirtualAddress::new(instruction.near_branch_target()))
}

fn trailing_rel32(instruction: &Instruction, offsets: ConstantOffsets) -> bool {
    offsets.immediate_size() == 4
        && offsets.immediate_offset() + 4 == instruction.len()
        && offsets.immediate_size2() == 0
        && instruction
            .op_kinds()
            .any(|kind| kind == OpKind::NearBranch32)
}

fn data_reference(instruction: &Instruction, target: VirtualAddress) -> Option<ReferenceKind> {
    instruction
        .op_kinds()
        .enumerate()
        .find_map(|(index, kind)| match kind {
            OpKind::Memory if static_memory_address(instruction) == Some(target) => {
                Some(if instruction.is_ip_rel_memory_operand() {
                    ReferenceKind::PcRelative
                } else {
                    ReferenceKind::AbsoluteMemory
                })
            }
            OpKind::Immediate16
            | OpKind::Immediate32
            | OpKind::Immediate64
            | OpKind::Immediate32to64
                if instruction.immediate(index as u32) == target.get() =>
            {
                Some(ReferenceKind::AddressLiteral)
            }
            _ => None,
        })
}

#[derive(Clone, Copy, Debug)]
pub(crate) enum X86ReferenceOperands {
    Branches,
    IndirectSlots {
        bytes_available: u64,
    },
    Mapped {
        slot_bytes_available: usize,
        target_is_marked_data: bool,
    },
}

/// A branch whose destination the caller of a scan compares.
#[derive(Clone, Copy, Debug)]
pub(crate) enum X86Branch {
    /// The target that the bytes of the instruction give, and its displacement
    /// when the target has only 16 bits.
    Direct(VirtualAddress, Option<WordBranch>),
    Indirect {
        operand: AddressOperand,
        /// The instruction ends with a 32-bit address.
        trailing_dword: bool,
    },
}

/// Scan instruction starts within `limit`, using any remaining bytes as lookahead.
/// Return the next starting position and the optional match within this buffer.
pub(crate) fn scan_references(
    bytes: &[u8],
    limit: usize,
    (address, target): (VirtualAddress, VirtualAddress),
    profile: InstructionProfile,
    operands: X86ReferenceOperands,
    strategy: (bool, &mut PointerProbeBudget),
    mut matches: impl FnMut(usize, usize, X86Branch) -> Result<bool, Error>,
) -> Result<(usize, Option<InstructionReference>), Error> {
    let target_can_be_code = !matches!(
        operands,
        X86ReferenceOperands::Mapped {
            target_is_marked_data: true,
            ..
        }
    );
    scan_reference_candidates(
        bytes,
        limit,
        address,
        profile,
        strategy,
        |start, inst, decoder, ignored, probes| {
            let length = inst.len() + ignored;
            if target_can_be_code && let Some(address) = near_branch(inst) {
                match matches(start, length, X86Branch::Direct(address, word_branch(inst))) {
                    Ok(true) => return Some(Ok(ReferenceKind::Branch)),
                    Ok(false) => {}
                    Err(error) => return Some(Err(error)),
                }
            }
            let width = indirect_memory_width(inst);
            let data = match operands {
                X86ReferenceOperands::Branches => return None,
                X86ReferenceOperands::Mapped {
                    slot_bytes_available,
                    ..
                } => data_reference(inst, target)
                    .filter(|_| width.is_none_or(|width| width <= slot_bytes_available)),
                X86ReferenceOperands::IndirectSlots { bytes_available } => width
                    .filter(|&width| {
                        width as u64 <= bytes_available
                            && x86_flat_span_fits(profile.mode, target, width)
                    })
                    .and_then(|_| data_reference(inst, target)),
            };
            if let Some(kind) = data {
                return Some(Ok(kind));
            }
            // Segmented near slots use the DOS and NE paths above this scanner.
            if !target_can_be_code || profile.mode == DecodeMode::X86_16 {
                return None;
            }
            let width = width.filter(|&width| matches!(width, 2 | 4 | 8))?;
            let slot = static_memory_address(inst)?;
            let offsets = decoder.get_constant_offsets(inst);
            let trailing_dword = offsets.displacement_size() == 4 && offsets.immediate_size() == 0;
            probes.charge();
            let branch = X86Branch::Indirect {
                operand: AddressOperand::Indirect { slot, width },
                trailing_dword,
            };
            match matches(start, length, branch) {
                Ok(true) => Some(Ok(ReferenceKind::Branch)),
                Ok(false) => None,
                Err(error) => Some(Err(error)),
            }
        },
    )
}

pub(crate) fn scan_netware_references(
    bytes: &[u8],
    limit: usize,
    (file, address): (FileOffset, VirtualAddress),
    profile: InstructionProfile,
    (target, image): (VirtualAddress, &Executable),
    strategy: (bool, &mut PointerProbeBudget),
) -> Result<(usize, Option<InstructionReference>), Error> {
    scan_reference_candidates(
        bytes,
        limit,
        address,
        profile,
        strategy,
        |start, inst, _, ignored, _| {
            if near_branch(inst) != Some(target) {
                return None;
            }
            let source = FileRange {
                offset: FileOffset::new(file.get().checked_add(start as u64)?),
                len: (inst.len() + ignored) as u64,
            };
            image.netware_direct_target(source, target)?;
            Some(Ok(ReferenceKind::Branch))
        },
    )
}

pub(crate) fn scan_linear_references(
    bytes: &[u8],
    limit: usize,
    source: (FileOffset, VirtualAddress),
    profile: InstructionProfile,
    target: (VirtualAddress, &Executable),
    strategy: (bool, &mut PointerProbeBudget),
    mut classify_slot: impl FnMut(
        FileRange,
        AddressOperand,
        bool,
    ) -> Result<Option<ReferenceKind>, Error>,
) -> Result<(usize, Option<InstructionReference>), Error> {
    let (file, address) = source;
    let (target, image) = target;
    scan_reference_candidates(
        bytes,
        limit,
        address,
        profile,
        strategy,
        |start, inst, decoder, ignored, probes| {
            let instruction = FileRange {
                offset: FileOffset::new(file.get().checked_add(start as u64)?),
                len: (inst.len() + ignored) as u64,
            };
            if let Some(width) = indirect_memory_width(inst)
                && let Some(slot) = static_memory_address(inst)
            {
                let offsets = decoder.get_constant_offsets(inst);
                let trailing_dword =
                    offsets.displacement_size() == 4 && offsets.immediate_size() == 0;
                probes.charge();
                return classify_slot(
                    instruction,
                    AddressOperand::Indirect { slot, width },
                    trailing_dword,
                )
                .transpose();
            }
            if let Some(stored) = near_branch(inst) {
                let relocatable = profile.mode == DecodeMode::X86_32
                    && trailing_rel32(inst, decoder.get_constant_offsets(inst));
                return (image.linear_direct_target(instruction, stored, relocatable)
                    == Some(target))
                .then_some(Ok(ReferenceKind::Branch));
            }
            image
                .linear_code_unchanged(instruction)
                .then(|| data_reference(inst, target).map(Ok))
                .flatten()
        },
    )
}

pub(crate) fn scan_pe_import_slot_references(
    bytes: &[u8],
    limit: usize,
    address: VirtualAddress,
    profile: InstructionProfile,
    slots: &[VirtualAddress],
    strategy: (bool, &mut PointerProbeBudget),
) -> Result<(usize, Option<(InstructionReference, VirtualAddress)>), Error> {
    let mut matched_slot = None;
    let (advanced, hit) = scan_reference_candidates::<Error>(
        bytes,
        limit,
        address,
        profile,
        strategy,
        |_, instruction, _, _, _| {
            let width = indirect_memory_width(instruction)?;
            if instruction.op0_kind() != OpKind::Memory
                || width != (profile.mode.bitness() / 8) as usize
            {
                return None;
            }
            let slot = static_memory_address(instruction)?;
            slots.binary_search(&slot).ok()?;
            matched_slot = Some(slot);
            Some(Ok(if instruction.is_ip_rel_memory_operand() {
                ReferenceKind::PcRelative
            } else {
                ReferenceKind::AbsoluteMemory
            }))
        },
    )?;
    Ok((advanced, hit.zip(matched_slot)))
}

/// Instructions that pass `id` as an argument: a push, or in x86-64 a load of
/// one of the four registers for arguments.
pub(crate) fn scan_resource_id_references(
    bytes: &[u8],
    limit: usize,
    address: VirtualAddress,
    profile: InstructionProfile,
    id: u16,
    strategy: (bool, &mut PointerProbeBudget),
) -> Result<(usize, Option<InstructionReference>), Error> {
    scan_reference_candidates::<Error>(
        bytes,
        limit,
        address,
        profile,
        strategy,
        |_, instruction, _, _, _| {
            let operand = match instruction.mnemonic() {
                Mnemonic::Push => 0,
                Mnemonic::Mov
                    if profile.mode == DecodeMode::X86_64
                        && matches!(
                            instruction.op0_register(),
                            Register::ECX | Register::EDX | Register::R8D | Register::R9D
                        ) =>
                {
                    1
                }
                _ => return None,
            };
            let value = instruction.try_immediate(operand).ok()?;
            (value == u64::from(id)).then_some(Ok(ReferenceKind::ResourceId))
        },
    )
}

pub(crate) fn scan_dos_references(
    bytes: &[u8],
    limit: usize,
    source: (FileOffset, DosAddress),
    profile: InstructionProfile,
    target: (VirtualAddress, &Executable),
    strategy: (bool, &mut PointerProbeBudget),
    mut classify_slot: impl FnMut(
        FileOffset,
        usize,
        X86CsBranchSlot,
    ) -> Result<Option<ReferenceKind>, Error>,
) -> Result<(usize, Option<InstructionReference>), Error> {
    let (file, address) = source;
    let (target, image) = target;
    scan_reference_candidates(
        bytes,
        limit,
        VirtualAddress::new(u64::from(address.offset)),
        profile,
        strategy,
        |start, inst, decoder, ignored, probes| {
            let source = FileOffset::new(file.get().checked_add(start as u64)?);
            let length = inst.len() + ignored;
            if let Some(slot) = cs_branch_slot(inst) {
                probes.charge();
                return classify_slot(source, length, slot).transpose();
            }
            let (destination, selector_byte) = if let Some(ip) = far_branch_offset(inst) {
                let constants = decoder.get_constant_offsets(inst);
                (
                    DosAddress {
                        segment: inst.far_branch_selector(),
                        offset: ip.try_into().ok()?,
                    },
                    Some(ignored + constants.immediate_offset2()),
                )
            } else {
                (
                    DosAddress {
                        segment: address.segment,
                        offset: near_branch(inst)?.get().try_into().ok()?,
                    },
                    None,
                )
            };
            if destination.linear() != target {
                return None;
            }
            image
                .verify_dos_branch_span(source, length, selector_byte)
                .ok()?;
            Some(Ok(ReferenceKind::Branch))
        },
    )
}

pub(crate) fn scan_ne_references(
    bytes: &[u8],
    limit: usize,
    source: (FileOffset, NeAddress),
    profile: InstructionProfile,
    target: (NeAddress, &Executable),
    strategy: (bool, &mut PointerProbeBudget),
    mut classify_slot: impl FnMut(FileRange, X86CsBranchSlot) -> Result<Option<ReferenceKind>, Error>,
) -> Result<(usize, Option<InstructionReference>), Error> {
    let (file, address) = source;
    let (target, image) = target;
    scan_reference_candidates(
        bytes,
        limit,
        VirtualAddress::new(u64::from(address.offset)),
        profile,
        strategy,
        |start, inst, decoder, ignored, probes| {
            let length = inst.len() + ignored;
            let offset = FileOffset::new(file.get().checked_add(start as u64)?);
            let instruction = FileRange {
                offset,
                len: length as u64,
            };
            if profile.mode == DecodeMode::X86_16
                && let Some(slot) = cs_branch_slot(inst)
            {
                probes.charge();
                return classify_slot(instruction, slot).transpose();
            }
            let destination =
                if matches!(inst.op0_kind(), OpKind::FarBranch16 | OpKind::FarBranch32) {
                    let constants = decoder.get_constant_offsets(inst);
                    image.ne_immediate_far_target(
                        address.segment,
                        offset,
                        length,
                        ignored + constants.immediate_offset2(),
                        constants.immediate_size(),
                    )
                } else if address.segment == target.segment
                    && near_branch(inst).is_some_and(|ip| ip.get() == u64::from(target.offset))
                {
                    image.ne_near_target(target, instruction)
                } else {
                    None
                };
            (destination == Some(target.packed())).then_some(Ok(ReferenceKind::Branch))
        },
    )
}

fn scan_reference_candidates<E>(
    bytes: &[u8],
    limit: usize,
    address: VirtualAddress,
    profile: InstructionProfile,
    (bytewise, probes): (bool, &mut PointerProbeBudget),
    mut classify: impl FnMut(
        usize,
        &Instruction,
        &Decoder<'_>,
        usize,
        &mut PointerProbeBudget,
    ) -> Option<Result<ReferenceKind, E>>,
) -> Result<(usize, Option<InstructionReference>), E> {
    let mut start = 0;
    let mut scratch = [0; MAX_INSTRUCTION_BYTES];
    while start < limit && !probes.exhausted() {
        let Some(ip) = address.get().checked_add(start as u64) else {
            break;
        };
        if let Some(row) = hiew::fixed_row(&bytes[start..], profile) {
            start += if bytewise { 1 } else { row.length };
            continue;
        }
        let (mut decoder, prefix) = decoder_at(&bytes[start..], ip, profile, &mut scratch);
        let instruction = decoder.decode();
        let valid = !instruction.is_invalid();
        let length = instruction.len() + prefix.ignored;
        let error = decoder.last_error();
        let row = &bytes[start..];
        // The next candidate starts where the next row of Decode does.
        let next = start
            + if bytewise {
                1
            } else if valid || hiew::reserved_3dnow(row, ip, profile, length, error).is_some() {
                length.max(1)
            } else {
                match refusal(row, VirtualAddress::new(ip), profile, error) {
                    Refusal::Undefined(length, _) => length,
                    Refusal::Cut => row.len(),
                    Refusal::Other(_) => 1,
                }
            };
        if valid
            && prefix.rejection.is_none()
            && !prefix.display_only_lock
            && instruction_span_fits(profile.mode, VirtualAddress::new(ip), length)
            && let Some(kind) = classify(start, &instruction, &decoder, prefix.ignored, probes)
        {
            return Ok((
                next,
                Some(InstructionReference {
                    start,
                    len: length,
                    kind: kind?,
                    thumb_it: None,
                }),
            ));
        }
        start = next;
    }
    Ok((start, None))
}
