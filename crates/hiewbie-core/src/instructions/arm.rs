use std::fmt::Write;

use yaxpeax_arch::{Decoder, LengthedInstruction, U8Reader};
use yaxpeax_arm::{armv7, armv8::a64};

use super::{
    AddressOperand, ArmRevision, BranchTarget, CodePlace, CpuProfile, DecodeMode, DecodeStatus,
    DecodedInstruction, InstructionProfile, ReturnAddress, TextBuffer, fallback, fallback_span,
    fallback_with_reason, instruction,
};
use crate::formats::{Endian, VirtualAddress};

mod a32_data_processing;
mod a32_multiply;
mod a32_preload;
mod a32_system;
pub(crate) use a32_system::BARRIER_OPTIONS;
mod a64_advsimd;
mod a64_crypto;
mod a64_encoding;
mod a64_extensions;
mod a64_fp8_conversion;
mod a64_lsui_atomic;
mod a64_matrix_multiply;
mod a64_mops;
mod a64_mte;
mod a64_ordered_memory;
mod a64_pair;
mod a64_scalar;
mod a64_sme;
mod a64_sme_groups;
mod a64_sme_lookup;
mod a64_special_memory;
mod a64_sve2_integer;
mod a64_sve_arithmetic;
mod a64_sve_compare;
mod a64_sve_control;
mod a64_sve_count;
mod a64_sve_data_movement;
mod a64_sve_float;
mod a64_sve_forms;
mod a64_sve_indexed;
mod a64_sve_logical;
mod a64_sve_memory;
mod a64_sve_permute;
mod a64_sve_predicate;
mod a64_sve_predicate_flow;
mod a64_sve_shift;
mod a64_sve_vector_multiply;
mod a64_system;
mod a64_vector_lookup;
mod a64_vector_products;
mod arm_banked;
mod arm_crc;
mod arm_exclusive;
mod arm_literal;
mod arm_neon;
mod armv6_media;
mod armv6_system;
mod catalog;
mod coprocessor;
mod revision;
mod thumb_dual;
mod thumb_integer;
mod thumb_transfer;

fn condition_from_bits(bits: u8) -> armv7::ConditionCode {
    use armv7::ConditionCode::*;
    const CONDITIONS: [armv7::ConditionCode; 16] = [
        EQ, NE, HS, LO, MI, PL, VS, VC, HI, LS, GE, LT, GT, LE, AL, AL,
    ];
    CONDITIONS[usize::from(bits & 0x0f)]
}

/// ITSTATE before a Thumb instruction. Zero denotes a proven inactive block.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub(crate) struct ThumbItState(u8);

impl ThumbItState {
    fn active(self) -> bool {
        self.0 != 0
    }

    fn last(self) -> bool {
        self.0 & 7 == 0
    }

    fn advance(self) -> Self {
        if self.last() {
            Self::default()
        } else {
            Self(self.0 & 0xe0 | (self.0 << 1) & 0x1f)
        }
    }

    fn condition(self) -> armv7::ConditionCode {
        condition_from_bits(self.0 >> 4)
    }

    /// The condition bits of the next instruction inside an IT block.
    pub(crate) fn slot(self) -> Option<u8> {
        self.active().then_some(self.0 >> 4)
    }
}

pub(super) fn decode_arm(
    bytes: &[u8],
    place: CodePlace,
    mode: DecodeMode,
    endian: Endian,
    revision: Option<ArmRevision>,
    cpu: Option<CpuProfile>,
) -> DecodedInstruction {
    let mut row = decode_arm_inner(bytes, place, mode, endian, revision, None, true);
    // Without IT context a Thumb row is not known to be conditional.
    catalog::qualify_arm32(&mut row, cpu, mode == DecodeMode::Thumb, endian, false);
    row
}

pub(crate) fn decode_thumb_with_it(
    bytes: &[u8],
    place: impl Into<CodePlace>,
    endian: Endian,
    revision: Option<ArmRevision>,
    cpu: Option<CpuProfile>,
    state: &mut Option<ThumbItState>,
) -> DecodedInstruction {
    let conditional = state
        .filter(|state| state.active())
        .is_some_and(|state| state.condition() != armv7::ConditionCode::AL);
    let mut decoded = decode_arm_inner(
        bytes,
        place.into(),
        DecodeMode::Thumb,
        endian,
        revision,
        Some(state),
        true,
    );
    if decoded.status != DecodeStatus::Decoded {
        *state = None;
    }
    catalog::qualify_arm32(&mut decoded, cpu, true, endian, conditional);
    decoded
}

pub(crate) fn decode_reference_candidate(
    bytes: &[u8],
    place: CodePlace,
    profile: InstructionProfile,
    endian: Endian,
    thumb_it: Option<&mut Option<ThumbItState>>,
) -> DecodedInstruction {
    if profile.mode == DecodeMode::Aarch64 {
        return decode_aarch64_inner(&bytes[..bytes.len().min(4)], place.address, false);
    }
    decode_arm_inner(
        bytes,
        place,
        profile.mode,
        endian,
        profile.arm_revision,
        thumb_it,
        false,
    )
}

pub(crate) fn thumb_encoded_width(first: u16, revision: Option<ArmRevision>) -> usize {
    let prefix = first >> 11;
    let wide = if ArmRevision::lacks(revision, ArmRevision::V6T2) {
        prefix == 0b11110 // First halfword of classic BL or BLX.
    } else {
        prefix >= 0b11101
    };
    if wide { 4 } else { 2 }
}

/// Bytes that a literal load reads in Arm DDI 0406C.d: LDR, LDRB, LDRH,
/// LDRSB, LDRSH and LDRD with PC as the base, and in Arm DDI 0487: LDR and
/// LDRSW (literal) up to 8 bytes. Stores, preloads and coprocessor transfers
/// read none.
pub(crate) fn literal_load_width(bytes: &[u8], mode: DecodeMode, endian: Endian) -> Option<u8> {
    let half = |at: usize| -> Option<u16> {
        let pair: [u8; 2] = bytes.get(at..at + 2)?.try_into().ok()?;
        Some(match endian {
            Endian::Little => u16::from_le_bytes(pair),
            Endian::Big => u16::from_be_bytes(pair),
        })
    };
    match mode {
        DecodeMode::Arm => {
            let quad: [u8; 4] = bytes.get(..4)?.try_into().ok()?;
            let word = match endian {
                Endian::Little => u32::from_le_bytes(quad),
                Endian::Big => u32::from_be_bytes(quad),
            };
            if word >> 28 == 15 {
                return None;
            }
            // The U bit (23) only selects the direction of the offset.
            match (word & 0x0f7f_0000, word & 0x0f7f_00f0) {
                (0x051f_0000, _) => Some(4),
                (0x055f_0000, _) | (_, 0x015f_00d0) => Some(1),
                (_, 0x015f_00b0 | 0x015f_00f0) => Some(2),
                (_, 0x014f_00d0) => Some(8),
                _ => None,
            }
        }
        DecodeMode::Thumb => {
            let first = half(0)?;
            if bytes.len() == 2 {
                return (first & 0xf800 == 0x4800).then_some(4);
            }
            // Rt = 15 turns the byte and halfword forms into hints.
            let hint = half(2)? >> 12 == 15;
            match first & 0xff7f {
                0xf85f => Some(4),
                0xf81f | 0xf91f if !hint => Some(1),
                0xf83f | 0xf93f if !hint => Some(2),
                0xe95f => Some(8),
                _ => None,
            }
        }
        DecodeMode::Aarch64 => {
            // A64 instructions are little-endian in every data byte order.
            let word = u32::from_le_bytes(bytes.get(..4)?.try_into().ok()?);
            match (word >> 24 & 0x3f, word >> 30) {
                (0x18, 0 | 2) | (0x1c, 0) => Some(4),
                (0x18 | 0x1c, 1) => Some(8),
                _ => None,
            }
        }
        _ => None,
    }
}

pub(crate) fn arm32_span_fits(start: VirtualAddress, width: usize) -> bool {
    width
        .checked_sub(1)
        .and_then(|last_byte| start.get().checked_add(last_byte as u64))
        .is_some_and(|last| u32::try_from(last).is_ok())
}

fn decode_arm_inner(
    bytes: &[u8],
    place: CodePlace,
    mode: DecodeMode,
    endian: Endian,
    revision: Option<ArmRevision>,
    thumb_it: Option<&mut Option<ThumbItState>>,
    render_text: bool,
) -> DecodedInstruction {
    let address = place.address;
    let bytes = &bytes[..bytes.len().min(mode.max_instruction_len())];
    let mut little = [0; 4];
    let input = match endian {
        Endian::Little => bytes,
        Endian::Big => {
            let normalized = &mut little[..bytes.len()];
            normalized.copy_from_slice(bytes);
            // A32 uses a word. Thumb stores its halfwords in instruction
            // order even when each one has a big-endian byte order.
            for unit in normalized.chunks_exact_mut(mode.alignment()) {
                unit.reverse();
            }
            normalized
        }
    };
    let thumb = mode == DecodeMode::Thumb;
    let classic_thumb = thumb && ArmRevision::lacks(revision, ArmRevision::V6T2);
    let width = if thumb {
        input.first_chunk().map_or(2, |&halfword| {
            let width = thumb_encoded_width(u16::from_le_bytes(halfword), revision);
            if width == 4
                && classic_thumb
                && input.first_chunk::<4>().is_some_and(|bytes| {
                    legacy_thumb_link_suffix(u16::from_le_bytes([bytes[2], bytes[3]]), revision)
                        .is_none()
                })
            {
                return 2;
            }
            width
        })
    } else {
        4
    };
    // DDI 0406C.d A3.1.1 permits wrapping PC arithmetic. A single
    // instruction fetch cannot straddle the top of the address space.
    // File offsets beyond that space can still be inspected as raw bytes.
    if input.len() >= width
        && u32::try_from(address.get()).is_ok()
        && !arm32_span_fits(address, width)
    {
        return refusal(
            &bytes[..width],
            address,
            DecodeStatus::Unsupported,
            "instruction crosses the 32-bit address space",
        );
    }
    if classic_thumb
        && let Some(row) = decode_legacy_thumb_link(bytes, input, place, revision, render_text)
    {
        return row;
    }
    let a32_word = if thumb {
        None
    } else {
        input.first_chunk().map(|&word| u32::from_le_bytes(word))
    };
    if let Some(word) = a32_word {
        if ArmRevision::lacks(revision, ArmRevision::V6)
            && let Some(row) = decode_a32_should_be(word, bytes, address, revision, render_text)
        {
            return row;
        }
        if let Some((status, reason)) = revision::a32_problem(word, revision)
            .or_else(|| armv6_system::a32_control_problem(word, revision))
        {
            return refusal(bytes, address, status, reason);
        }
        if let Some(preload) = a32_preload::Preload::decode(word, revision) {
            return match preload {
                Ok(preload) => {
                    let text = if render_text {
                        preload.text()
                    } else {
                        String::new()
                    };
                    let mut row = instruction(bytes, address, text, DecodeStatus::Decoded, None);
                    row.address_operand = preload.operand(place);
                    row
                }
                Err((status, reason)) => refusal(bytes, address, status, reason),
            };
        }
        if let Some((since, supplement)) = decode_a32_supplement(word, revision) {
            if ArmRevision::lacks(revision, since) {
                return requires(bytes, address, since);
            }
            return match supplement {
                Ok(text) => instruction(bytes, address, text, DecodeStatus::Decoded, None),
                Err(reason) => refusal(bytes, address, DecodeStatus::InvalidEncoding, reason),
            };
        }
    }
    // The IT condition and mask are checked even at a detached byte offset.
    if thumb
        && let [it, 0xbf, ..] = input
        && it & 0x0f != 0
    {
        let condition = it >> 4;
        if condition == 15 || (condition == 14 && (it & 0x0f).count_ones() != 1) {
            return refusal(
                &bytes[..2],
                address,
                DecodeStatus::InvalidEncoding,
                "invalid Thumb IT condition or mask",
            );
        }
    }
    // Thumb-2 reserves whole 32-bit slots even when the backend cannot decode
    // them. Thumb-1 has different rules for these first halfwords.
    let thumb2_prefix = thumb && !classic_thumb && width == 4;
    if thumb2_prefix && input.len() < 4 {
        return fallback_span(bytes, address, DecodeStatus::Truncated);
    }
    if thumb2_prefix
        && let Some((status, reason)) = armv6_system::thumb_cps_problem(input, revision)
    {
        return refusal(bytes, address, status, reason);
    }
    if (!thumb || thumb2_prefix)
        && let Some((status, reason)) = armv6_system::srs_problem(input, thumb, revision)
    {
        return refusal(bytes, address, status, reason);
    }
    let a32_data = a32_word.and_then(a32_data_processing::DataProcessing::from_word);
    if let Some(reason) = a32_data.and_then(a32_data_processing::DataProcessing::invalid_operand) {
        return refusal(bytes, address, DecodeStatus::InvalidEncoding, reason);
    }
    if let Some((length, reason)) = arm32_operand_problem(input, thumb, thumb2_prefix, revision) {
        return refusal(
            &bytes[..length],
            address,
            DecodeStatus::InvalidEncoding,
            reason,
        );
    }
    if let Some(neon) = arm_neon::decode(input, thumb, revision) {
        let neon = match neon {
            Ok(neon) => neon,
            Err(reason) => {
                return refusal(bytes, address, DecodeStatus::InvalidEncoding, reason);
            }
        };
        if ArmRevision::lacks(revision, neon.since()) {
            return requires(bytes, address, neon.since());
        }
        let condition = if let Some(state) = thumb_it
            && let Some(active) = state.filter(|state| state.active())
        {
            if !neon.allowed_in_thumb_it() {
                *state = None;
                return refusal(
                    bytes,
                    address,
                    DecodeStatus::InvalidEncoding,
                    "SIMD or floating-point instruction is not permitted in a Thumb IT block",
                );
            }
            *state = Some(active.advance());
            active.condition()
        } else {
            armv7::ConditionCode::AL
        };
        let text = if render_text {
            neon.render(condition)
        } else {
            String::new()
        };
        let mut row = instruction(bytes, address, text, DecodeStatus::Decoded, None);
        row.address_operand = neon.address_operand(place, thumb);
        return row;
    }
    if thumb
        && let Some((status, reason)) = thumb_integer::modified_immediate_problem(input, revision)
            .or_else(|| thumb_integer::plain_immediate_problem(input, revision))
            .or_else(|| thumb_integer::shifted_register_problem(input, revision))
    {
        return refusal(bytes, address, status, reason);
    }
    if thumb
        && let Some((status, reason)) = thumb_integer::special_data_problem(input, place, revision)
    {
        return refusal(&bytes[..2], address, status, reason);
    }
    if let Some(crc) = arm_crc::decode(input, thumb, render_text) {
        let text = match crc {
            Err(reason) => return refusal(bytes, address, DecodeStatus::InvalidEncoding, reason),
            Ok(_)
                if thumb_it
                    .as_deref()
                    .is_some_and(|state| state.is_some_and(ThumbItState::active)) =>
            {
                return refusal(
                    bytes,
                    address,
                    DecodeStatus::InvalidEncoding,
                    "CRC instruction is not permitted in a Thumb IT block",
                );
            }
            Ok(text) => {
                if ArmRevision::lacks(revision, ArmRevision::V8) {
                    return requires(bytes, address, ArmRevision::V8);
                }
                text
            }
        };
        return instruction(bytes, address, text, DecodeStatus::Decoded, None);
    }
    if thumb && let Some(system) = a32_system::decode_thumb(input) {
        let system = match system {
            Ok(system) => system,
            Err((status, reason)) => {
                return refusal(&bytes[..2], address, status, reason);
            }
        };
        let bytes = &bytes[..system.length];
        if ArmRevision::lacks(revision, system.since) {
            return requires(bytes, address, system.since);
        }
        if let Some(state) = thumb_it
            && let Some(active) = state.filter(|state| state.active())
        {
            if !system.allowed_in_it {
                return refusal(
                    bytes,
                    address,
                    DecodeStatus::InvalidEncoding,
                    "instruction is not permitted in a Thumb IT block",
                );
            }
            *state = Some(active.advance());
        }
        return instruction(bytes, address, system.text, DecodeStatus::Decoded, None);
    }
    if thumb && thumb_integer::armv8m_pacbti(input) {
        return refusal(
            bytes,
            address,
            DecodeStatus::Unsupported,
            "Armv8.1-M PACBTI requires an M-profile decoder",
        );
    }
    if thumb && let Some(reason) = thumb_integer::register_encoding_problem(input) {
        return refusal(bytes, address, DecodeStatus::InvalidEncoding, reason);
    }
    let single_transfer = if thumb2_prefix {
        match thumb_transfer::check(input, revision) {
            Some(Ok(transfer)) => Some(transfer),
            Some(Err((status, reason))) => {
                return refusal(bytes, address, status, reason);
            }
            None => None,
        }
    } else {
        None
    };
    let dual_transfer = if thumb2_prefix {
        match thumb_dual::decode(input, revision) {
            Some(Ok(dual)) => Some(dual),
            Some(Err((status, reason))) => {
                return refusal(bytes, address, status, reason);
            }
            None => None,
        }
    } else {
        None
    };
    let exclusive = if !thumb || thumb2_prefix {
        match arm_exclusive::decode(input, thumb, revision) {
            Some(Ok(exclusive)) => Some(exclusive),
            Some(Err((status, reason))) => {
                return refusal(bytes, address, status, reason);
            }
            None => None,
        }
    } else {
        None
    };
    let coprocessor = match coprocessor::decode(input, thumb, revision) {
        Some(Ok(decoded)) => Some(decoded),
        Some(Err((status, reason))) => return refusal(bytes, address, status, reason),
        None => None,
    };
    let banked = match arm_banked::decode(input, thumb, revision) {
        Some(Ok(decoded)) => Some(decoded),
        Some(Err((status, reason))) => return refusal(bytes, address, status, reason),
        None => None,
    };
    // Permissive decoding constructs an out-of-range paired register for some
    // nonconforming encodings (e.g. d2 ff 20 41). Strict validation must precede
    // that construction. This is a supported backend setting, not panic recovery.
    let decoder = armv7::InstDecoder::default()
        .with_thumb_mode(thumb)
        .allow_nonconforming(false);
    let literal = match arm_literal::decode(input, thumb) {
        Some(Ok(literal)) => Some(literal),
        Some(Err(reason)) => {
            return refusal(bytes, address, DecodeStatus::InvalidEncoding, reason);
        }
        None => None,
    };
    let supplement = single_transfer
        .and_then(thumb_transfer::SingleTransfer::nop)
        .map(Ok)
        .or_else(|| dual_transfer.as_ref().map(|dual| Ok(dual.instruction)))
        .or_else(|| exclusive.map(Ok))
        .or_else(|| coprocessor.map(Ok))
        .or_else(|| banked.map(Ok))
        .or_else(|| literal.as_ref().map(|literal| Ok(literal.instruction)))
        .or_else(|| armv6_system::exception_call(input, thumb))
        .or_else(|| armv6_system::udf(input, thumb).map(Ok))
        .or_else(|| {
            if thumb {
                armv6_system::thumb_v6t2_exception_return(input, revision)
                    .map(Ok)
                    .or_else(|| thumb_integer::decode(input))
            } else {
                armv6_system::a32_bxj(input)
                    .map(Ok)
                    .or_else(|| a32_multiply::halfword(input))
            }
        });
    let mut decoded = match supplement {
        Some(Ok(value)) => value,
        Some(Err(reason)) => {
            return refusal(bytes, address, DecodeStatus::InvalidEncoding, reason);
        }
        None => match decoder.decode(&mut U8Reader::new(input)) {
            Ok(value) => value,
            Err(error) => {
                let status = if error == armv7::DecodeError::ExhaustedInput {
                    DecodeStatus::Truncated
                } else {
                    DecodeStatus::Unknown
                };
                return if thumb2_prefix {
                    fallback_span(bytes, address, status)
                } else {
                    fallback(bytes, address, mode, status)
                };
            }
        },
    };
    let length = decoded.len().to_const() as usize;
    if length == 0 || length > bytes.len() {
        return fallback(bytes, address, mode, DecodeStatus::Unknown);
    }
    if let Some(revision) = revision {
        let later = literal
            .as_ref()
            .filter(|literal| literal.uses_armv8_sp)
            .map_or_else(
                || revision::since(&decoded, &input[..length]),
                |_| ArmRevision::V8,
            );
        if !revision.includes(later) {
            return requires(&bytes[..length], address, later);
        }
    }
    if let Some(word) = a32_word {
        armv6_system::normalize_a32(&mut decoded, word);
    }
    if thumb
        && length == 4
        && let Err(reason) = thumb_integer::normalize(&mut decoded, input)
    {
        return refusal(
            &bytes[..length],
            address,
            DecodeStatus::InvalidEncoding,
            reason,
        );
    }
    if matches!(decoded.opcode, armv7::Opcode::TBB | armv7::Opcode::TBH)
        && !valid_thumb_table_branch(&input[..length])
    {
        return refusal(
            &bytes[..length],
            address,
            DecodeStatus::InvalidEncoding,
            "invalid Thumb table branch encoding or operands",
        );
    }
    let alu_pc_write = a32_data.and_then(|alu| alu.pc_write(place, revision));
    let branch = if mode == DecodeMode::Arm {
        alu_pc_write
            .and_then(Result::ok)
            .map(Some)
            .or_else(|| arm_branch(&decoded, input, place))
    } else {
        thumb_branch(&decoded, input, place)
    };
    let operand = match &literal {
        Some(literal) => literal.address_operand(place),
        None => single_transfer
            .and_then(|transfer| transfer.address_operand(place))
            .or_else(|| dual_transfer.as_ref()?.address_operand(place))
            .or_else(|| coprocessor::memory_operand(&decoded, place))
            .or_else(|| arm32_address_operand(&input[..length], place, mode)),
    };
    let indirect = branch.is_none() && (alu_pc_write.is_some() || arm32_writes_pc(&decoded));
    if let Some(state) = thumb_it
        && let Err(reason) = apply_thumb_it(
            state,
            &mut decoded,
            input[0],
            length,
            branch.is_some() || indirect,
        )
    {
        return refusal(
            &bytes[..length],
            address,
            DecodeStatus::InvalidEncoding,
            reason,
        );
    }
    let text = if render_text {
        let mut text = a32_data
            .and_then(|alu| alu.pc_relative_text(operand))
            .unwrap_or_else(|| {
                let mut text = TextBuffer::new();
                let _ = write!(text, "{decoded}");
                text.finish()
            });
        if let Some(alu) = a32_data {
            alu.correct_text(&mut text);
        }
        // The backend shows the 16-bit ADR with its offset.
        if thumb
            && decoded.opcode == armv7::Opcode::ADR
            && let Some(AddressOperand::Literal(target)) = operand
            && let Some((start, _)) = text.rsplit_once(", ")
        {
            text = format!("{start}, 0x{:x}", target.get());
        }
        if coprocessor::names_flags_destination(&decoded) {
            text = text.replacen(", pc,", ", apsr_nzcv,", 1);
        }
        if banked.is_some() {
            arm_banked::correct_text(&mut text);
        }
        if thumb {
            if let Some((number, width)) = revision::thumb_hint(&input[..length]) {
                text = revision::hint_text(number, decoded.condition, width, revision);
            }
            if let [0xbf, 0xf3, low, 0x8f] = input[..length]
                && let Some(barrier) = a32_system::barrier(low, &format!("{}.w", decoded.condition))
            {
                text = barrier;
            }
            thumb_integer::correct_multiply_text(&decoded, &input[..length], &mut text);
            if let Some(transfer) = single_transfer {
                transfer.correct_display(&mut text);
            }
        } else {
            correct_a32_multiple_text(decoded.opcode, &mut text);
        }
        show_preindexed_negative_zero(&decoded, &mut text);
        pc_relative_text(
            text,
            branch.map(|target| target.map(|branch| branch.address)),
        )
    } else {
        String::new()
    };
    let mut row = instruction(
        &bytes[..length],
        address,
        text,
        DecodeStatus::Decoded,
        branch.flatten(),
    );
    if ArmRevision::lacks(revision, ArmRevision::V6)
        && a32_word.is_some_and(revision::a32_multiply_overlap)
    {
        row.cpu_note = Some(revision::UNPREDICTABLE);
    }
    row.address_operand = operand;
    row.indirect_branch = indirect;
    row.return_address = match (decoded.opcode, decoded.operands[0]) {
        (armv7::Opcode::BX, armv7::Operand::Reg(reg)) if reg.number() == 14 => {
            Some(ReturnAddress::ArmLink)
        }
        (armv7::Opcode::POP, armv7::Operand::RegList(mask)) if mask & (1 << 15) != 0 => {
            Some(ReturnAddress::Stack)
        }
        _ => None,
    };
    row.ends_preview_block = branch.is_some()
        || matches!(
            decoded.opcode,
            armv7::Opcode::BKPT
                | armv7::Opcode::UDF
                | armv7::Opcode::SVC
                | armv7::Opcode::HVC
                | armv7::Opcode::SMC
                | armv7::Opcode::IT
        );
    row.branch_unavailable = alu_pc_write.and_then(Result::err);
    row
}

fn show_preindexed_negative_zero(decoded: &armv7::Instruction, text: &mut String) {
    use armv7::Operand::RegDerefPreindexOffset;

    // Pre-indexed subtraction of zero has its own encoding.
    if decoded
        .operands
        .iter()
        .any(|operand| matches!(operand, RegDerefPreindexOffset(_, 0, false, _)))
        && let Some(close) = text.find(']')
    {
        text.insert_str(close, ", -0x0");
    }
}

fn correct_a32_multiple_text(opcode: armv7::Opcode, text: &mut String) {
    use armv7::Opcode::{LDM, STM};

    // The backend decodes the P and U fields but misnames the increment-before form.
    let (correction, special_registers) = match opcode {
        LDM(true, true, _, special) => (Some(("ldmia", "ldmib")), special),
        STM(true, true, _, special) => (Some(("stmia", "stmib")), special),
        LDM(_, _, _, special) | STM(_, _, _, special) => (None, special),
        _ => return,
    };
    if let Some((old, new)) = correction
        && text.starts_with(old)
    {
        text.replace_range(..old.len(), new);
    }

    if special_registers {
        // The S bit selects the user register bank or an exception return.
        if let Some((condition, registers)) = text
            .strip_prefix("pop")
            .and_then(|operands| operands.split_once(' '))
        {
            *text = format!("ldm{condition} sp!, {registers}");
        }
        text.push('^');
    }
}

fn arm32_writes_pc(decoded: &armv7::Instruction) -> bool {
    use armv7::{Opcode::*, Operand, Reg};

    match decoded.opcode {
        BX | BXJ | BLX | TBB | TBH | RFE(..) | ERET => true,
        POP | LDM(..) => decoded
            .operands
            .iter()
            .any(|operand| matches!(operand, Operand::RegList(mask) if mask & 0x8000 != 0)),
        LDR | AND | EOR | SUB | RSB | ADD | ADC | SBC | RSC | ORR | MOV | BIC | MVN | LSL | LSR
        | ASR | RRX | ROR => decoded.operands[0] == Operand::Reg(Reg::from_u8(15)),
        _ => false,
    }
}

fn arm32_operand_problem(
    input: &[u8],
    thumb: bool,
    thumb2_prefix: bool,
    revision: Option<ArmRevision>,
) -> Option<(usize, &'static str)> {
    if !thumb {
        let word = u32::from_le_bytes(input.try_into().ok()?);
        // RFE A1 uses an unconditional selector with a fixed lower halfword.
        if word & 0xfe50_0000 == 0xf810_0000 {
            return (word & 0xffff != 0x0a00 || (word >> 16) & 15 == 15)
                .then_some((4, "invalid A32 RFE base register or fixed bits"));
        }
        if word >> 28 == 15 {
            return None;
        }
        // Bit 4 separates register-offset transfers from the A32 media space.
        if word & 0x0e00_0000 == 0x0400_0000 || word & 0x0e00_0010 == 0x0600_0000 {
            return a32_single_transfer_problem(word).map(|reason| (4, reason));
        }
        if let Some(reason) = a32_extra_transfer_problem(word)
            .or_else(|| a32_swap_problem(word))
            .or_else(|| armv6_system::a32_status_register_problem(word, revision))
            .or_else(|| armv6_system::a32_register_branch_problem(word))
            .or_else(|| a32_multiply::scalar_problem(word))
        {
            return Some((4, reason));
        }
        if word & 0x0e00_0000 != 0x0800_0000 {
            return None;
        }
        let registers = word & 0xffff;
        let base = (word >> 16) & 15;
        if registers == 0 || base == 15 {
            return Some((
                4,
                "invalid A32 multiple transfer base or empty register list",
            ));
        }
        let writeback = word & (1 << 21) != 0;
        let special_registers = word & (1 << 22) != 0;
        let load = word & (1 << 20) != 0;
        let loads_pc = load && registers & 0x8000 != 0;
        if writeback && special_registers && !loads_pc {
            return Some((4, "writeback is invalid in an A32 user-register transfer"));
        }
        // Before Armv7 this load leaves the written-back base value unknown.
        // Armv7 and later constrain the encoding, also for exception returns.
        if !ArmRevision::lacks(revision, ArmRevision::V7)
            && load
            && writeback
            && registers & (1 << base) != 0
        {
            return Some((4, "invalid A32 load-multiple writeback to a listed base"));
        }
        return None;
    }

    let first = u16::from_le_bytes(*input.first_chunk()?);
    if !thumb2_prefix {
        if matches!(first, 0xb400 | 0xbc00) || first & 0xf0ff == 0xc000 {
            return Some((2, "empty Thumb multiple transfer register list"));
        }
        return match first & 0xffe0 {
            0xb640 if first & !8 != 0xb650 => Some((2, "invalid Thumb SETEND fixed bits")),
            0xb660 if first & 8 != 0 || first & 7 == 0 => {
                Some((2, "invalid Thumb CPS interrupt mask or fixed bits"))
            }
            _ => None,
        };
    }

    let second = u16::from_le_bytes(input.get(2..4)?.try_into().ok()?);
    if let Some(reason) = armv6_system::thumb_status_register_problem(first, second, revision) {
        return Some((4, reason));
    }
    if matches!(first & 0xffd0, 0xe810 | 0xe990) {
        return (first & 15 == 15 || second != 0xc000)
            .then_some((4, "invalid Thumb RFE base register or fixed bits"));
    }
    // The branch and miscellaneous-control space also contains genuine
    // immediate branches. Only the exception-return selector has this check.
    if first & 0xfff0 == 0xf3d0
        && second & 0xd000 == 0x8000
        && (first != 0xf3de || second & 0xff00 != 0x8f00)
    {
        return Some((4, "invalid Thumb exception-return fixed bits"));
    }

    // T32 STM/LDM, including the wide PUSH and POP aliases. Return-state
    // transfers have separate selectors, even though the opcodes are adjacent.
    if !matches!(first & 0xffc0, 0xe880 | 0xe900) {
        return None;
    }
    let registers = second;
    let base = first & 15;
    let writeback = first & 0x20 != 0;
    let load = first & 0x10 != 0;
    let pc = registers & 0x8000 != 0;
    let lr = registers & 0x4000 != 0;
    if base == 15
        || registers.count_ones() < 2
        || registers & 0x2000 != 0
        || (pc && (!load || lr))
        || (writeback && registers & (1 << base) != 0)
    {
        return Some((4, "invalid wide Thumb multiple transfer operands"));
    }
    None
}

fn a32_single_transfer_problem(word: u32) -> Option<&'static str> {
    let pre_index = word & 0x0100_0000 != 0;
    let writeback_bit = word & 0x0020_0000 != 0;
    let byte = word & 0x0040_0000 != 0;
    let load = word & 0x0010_0000 != 0;
    let base = (word >> 16) & 15;
    let transfer = (word >> 12) & 15;
    if word & 0x0200_0000 != 0 && word & 15 == 15 {
        return Some("PC is invalid as an A32 transfer offset register");
    }
    if transfer == 15 && (byte || (load && !pre_index && writeback_bit)) {
        return Some("PC is invalid as the A32 transfer register for this encoding");
    }
    if (!pre_index || writeback_bit) && (base == 15 || base == transfer) {
        return Some("invalid A32 transfer base register with writeback");
    }
    None
}

fn a32_extra_transfer_problem(word: u32) -> Option<&'static str> {
    let kind = (word >> 5) & 3;
    // Arm DDI 0406C.d, A5.2.8–9. Kind zero belongs to adjacent encodings
    // such as multiply, SWP, and exclusive transfers.
    if word & 0x0e00_0090 != 0x0000_0090 || kind == 0 {
        return None;
    }
    let pre_index = word & 0x0100_0000 != 0;
    let immediate = word & 0x0040_0000 != 0;
    let writeback_bit = word & 0x0020_0000 != 0;
    let dual = word & 0x0010_0000 == 0 && kind != 1;
    let base = (word >> 16) & 15;
    let transfer = (word >> 12) & 15;
    if dual && !pre_index && writeback_bit {
        return Some("unallocated A32 dual transfer addressing mode");
    }
    if dual && (transfer & 1 != 0 || transfer >= 14) {
        return Some("invalid A32 dual transfer register pair");
    }
    if !dual && transfer == 15 {
        return Some("PC is invalid as the A32 halfword or signed transfer register");
    }
    if (!pre_index || writeback_bit)
        && (base == 15 || base == transfer || dual && base == transfer + 1)
    {
        return Some("invalid A32 extra transfer base register with writeback");
    }
    if !immediate {
        let offset = word & 15;
        if word & 0xf00 != 0 || offset == 15 {
            return Some("invalid A32 extra transfer offset register or fixed bits");
        }
        if dual && kind == 2 && (offset == transfer || offset == transfer + 1) {
            return Some("A32 dual load offset overlaps a destination register");
        }
    }
    None
}

fn a32_split_offset(word: u32) -> u32 {
    ((word >> 4) & 0xf0) | (word & 15)
}

fn a32_swap_problem(word: u32) -> Option<&'static str> {
    // DDI 0100I A3.13 and A4.1.27. The backend accepts malformed
    // fixed fields and register combinations in these legacy encodings.
    let base = (word >> 16) & 15;
    let result = (word >> 12) & 15;
    let source = word & 15;
    let fixed = (word >> 8) & 15;
    match word & 0x0ff0_00f0 {
        0x0100_0090 | 0x0140_0090
            if fixed != 0
                || base == 15
                || result == 15
                || source == 15
                || base == source
                || base == result =>
        {
            Some("invalid A32 swap fixed bits or registers")
        }
        _ => None,
    }
}

fn valid_thumb_table_branch(input: &[u8]) -> bool {
    let [a, b, c, d] = input else {
        return false;
    };
    let first = u16::from_le_bytes([*a, *b]);
    let second = u16::from_le_bytes([*c, *d]);
    // The backend leaves some fixed bits and ARMv7 register restrictions
    // unchecked for TBB and TBH. The table base may be PC, but not SP.
    first & 0xfff0 == 0xe8d0
        && second & 0xffe0 == 0xf000
        && first & 15 != 13
        && !matches!(second & 15, 13 | 15)
}

// Arm DDI 0406C.d, ADR, literal loads, and immediate stores with PC as base.
// A word load into PC names a slot without resolving its value.
fn arm32_address_operand(
    bytes: &[u8],
    place: CodePlace,
    mode: DecodeMode,
) -> Option<AddressOperand> {
    let pc = place.literal_base(mode == DecodeMode::Thumb)?;
    let word_aligned = place.is_aligned(4);
    let (pc, displacement, memory, load_pc) = match mode {
        DecodeMode::Arm => {
            let word = u32::from_le_bytes(bytes.try_into().ok()?);
            if word >> 28 == 15 {
                return None;
            }
            let immediate = (word & 0xff).rotate_right(((word >> 8) & 15) * 2);
            let pc_destination = (word >> 12) & 15 == 15;
            match word & 0x0fff_0000 {
                0x028f_0000 if !pc_destination => (pc, immediate, false, false),
                0x024f_0000 if !pc_destination => (pc, immediate.wrapping_neg(), false, false),
                0x059f_0000 => (pc, word & 0xfff, true, pc_destination),
                0x051f_0000 => (pc, (word & 0xfff).wrapping_neg(), true, pc_destination),
                0x058f_0000 | 0x05cf_0000 if word_aligned => (pc, word & 0xfff, true, false),
                0x050f_0000 | 0x054f_0000 if word_aligned => {
                    (pc, (word & 0xfff).wrapping_neg(), true, false)
                }
                _ if word_aligned && matches!(word & 0x0f7f_00f0, 0x014f_00b0 | 0x014f_00f0) => {
                    let offset = a32_split_offset(word);
                    let offset = if word & 0x0080_0000 == 0 {
                        offset.wrapping_neg()
                    } else {
                        offset
                    };
                    (pc, offset, true, false)
                }
                _ => return None,
            }
        }
        DecodeMode::Thumb => {
            let first = u16::from_le_bytes(bytes.get(..2)?.try_into().ok()?);
            let immediate = u32::from(first & 0xff) * 4;
            match (bytes.len(), first & 0xf800) {
                (2, 0xa000) => (pc, immediate, false, false),
                (2, 0x4800) => (pc, immediate, true, false),
                (4, _) => {
                    let second = u16::from_le_bytes(bytes[2..].try_into().ok()?);
                    if first & 0xff7f == 0xf85f {
                        let offset = u32::from(second & 0xfff);
                        let offset = if first & 0x80 == 0 {
                            offset.wrapping_neg()
                        } else {
                            offset
                        };
                        (pc, offset, true, second >> 12 == 15)
                    } else {
                        let register = (second >> 8) & 15;
                        if second & 0x8000 != 0 || register == 15 {
                            return None;
                        }
                        let offset = u32::from(
                            (first & 0x0400) << 1 | (second & 0x7000) >> 4 | second & 0x00ff,
                        );
                        match first & 0xfbff {
                            0xf20f => (pc, offset, false, false),
                            0xf2af => (pc, offset.wrapping_neg(), false, false),
                            _ => return None,
                        }
                    }
                }
                _ => return None,
            }
        }
        _ => return None,
    };
    if load_pc && !place.is_aligned(mode.alignment() as u64) {
        return None;
    }
    let address = VirtualAddress::new(u64::from(pc.wrapping_add(displacement)));
    Some(if load_pc {
        AddressOperand::Indirect {
            slot: address,
            width: 4,
        }
    } else if memory {
        AddressOperand::Memory(address)
    } else {
        AddressOperand::Literal(address)
    })
}

/// The opcode column already shows the bytes, so a row outside the version
/// has only the reason, which then fits into 80 columns.
fn refusal(
    bytes: &[u8],
    address: VirtualAddress,
    status: DecodeStatus,
    reason: &str,
) -> DecodedInstruction {
    if status == DecodeStatus::Unsupported {
        instruction(bytes, address, reason.to_owned(), status, None)
    } else {
        fallback_with_reason(bytes, address, status, reason)
    }
}

fn requires(bytes: &[u8], address: VirtualAddress, version: ArmRevision) -> DecodedInstruction {
    refusal(
        bytes,
        address,
        DecodeStatus::Unsupported,
        &format!("requires {}", version.title()),
    )
}

/// Read a word with wrong should-be bits as ARMv5 and older processors were
/// expected to, and mark the row.
fn decode_a32_should_be(
    word: u32,
    bytes: &[u8],
    address: VirtualAddress,
    revision: Option<ArmRevision>,
    render_text: bool,
) -> Option<DecodedInstruction> {
    let canonical = revision::a32_should_be(word);
    let mut row = decode_arm_inner(
        &canonical?.to_le_bytes(),
        address.into(),
        DecodeMode::Arm,
        Endian::Little,
        revision,
        None,
        render_text,
    );
    if row.status != DecodeStatus::Decoded {
        return None;
    }
    row.bytes[..4].copy_from_slice(&bytes[..4]);
    row.cpu_note = Some(revision::UNPREDICTABLE);
    Some(row)
}

/// A32 instructions that the backend does not decode, with the version that
/// added each one.
fn decode_a32_supplement(
    word: u32,
    revision: Option<ArmRevision>,
) -> Option<(ArmRevision, Result<String, &'static str>)> {
    let condition = (word >> 28) as u8;
    if condition != 0xf
        && word & 0x0fff_0000 == 0x0320_0000
        && !armv6_system::lacks_a32_hints(revision)
    {
        if word & 0xff00 != 0xf000 {
            return Some((ArmRevision::V4T, Err("invalid A32 hint fixed bits")));
        }
        let condition = condition_from_bits(condition);
        let text = revision::hint_text(word as u8, condition, "", revision);
        return Some((ArmRevision::V4T, Ok(text)));
    }
    if condition != 0xf
        && word & 0x0fff_f000 == 0x0320_f000
        && armv6_system::lacks_a32_hints(revision)
    {
        // An MSR with an empty field mask writes nothing. Its words became
        // the hints in ARMv6K and ARMv6T2.
        let condition = condition_from_bits(condition);
        let immediate = (word & 0xff).rotate_right((word >> 8 & 15) * 2);
        let text = format!("msr{condition} cpsr, 0x{immediate:x}");
        return Some((ArmRevision::V4T, Ok(text)));
    }
    if let Some(result) = a32_data_processing::decode_wide_move(word) {
        return Some((ArmRevision::V6T2, result));
    }
    a32_system::decode(word)
        .or_else(|| {
            let since =
                if armv6_media::is_rbit(word) || armv6_media::bit_field_mnemonic(word).is_some() {
                    ArmRevision::V6T2
                } else {
                    ArmRevision::V6
                };
            armv6_media::decode(word).map(|result| (since, result))
        })
        .or_else(|| {
            let since = if word == armv6_system::A32_CLREX {
                ArmRevision::V6K
            } else {
                ArmRevision::V6
            };
            armv6_system::decode(word).map(|result| (since, result))
        })
}

fn apply_thumb_it(
    state: &mut Option<ThumbItState>,
    decoded: &mut armv7::Instruction,
    first_byte: u8,
    length: usize,
    branch: bool,
) -> Result<(), &'static str> {
    use armv7::{ConditionCode, Opcode};

    let active = state.filter(|state| state.active());
    if decoded.opcode == Opcode::IT {
        if active.is_some() {
            return Err("nested Thumb IT instruction");
        }
        *state = Some(ThumbItState(first_byte));
        return Ok(());
    }
    let Some(active) = active else {
        return Ok(());
    };
    if matches!(
        decoded.opcode,
        Opcode::CPS(..) | Opcode::CPS_modeonly | Opcode::SETEND | Opcode::HVC
    ) {
        return Err("instruction is not permitted in a Thumb IT block");
    }
    // MOVS between low registers is a shift by zero.
    if length == 2
        && decoded.opcode == Opcode::LSL
        && decoded.operands[2] == armv7::Operand::Imm12(0)
    {
        return Err("instruction is not permitted in a Thumb IT block");
    }
    if decoded.condition != ConditionCode::AL
        || matches!(decoded.opcode, Opcode::CBZ | Opcode::CBNZ)
    {
        return Err("explicitly conditional instruction inside Thumb IT block");
    }
    if decoded.opcode == Opcode::SMC && !active.last() {
        return Err("SMC requires the final slot of a Thumb IT block");
    }
    if branch && !active.last() {
        return Err("branch before the final instruction of a Thumb IT block");
    }
    // BKPT is unconditional even when it occupies a slot in an IT block.
    if decoded.opcode != Opcode::BKPT {
        decoded.condition = active.condition();
    }
    if length == 2 && !matches!(decoded.opcode, Opcode::CMP | Opcode::CMN | Opcode::TST) {
        decoded.s = false;
    }
    *state = Some(active.advance());
    Ok(())
}

pub(super) fn decode_aarch64(
    bytes: &[u8],
    address: VirtualAddress,
    cpu: Option<CpuProfile>,
) -> DecodedInstruction {
    let mut row = decode_aarch64_inner(bytes, address, true);
    catalog::qualify_a64(&mut row, cpu);
    row
}

fn decode_aarch64_inner(
    bytes: &[u8],
    address: VirtualAddress,
    render_text: bool,
) -> DecodedInstruction {
    let mode = DecodeMode::Aarch64;
    let Ok(encoding) = bytes.try_into() else {
        return fallback(bytes, address, mode, DecodeStatus::Truncated);
    };
    if address.get().checked_add(3).is_none() {
        return fallback_with_reason(
            bytes,
            address,
            DecodeStatus::Unsupported,
            "instruction crosses the 64-bit address space",
        );
    }
    let word = u32::from_le_bytes(encoding);
    if let Some(row) = a64_compare_branch(word, bytes, address, render_text) {
        return row;
    }
    if let Some(reason) = a64_encoding::problem(word)
        .or_else(|| a64_advsimd::problem(word))
        .or_else(|| a64_simd_structure_encoding_problem(word))
    {
        return fallback_with_reason(bytes, address, DecodeStatus::InvalidEncoding, reason);
    }
    if let Some(supplement) = a64_ordered_memory::decode(word, render_text)
        .or_else(|| a64_lsui_atomic::decode(word, render_text))
        .or_else(|| a64_special_memory::decode(word, render_text))
        .or_else(|| a64_mops::decode(word, render_text))
        .or_else(|| a64_fp8_conversion::decode(word, render_text))
        .or_else(|| a64_sve_control::decode(word, render_text))
        .or_else(|| a64_sve_count::decode(word, render_text))
        .or_else(|| a64_sve_arithmetic::decode(word, render_text))
        .or_else(|| a64_sve_data_movement::decode(word, render_text))
        .or_else(|| a64_sve_predicate_flow::decode(word, render_text))
        .or_else(|| a64_sve_logical::decode(word, render_text))
        .or_else(|| a64_sve_shift::decode(word, render_text))
        .or_else(|| a64_sve_compare::decode(word, render_text))
        .or_else(|| a64_sve_float::decode(word, render_text))
        .or_else(|| a64_vector_lookup::decode(word, render_text))
        .or_else(|| a64_system::decode(word, render_text))
    {
        return match supplement {
            Ok(text) => instruction(bytes, address, text, DecodeStatus::Decoded, None),
            Err(reason) => refusal(bytes, address, DecodeStatus::InvalidEncoding, reason),
        };
    }
    if let Some(text) =
        a64_mte::decode(word, render_text).or_else(|| a64_sme_lookup::decode(word, render_text))
    {
        return instruction(bytes, address, text, DecodeStatus::Decoded, None);
    }
    if let Some(text) = a64_scalar::decode(word, render_text)
        .or_else(|| a64_pair::decode_unprivileged(word, render_text))
        .or_else(|| a64_advsimd::decode(word, render_text))
        .or_else(|| a64_matrix_multiply::decode(word, render_text))
        .or_else(|| a64_vector_products::decode(word, render_text))
        .or_else(|| a64_sve_vector_multiply::decode(word, render_text))
        .or_else(|| render_text.then(|| a64_extensions::decode(word)).flatten())
    {
        return instruction(bytes, address, text, DecodeStatus::Decoded, None);
    }
    let mut reader = U8Reader::new(bytes);
    let mut decoded = match a64::InstDecoder::default().decode(&mut reader) {
        Ok(value) => value,
        Err(a64::DecodeError::ExhaustedInput) => {
            return fallback(bytes, address, mode, DecodeStatus::Truncated);
        }
        Err(_) => return fallback(bytes, address, mode, DecodeStatus::Unknown),
    };

    // The backend checks only some of the fixed bits in UDF's upper halfword.
    if decoded.opcode == a64::Opcode::Invalid
        || (decoded.opcode == a64::Opcode::UDF && word >> 16 != 0)
        || !a64_crypto::valid_advsimd_encoding(word, decoded.opcode)
    {
        return fallback(bytes, address, mode, DecodeStatus::Unknown);
    }

    let signing_address = match decoded.opcode {
        a64::Opcode::AUTIASPPC
        | a64::Opcode::AUTIBSPPC
        | a64::Opcode::RETAASPPC
        | a64::Opcode::RETABSPPC => {
            if word & 31 != 31 {
                return fallback_with_reason(
                    bytes,
                    address,
                    DecodeStatus::InvalidEncoding,
                    "reserved PAuth_LR operand field",
                );
            }
            // yaxpeax 0.5.0 complements this field. The ISA subtracts the
            // unsigned scaled displacement directly from the instruction PC.
            let displacement = -i64::from(((word >> 5) & 0xffff) << 2);
            decoded.operands[0] = a64::Operand::PCOffset(displacement);
            true
        }
        a64::Opcode::AUTIASPPCR | a64::Opcode::AUTIBSPPCR => {
            // Rn names an X register, with XZR for encoding 31.
            decoded.operands[0] =
                a64::Operand::Register(a64::SizeCode::X, ((word >> 5) & 31) as u16);
            false
        }
        _ => false,
    };
    let direct = matches!(
        decoded.opcode,
        a64::Opcode::B
            | a64::Opcode::BL
            | a64::Opcode::Bcc(_)
            | a64::Opcode::BCcc(_)
            | a64::Opcode::CBZ
            | a64::Opcode::CBNZ
            | a64::Opcode::TBZ
            | a64::Opcode::TBNZ
    );
    let literal = matches!(decoded.opcode, a64::Opcode::ADR | a64::Opcode::ADRP);
    let memory = matches!(
        decoded.opcode,
        a64::Opcode::LDR | a64::Opcode::LDRSW | a64::Opcode::PRFM
    );
    let target = if direct || literal || memory || signing_address {
        decoded.operands.iter().find_map(|operand| {
            let a64::Operand::PCOffset(displacement) = operand else {
                return None;
            };
            let pc = if decoded.opcode == a64::Opcode::ADRP {
                address.get() & !0xfff
            } else {
                address.get()
            };
            Some(
                pc.checked_add_signed(*displacement)
                    .map(VirtualAddress::new),
            )
        })
    } else {
        None
    };
    let text = if render_text {
        let mut text = TextBuffer::new();
        let _ = a64_encoding::write_instruction(&mut text, word, &mut decoded);
        let overlap = a64_ordered_memory::overlap_note(a64_encoding::constrained_register_overlap(
            word,
            decoded.opcode,
        ));
        text.append(overlap);
        pc_relative_text(text.finish(), target)
    } else {
        String::new()
    };
    let mut row = instruction(&bytes[..4], address, text, DecodeStatus::Decoded, None);
    if let Some(address) = target.flatten() {
        if direct {
            row.direct_branch = Some(BranchTarget { address, mode });
        } else if literal {
            row.address_operand = Some(AddressOperand::Literal(address));
        } else if memory {
            row.address_operand = Some(AddressOperand::Memory(address));
        }
    }
    row.indirect_branch = matches!(
        decoded.opcode,
        a64::Opcode::BR
            | a64::Opcode::BLR
            | a64::Opcode::RET
            | a64::Opcode::BRAA
            | a64::Opcode::BRAAZ
            | a64::Opcode::BRAB
            | a64::Opcode::BRABZ
            | a64::Opcode::BLRAA
            | a64::Opcode::BLRAAZ
            | a64::Opcode::BLRAB
            | a64::Opcode::BLRABZ
            | a64::Opcode::RETAA
            | a64::Opcode::RETAB
            | a64::Opcode::RETAASPPC
            | a64::Opcode::RETABSPPC
            | a64::Opcode::RETAASPPCR
            | a64::Opcode::RETABSPPCR
            | a64::Opcode::ERET
            | a64::Opcode::ERETAA
            | a64::Opcode::ERETAB
            | a64::Opcode::DRPS
    );
    row.return_address = match decoded.opcode {
        a64::Opcode::RET => Some(ReturnAddress::Aarch64Register(((word >> 5) & 31) as u8)),
        a64::Opcode::RETAA
        | a64::Opcode::RETAB
        | a64::Opcode::RETAASPPC
        | a64::Opcode::RETABSPPC
        | a64::Opcode::RETAASPPCR
        | a64::Opcode::RETABSPPCR => Some(ReturnAddress::Aarch64Register(30)),
        a64::Opcode::ERET | a64::Opcode::ERETAA | a64::Opcode::ERETAB => {
            Some(ReturnAddress::Exception)
        }
        _ => None,
    };
    row.ends_preview_block = direct
        || matches!(
            decoded.opcode,
            a64::Opcode::UDF
                | a64::Opcode::BRK
                | a64::Opcode::HLT
                | a64::Opcode::SVC
                | a64::Opcode::HVC
                | a64::Opcode::SMC
                | a64::Opcode::DCPS1
                | a64::Opcode::DCPS2
                | a64::Opcode::DCPS3
        );
    row
}

fn a64_compare_branch(
    word: u32,
    bytes: &[u8],
    pc: VirtualAddress,
    render_text: bool,
) -> Option<DecodedInstruction> {
    // FEAT_CMPBR has register, immediate, and two narrow-register forms.
    let wide = word >> 31 != 0;
    let (mnemonic, immediate) = match word & 0x7f00_c000 {
        0x7400_0000 => ("cb", false),
        0x7400_8000 if !wide => ("cbb", false),
        0x7400_c000 if !wide => ("cbh", false),
        0x7500_0000 | 0x7500_8000 => ("cb", true),
        _ => return None,
    };
    let condition = match ((word >> 21) & 7, immediate) {
        (0, _) => "gt",
        (1, true) => "lt",
        (1, false) => "ge",
        (2, _) => "hi",
        (3, true) => "lo",
        (3, false) => "hs",
        (6, _) => "eq",
        (7, _) => "ne",
        _ => {
            return Some(fallback_with_reason(
                bytes,
                pc,
                DecodeStatus::InvalidEncoding,
                "reserved AArch64 compare-and-branch condition",
            ));
        }
    };
    let displacement = sign_extend((word >> 5) & 0x1ff, 9) * 4;
    let target = pc
        .get()
        .checked_add_signed(displacement)
        .map(VirtualAddress::new);
    let text = if render_text {
        let size = if wide {
            a64::SizeCode::X
        } else {
            a64::SizeCode::W
        };
        let first = a64::Operand::Register(size, (word & 31) as u16);
        let second = if immediate {
            a64::Operand::Immediate((word >> 15) & 63)
        } else {
            a64::Operand::Register(size, ((word >> 16) & 31) as u16)
        };
        pc_relative_text(
            format!("{mnemonic}{condition} {first}, {second}, $"),
            Some(target),
        )
    } else {
        String::new()
    };
    let branch = target.map(|address| BranchTarget {
        address,
        mode: DecodeMode::Aarch64,
    });
    let mut row = instruction(bytes, pc, text, DecodeStatus::Decoded, branch);
    row.ends_preview_block = true;
    Some(row)
}

fn a64_simd_structure_encoding_problem(word: u32) -> Option<&'static str> {
    // Advanced SIMD multiple structures, with or without post-indexing.
    // Single-lane and replicate transfers have a different class and use bit 21.
    if word & 0xbf00_0000 != 0x0c00_0000 {
        return None;
    }
    if word & (1 << 21) != 0 {
        return Some("reserved bit 21 in Advanced SIMD multiple-structure transfer");
    }
    // Q = 0 and size = 3 select .1d. Only LD1 and ST1 permit it.
    let one_doubleword = word & 0x4000_0c00 == 0x0000_0c00;
    let interleaved = matches!((word >> 12) & 0xf, 0 | 4 | 8);
    if one_doubleword && interleaved {
        return Some(".1d is reserved for interleaved Advanced SIMD multiple structures");
    }
    None
}

/// Decode the classic two-halfword form before trying Thumb-2 operand rules.
/// Arm DDI 0406C.d, D12.2 describes the prefix and both suffix encodings.
fn decode_legacy_thumb_link(
    bytes: &[u8],
    input: &[u8],
    place: CodePlace,
    revision: Option<ArmRevision>,
    render_text: bool,
) -> Option<DecodedInstruction> {
    let address = place.address;
    let first = u16::from_le_bytes(*input.first_chunk()?);
    match first & 0xf800 {
        0xe800 | 0xf800 => {
            let (status, reason) =
                if first & 0xf800 == 0xe800 && ArmRevision::lacks(revision, ArmRevision::V5T) {
                    (DecodeStatus::Unsupported, "requires ARMv5T")
                } else if first & 0xf801 == 0xe801 {
                    (
                        DecodeStatus::InvalidEncoding,
                        "invalid Thumb BLX suffix fixed bit",
                    )
                } else {
                    (
                        DecodeStatus::Unsupported,
                        "Thumb BL suffix without its prefix",
                    )
                };
            return Some(refusal(&bytes[..2], address, status, reason));
        }
        0xf000 => {}
        _ => return None,
    }
    let Some(input) = input.first_chunk::<4>() else {
        return Some(fallback_span(bytes, address, DecodeStatus::Truncated));
    };
    let second = u16::from_le_bytes([input[2], input[3]]);
    let Some(mode) = legacy_thumb_link_suffix(second, revision) else {
        return Some(refusal(
            &bytes[..2],
            address,
            DecodeStatus::Unsupported,
            "Thumb BL prefix without its suffix",
        ));
    };
    let (mnemonic, bias) = if mode == DecodeMode::Arm {
        let base = place.literal_base(true).unwrap_or_default();
        let bias = base.wrapping_sub(address.get() as u32) as i32;
        ("blx", bias.into())
    } else {
        ("bl", 4)
    };
    let high = sign_extend(u32::from(first & 0x7ff), 11) * 4096;
    let low = i64::from(second & 0x7ff) * 2;
    let target = relative_arm32_target(address, bias + high + low, mode);
    let text = if render_text {
        pc_relative_text(
            format!("{mnemonic} $"),
            Some(target.map(|target| target.address)),
        )
    } else {
        String::new()
    };
    Some(instruction(
        bytes,
        address,
        text,
        DecodeStatus::Decoded,
        target,
    ))
}

fn legacy_thumb_link_suffix(halfword: u16, revision: Option<ArmRevision>) -> Option<DecodeMode> {
    if halfword & 0xf800 == 0xf800 {
        Some(DecodeMode::Thumb)
    } else if halfword & 0xf801 == 0xe800 && !ArmRevision::lacks(revision, ArmRevision::V5T) {
        Some(DecodeMode::Arm)
    } else {
        None
    }
}

/// Use architectural PC biases from the original encoding. A register branch
/// is resolved here only when its input is the architectural PC.
fn arm_branch(
    decoded: &armv7::Instruction,
    bytes: &[u8],
    place: CodePlace,
) -> Option<Option<BranchTarget>> {
    let address = place.address;
    let word = u32::from_le_bytes(bytes.try_into().ok()?);
    if decoded.opcode == armv7::Opcode::BX && word & 0x0fff_ffff == 0x012f_ff1f {
        return Some(
            relative_arm32_target(address, 8, DecodeMode::Arm).filter(|_| place.is_aligned(4)),
        );
    }
    if !matches!(
        decoded.opcode,
        armv7::Opcode::B | armv7::Opcode::BL | armv7::Opcode::BLX
    ) {
        return None;
    }
    if word & 0x0e00_0000 != 0x0a00_0000 {
        return None;
    }
    let displacement = sign_extend(word & 0x00ff_ffff, 24) * 4 + 8;
    if word >> 28 == 15 {
        Some(relative_arm32_target(
            address,
            displacement + i64::from((word >> 24) & 1) * 2,
            DecodeMode::Thumb,
        ))
    } else {
        Some(relative_arm32_target(
            address,
            displacement,
            DecodeMode::Arm,
        ))
    }
}

fn thumb_branch(
    decoded: &armv7::Instruction,
    bytes: &[u8],
    place: CodePlace,
) -> Option<Option<BranchTarget>> {
    let address = place.address;
    if decoded.opcode == armv7::Opcode::BX && bytes.starts_with(&[0x78, 0x47]) {
        // The narrow BX PC uses PC+4 without silently aligning it down.
        // Special-data validation has already checked the address.
        return Some(relative_arm32_target(address, 4, DecodeMode::Arm));
    }
    if decoded.opcode == armv7::Opcode::MOV && bytes.starts_with(&[0xff, 0x46]) {
        // MOV PC, PC reads the architectural PC and stays in Thumb state.
        return Some(relative_arm32_target(address, 4, DecodeMode::Thumb));
    }
    if decoded.opcode == armv7::Opcode::ADD && bytes.starts_with(&[0xff, 0x44]) {
        // The classic form reads PC+4 twice and writes PC without
        // changing state (DDI 0100I A2.4.3 and A7.1.6).
        let target = u32::try_from(address.get())
            .ok()
            .filter(|_| place.is_aligned(2))
            .map(|source| BranchTarget {
                address: VirtualAddress::new(u64::from(source.wrapping_add(4).wrapping_mul(2))),
                mode: DecodeMode::Thumb,
            });
        return Some(target);
    }
    if !matches!(
        decoded.opcode,
        armv7::Opcode::B
            | armv7::Opcode::BL
            | armv7::Opcode::BLX
            | armv7::Opcode::CBZ
            | armv7::Opcode::CBNZ
    ) {
        return None;
    }
    let first = u16::from_le_bytes(bytes[..2].try_into().ok()?) as u32;
    if !decoded.wide() {
        let displacement = if first & 0xf800 == 0xe000 {
            sign_extend(first & 0x7ff, 11) * 2
        } else if first & 0xf000 == 0xd000 && (first >> 8) & 15 < 14 {
            sign_extend(first & 0xff, 8) * 2
        } else if first & 0xf500 == 0xb100 {
            i64::from(((first >> 3) & 31) | ((first >> 4) & 32)) * 2
        } else {
            return None;
        };
        return Some(relative_arm32_target(
            address,
            displacement + 4,
            DecodeMode::Thumb,
        ));
    }
    let second = u16::from_le_bytes(bytes[2..4].try_into().ok()?) as u32;
    if first & 0xf800 != 0xf000 {
        return None;
    }
    let s = (first >> 10) & 1;
    let j1 = (second >> 13) & 1;
    let j2 = (second >> 11) & 1;
    if second & 0xd000 == 0x8000 && (first >> 6) & 15 < 14 {
        let encoded =
            (s << 20) | (j2 << 19) | (j1 << 18) | ((first & 63) << 12) | ((second & 0x7ff) << 1);
        return Some(relative_arm32_target(
            address,
            sign_extend(encoded, 21) + 4,
            DecodeMode::Thumb,
        ));
    }
    let kind = second & 0xd000;
    if kind != 0x9000 && kind != 0xd000 && !(kind == 0xc000 && second & 1 == 0) {
        return None;
    }
    let i1 = 1 ^ (j1 ^ s);
    let i2 = 1 ^ (j2 ^ s);
    let encoded =
        (s << 24) | (i1 << 23) | (i2 << 22) | ((first & 0x3ff) << 12) | ((second & 0x7ff) << 1);
    let displacement = sign_extend(encoded, 25);
    if kind == 0xc000 {
        // Thumb BLX aligns the architectural PC before switching to ARM state.
        let pc = place
            .literal_base(true)
            .map(|pc| VirtualAddress::new(u64::from(pc)));
        Some(pc.and_then(|pc| relative_arm32_target(pc, displacement, DecodeMode::Arm)))
    } else {
        Some(relative_arm32_target(
            address,
            displacement + 4,
            DecodeMode::Thumb,
        ))
    }
}

/// A32/T32 PC arithmetic is modulo 2^32, independent of the 64-bit file offset.
/// Reject an interpretation whose starting VA does not fit that address space.
fn relative_arm32_target(
    address: VirtualAddress,
    displacement: i64,
    mode: DecodeMode,
) -> Option<BranchTarget> {
    let address = u32::try_from(address.get()).ok()?;
    let displacement = i32::try_from(displacement).ok()?;
    Some(BranchTarget {
        address: VirtualAddress::new(u64::from(address.wrapping_add_signed(displacement))),
        mode,
    })
}

fn a64_stack_or_register(register: u32) -> String {
    if register == 31 {
        "sp".into()
    } else {
        format!("x{register}")
    }
}

fn sign_extend(value: u32, bits: u32) -> i64 {
    i64::from((value << (32 - bits)) as i32 >> (32 - bits))
}

fn pc_relative_text(mut text: String, target: Option<Option<VirtualAddress>>) -> String {
    if let Some(target) = target
        && let Some(start) = text.find('$')
    {
        text.truncate(start);
        if let Some(target) = target {
            let _ = write!(text, "0x{:x}", target.get());
        } else {
            text.push_str("<address out of range>");
        }
        // Branch replacements are small, but preserve the formatter budget.
        let mut bounded = TextBuffer::new();
        bounded.append(&text);
        return bounded.finish();
    }
    text
}
