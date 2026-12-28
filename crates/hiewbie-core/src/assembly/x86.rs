use std::ops::Range;

use iced_x86::{
    Code, CpuidFeature, Decoder, DecoderOptions, Encoder, EncodingKind, Instruction, Mnemonic,
    OpCodeInfo, OpCodeOperandKind as Kind, OpKind, Register,
};

use super::AssemblyError;
use super::syntax::{BranchForm, Memory, Operand, Prefix, Source};
use crate::formats::VirtualAddress;
use crate::instructions::DecodeMode;

enum BindError {
    Mismatch,
    Range(&'static str),
}

/// The distance from the end of an instruction to a branch target or to a memory
/// operand. The field keeps its place and width at every address, also where
/// another form of the same mnemonic falls out of range.
#[derive(Clone, Debug)]
pub(super) struct RelativeDisplacement {
    field: Range<usize>,
    target: u64,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct X86BranchTemplate {
    mode: DecodeMode,
    bytes: Vec<u8>,
    field: Range<usize>,
}

impl X86BranchTemplate {
    pub(super) fn bind(
        &self,
        source: &Source,
        mode: DecodeMode,
    ) -> Result<(Vec<u8>, RelativeDisplacement), AssemblyError> {
        if self.mode != mode {
            return Err(AssemblyError::UnsupportedProfile);
        }
        let [Operand::Number(target)] = source.operands.as_slice() else {
            return Err(AssemblyError::UnsupportedForm(
                "Expected a relative branch target",
            ));
        };
        let displacement = RelativeDisplacement::new(self.field.clone(), *target)?;
        Ok((self.bytes.clone(), displacement))
    }
}

impl RelativeDisplacement {
    /// The field of the operand relative to RIP that has its address from the
    /// source.
    pub(super) fn of_memory(
        source: &Source,
        mode: DecodeMode,
        address: VirtualAddress,
        bytes: &[u8],
    ) -> Result<Option<Self>, AssemblyError> {
        let Some(target) = source.operands.iter().find_map(|operand| match operand {
            Operand::Memory(memory) => memory.relative,
            _ => None,
        }) else {
            return Ok(None);
        };
        let mut decoder =
            Decoder::with_ip(mode.bitness(), bytes, address.get(), DecoderOptions::NONE);
        let decoded = decoder.decode();
        if decoded.memory_base() != Register::RIP {
            return Ok(None);
        }
        let offsets = decoder.get_constant_offsets(&decoded);
        let offset = offsets.displacement_offset();
        let width = offsets.displacement_size();
        if width != 4 || offset + width > bytes.len() {
            return Err(AssemblyError::UnsupportedForm(
                "Invalid displacement field of a memory operand",
            ));
        }
        Self::new(offset..offset + width, target).map(Some)
    }

    pub(super) fn of_branch(
        source: &Source,
        mode: DecodeMode,
        address: VirtualAddress,
        bytes: &[u8],
    ) -> Result<Option<Self>, AssemblyError> {
        let [Operand::Number(target)] = source.operands.as_slice() else {
            return Ok(None);
        };
        let mut decoder =
            Decoder::with_ip(mode.bitness(), bytes, address.get(), DecoderOptions::NONE);
        let decoded = decoder.decode();
        if !matches!(
            decoded.op0_kind(),
            OpKind::NearBranch16 | OpKind::NearBranch32 | OpKind::NearBranch64
        ) {
            return Ok(None);
        }
        let offsets = decoder.get_constant_offsets(&decoded);
        let offset = offsets.immediate_offset();
        let width = offsets.immediate_size();
        if !matches!(width, 1 | 2 | 4) || offset + width > bytes.len() {
            return Err(AssemblyError::UnsupportedForm(
                "Invalid relative branch displacement field",
            ));
        }
        Self::new(offset..offset + width, *target).map(Some)
    }

    fn new(field: Range<usize>, target: i128) -> Result<Self, AssemblyError> {
        let target = u64::try_from(target).map_err(|_| {
            AssemblyError::OutOfRange("The address is outside the virtual address space")
        })?;
        Ok(Self { field, target })
    }

    pub(super) fn template(&self, mode: DecodeMode, bytes: &[u8]) -> X86BranchTemplate {
        let mut bytes = bytes.to_vec();
        bytes[self.field.clone()].fill(0);
        X86BranchTemplate {
            mode,
            bytes,
            field: self.field.clone(),
        }
    }

    fn displacement(&self, address: VirtualAddress, len: usize) -> Option<[u8; 16]> {
        let end = address.get().checked_add(len as u64)?;
        let displacement = i128::from(self.target) - i128::from(end);
        fits_signed(displacement, (self.field.len() * 8) as u32).then(|| displacement.to_le_bytes())
    }

    pub(super) fn append_preview(
        &self,
        address: VirtualAddress,
        template: &[u8],
        output: &mut Vec<Option<u8>>,
    ) {
        let start = output.len();
        output.extend(template.iter().copied().map(Some));
        let field = &mut output[start + self.field.start..start + self.field.end];
        match self.displacement(address, template.len()) {
            Some(displacement) => {
                for (cell, byte) in field.iter_mut().zip(displacement) {
                    *cell = Some(byte);
                }
            }
            None => field.fill(None),
        }
    }

    /// `mask` selects the bits of the last byte that count, if it is behind
    /// the field.
    pub(super) fn matches(
        &self,
        address: VirtualAddress,
        template: &[u8],
        actual: &[u8],
        mask: u8,
    ) -> bool {
        let same_end = |expected: &[u8], actual: &[u8]| {
            expected.split_last().zip(actual.split_last()).is_none_or(
                |((expected, first), (actual, second))| {
                    first == second && expected & mask == actual & mask
                },
            )
        };
        actual.len() == template.len()
            && actual[..self.field.start] == template[..self.field.start]
            && same_end(&template[self.field.end..], &actual[self.field.end..])
            && self
                .displacement(address, template.len())
                .is_some_and(|displacement| {
                    actual[self.field.clone()] == displacement[..self.field.len()]
                })
    }
}

/// Alternatives are ordered by length and then by their bytes. The forms with a
/// RIP operand come first when the source has one address for both forms.
/// `wraps` lets a 16-bit displacement wrap in the 64 KiB of the instruction.
pub(super) fn encode(
    source: &Source,
    mode: DecodeMode,
    address: VirtualAddress,
    wraps: bool,
) -> Result<Vec<Vec<u8>>, AssemblyError> {
    let absolute = encode_form(source, mode, address, wraps);
    let relative = source.rip_form();
    match relative.map(|source| encode_form(&source, mode, address, wraps)) {
        Some(Ok(mut encodings)) => {
            let absolute = absolute.unwrap_or_default().into_iter();
            for encoding in absolute {
                if !encodings.contains(&encoding) {
                    encodings.push(encoding);
                }
            }
            Ok(encodings)
        }
        Some(Err(error @ AssemblyError::OutOfRange(_))) => absolute.map_err(|_| error),
        Some(Err(_)) | None => absolute,
    }
}

fn encode_form(
    source: &Source,
    mode: DecodeMode,
    address: VirtualAddress,
    wraps: bool,
) -> Result<Vec<Vec<u8>>, AssemblyError> {
    let bitness = mode.bitness();
    let mut encodings = Vec::new();
    let mut range_error = None;
    let ip = address.get();
    if source.mnemonic == Mnemonic::Nop
        && source.operands.is_empty()
        && matches!(source.prefix, Prefix::None)
    {
        return nop_encodings(bitness, ip);
    }
    let mut supported_opcode = false;
    let mut memory_width = None;
    let rip_address = source
        .operands
        .iter()
        .any(|operand| matches!(operand, Operand::Memory(memory) if memory.rip_address));
    for code in Code::values().filter(|code| code.mnemonic() == source.mnemonic) {
        let info = code.op_code();
        if !info.is_instruction()
            || !info.is_available_in_mode(bitness)
            || !supported_family(code, info)
        {
            continue;
        }
        supported_opcode = true;
        let mut instruction = Instruction::default();
        instruction.set_code(code);
        let width = info.memory_size().size();
        let branch = match bind(&mut instruction, source, info, bitness) {
            Ok(branch) => branch,
            Err(BindError::Mismatch) => continue,
            Err(BindError::Range(reason)) => {
                range_error = Some(reason);
                continue;
            }
        };
        let vex_prefixes: &[(bool, u32)] = match info.encoding() {
            EncodingKind::VEX if info.is_wig() => &[(false, 0), (true, 0), (true, 1)],
            EncodingKind::VEX => &[(false, 0), (true, 0)],
            _ => &[(false, 0)],
        };
        let base = instruction.memory_base();
        let displacement_size = instruction.memory_displ_size();
        let has_short_base_relative_form = base.is_gpr() && displacement_size <= 1;
        // Iced represents the full displacement with the address size, even
        // though 64-bit addressing encodes that displacement in four bytes.
        let displacement_sizes = [
            Some(displacement_size),
            (has_short_base_relative_form && displacement_size == 0).then_some(1),
            has_short_base_relative_form.then_some(base.size() as u32),
        ];
        let variants = displacement_sizes
            .into_iter()
            .flatten()
            .flat_map(|size| vex_prefixes.iter().map(move |&prefix| (size, prefix)));
        for (size, (prevent_vex2, ignored_w)) in variants {
            let mut instruction = instruction;
            instruction.set_memory_displ_size(size);
            let mut encoder = Encoder::new(bitness);
            encoder.set_prevent_vex2(prevent_vex2);
            encoder.set_vex_wig(ignored_w);
            let (bytes, end) = match encode_candidate(instruction, ip, encoder, rip_address) {
                Ok(encoded) => encoded,
                Err(BindError::Mismatch) => {
                    if branch.is_some() {
                        range_error =
                            Some("Branch target is outside the selected displacement width");
                    }
                    continue;
                }
                Err(BindError::Range(reason)) => {
                    range_error = Some(reason);
                    continue;
                }
            };
            if let Some((target, bits)) = branch {
                let displacement = if wraps && target >> 16 == ip >> 16 {
                    i128::from((target as u16).wrapping_sub(end as u16) as i16)
                } else {
                    i128::from(target) - i128::from(end)
                };
                if !fits_signed(displacement, bits) {
                    range_error = Some("Branch target is outside the selected displacement width");
                    continue;
                }
            }
            // Reject reserved encodings and aliases that decode as another mnemonic,
            // such as the accumulator XCHG opcode that is treated as NOP.
            let decoded = Decoder::with_ip(bitness, &bytes, ip, DecoderOptions::NONE).decode();
            if decoded.len() != bytes.len() || decoded.mnemonic() != source.mnemonic {
                continue;
            }
            if width != 0
                && source
                    .operands
                    .iter()
                    .any(|op| matches!(op, Operand::Memory(_)))
                && memory_width
                    .replace(width)
                    .is_some_and(|previous| previous != width)
            {
                return Err(AssemblyError::AmbiguousMemorySize);
            }
            encodings.push(bytes);
        }
    }
    if encodings.is_empty() {
        return Err(if let Some(reason) = range_error {
            AssemblyError::OutOfRange(reason)
        } else if supported_opcode {
            AssemblyError::UnsupportedForm("Unsupported operand form or instruction prefix")
        } else {
            AssemblyError::UnsupportedForm("Instruction family is unavailable in this mode")
        });
    }
    if source.mnemonic == Mnemonic::Int && matches!(source.operands[..], [Operand::Number(3)]) {
        // Decode shows the breakpoint opcode as `int 3`.
        encodings.push(vec![0xCC]);
    }
    encodings.sort_by(|a, b| (a.len(), a).cmp(&(b.len(), b)));
    encodings.dedup();
    Ok(encodings)
}

fn encode_candidate(
    mut instruction: Instruction,
    ip: u64,
    mut encoder: Encoder,
    rip_address: bool,
) -> Result<(Vec<u8>, u64), BindError> {
    let eip_relative = instruction.memory_base() == Register::EIP;
    // `bind` leaves a displacement here, or an address that has no signed
    // 32-bit form.
    let ip_operand = instruction
        .is_ip_rel_memory_operand()
        .then(|| instruction.memory_displacement64());
    if ip_operand.is_some() {
        instruction.set_memory_displacement64(if eip_relative {
            u64::from(ip as u32)
        } else {
            ip
        });
    }
    let length = encoder
        .encode(&instruction, ip)
        .map_err(|_| BindError::Mismatch)?;
    let end = ip.checked_add(length as u64).ok_or(BindError::Range(
        "Instruction end exceeds the virtual address space",
    ))?;
    let mut bytes = encoder.take_buffer();
    if let Some(operand) = ip_operand {
        let distance = i32::try_from(operand as i64).ok();
        let Some(displacement) = distance.filter(|_| !rip_address) else {
            instruction.set_memory_displacement64(operand);
            encoder
                .encode(&instruction, ip)
                .ok()
                .filter(|&size| size == length)
                .ok_or(BindError::Range(
                    "Memory address is too far for a signed 32-bit displacement",
                ))?;
            return Ok((encoder.take_buffer(), end));
        };
        let target = if eip_relative {
            Some(u64::from((end as u32).wrapping_add_signed(displacement)))
        } else {
            end.checked_add_signed(i64::from(displacement))
        }
        .ok_or(BindError::Range(
            "RIP-relative address exceeds the virtual address space",
        ))?;
        instruction.set_memory_displacement64(target);
        if !matches!(encoder.encode(&instruction, ip), Ok(size) if size == length) {
            return Err(BindError::Range(
                "Instruction-pointer-relative displacement could not be encoded",
            ));
        }
        bytes = encoder.take_buffer();
    }
    Ok((bytes, end))
}

fn nop_encodings(bitness: u32, ip: u64) -> Result<Vec<Vec<u8>>, AssemblyError> {
    // CommandSelect in HIEW offers these nine sequences at 32/64 bits.
    // 16-bit address decoding changes the multi-byte ModR/M lengths.
    const SEQUENCES: &[&[u8]] = &[
        &[0x90],
        &[0x66, 0x90],
        &[0x0F, 0x1F, 0x00],
        &[0x0F, 0x1F, 0x40, 0],
        &[0x0F, 0x1F, 0x44, 0, 0],
        &[0x66, 0x0F, 0x1F, 0x44, 0, 0],
        &[0x0F, 0x1F, 0x80, 0, 0, 0, 0],
        &[0x0F, 0x1F, 0x84, 0, 0, 0, 0, 0],
        &[0x66, 0x0F, 0x1F, 0x84, 0, 0, 0, 0, 0],
    ];
    let count = if bitness == 16 { 1 } else { SEQUENCES.len() };
    let choices: Vec<_> = SEQUENCES[..count]
        .iter()
        .filter(|bytes| ip.checked_add(bytes.len() as u64).is_some())
        .map(|bytes| bytes.to_vec())
        .collect();
    if choices.is_empty() {
        return Err(AssemblyError::OutOfRange(
            "Instruction end exceeds the virtual address space",
        ));
    }
    Ok(choices)
}

fn supported_family(code: Code, info: &OpCodeInfo) -> bool {
    use CpuidFeature::*;
    // The listing calls PREFETCHW `prefetch`, as HIEW does, and the manuals
    // give this name to another instruction.
    if code.mnemonic() == Mnemonic::Prefetch {
        return false;
    }
    let features = code.cpuid_features();
    match info.encoding() {
        EncodingKind::Legacy => features.iter().all(|feature| {
            matches!(
                feature,
                INTEL8086
                    | INTEL186
                    | INTEL286
                    | INTEL386
                    | INTEL486
                    | X64
                    | CMOV
                    | CPUID
                    | CX8
                    | CMPXCHG16B
                    | FPU
                    | FPU287
                    | FPU387
                    | FXSR
                    | MMX
                    | SSE
                    | SSE2
                    | SSE3
                    | SSSE3
                    | SSE4_1
                    | SSE4_2
                    | AES
                    | PCLMULQDQ
                    | POPCNT
                    | LZCNT
                    | CLFSH
                    | SEP
                    | SYSCALL
                    | MULTIBYTENOP
                    | PAUSE
                    | TSC
                    | RDTSCP
                    | XSAVE
                    | XSAVEOPT
                    | BMI1
                    | CLDEMOTE
                    | D3NOW
                    | MSR
                    | PREFETCHW
                    | RDPMC
                    | SMM
                    | SMX
                    | SSE4A
                    | VMX
            )
        }),
        EncodingKind::VEX => {
            // The 16-bit text assembler accepts VEX even though the listing
            // decodes C4 and C5 as legacy opcodes. Keep the two policies separate.
            matches!(features, [AVX] | [FMA] | [AES, AVX] | [PCLMULQDQ, AVX])
        }
        _ => false,
    }
}

fn bind(
    instruction: &mut Instruction,
    source: &Source,
    info: &OpCodeInfo,
    bitness: u32,
) -> Result<Option<(u64, u32)>, BindError> {
    use Kind::*;
    let kinds = info.op_kinds();
    let width_selected = source.operands.iter().any(|operand| match operand {
        Operand::Register(register) => register.is_gpr(),
        Operand::Memory(memory) => memory.size.is_some(),
        _ => false,
    });
    let operand_size = info.operand_size();
    // A number of more than 16 bits needs the prefix in 16-bit code.
    let long_number = bitness == 16
        && operand_size == 32
        && matches!(source.operands[..], [Operand::Number(value)] if !fits_bits(value, 16));
    let usual_size = match source.mnemonic {
        Mnemonic::Push if long_number => true,
        Mnemonic::Push | Mnemonic::Pop | Mnemonic::Ret => operand_size == bitness,
        // A far return pops 32-bit values in 64-bit code. The form with REX.W
        // has the same name.
        Mnemonic::Retf => operand_size == bitness || (bitness == 64 && operand_size == 32),
        _ => true,
    };
    if !width_selected && operand_size != 0 && !usual_size {
        return Err(BindError::Mismatch);
    }
    match source.prefix {
        Prefix::None => {}
        Prefix::Lock
            if info.can_use_lock_prefix()
                && matches!(source.operands.first(), Some(Operand::Memory(_))) =>
        {
            instruction.set_has_lock_prefix(true);
        }
        Prefix::Rep if info.can_use_rep_prefix() => instruction.set_has_rep_prefix(true),
        // The processor repeats every string instruction, and Decode shows it.
        Prefix::Repne if info.can_use_repne_prefix() || info.can_use_rep_prefix() => {
            instruction.set_has_repne_prefix(true);
        }
        _ => return Err(BindError::Mismatch),
    }
    let implied = implied_operands(source);
    let operands = implied.as_deref().unwrap_or(&source.operands);
    if operands.is_empty() && !kinds.is_empty() {
        let address_size = info.address_size();
        if address_size != 0 && address_size != bitness {
            return Err(BindError::Mismatch);
        }
        // `stosb`, `insb` and the like also imply their register.
        let string = kinds.iter().any(|kind| matches!(kind, seg_rSI | es_rDI));
        for (index, &kind) in kinds.iter().enumerate() {
            let register = match kind {
                al => Register::AL,
                ax => Register::AX,
                eax => Register::EAX,
                rax => Register::RAX,
                dx => Register::DX,
                _ => Register::None,
            };
            if register != Register::None && string {
                instruction.set_op_register(index as u32, register);
                continue;
            }
            if kind == seg_rBX_al {
                instruction.set_op_kind(index as u32, OpKind::Memory);
                instruction.set_memory_base(match bitness {
                    16 => Register::BX,
                    32 => Register::EBX,
                    _ => Register::RBX,
                });
                instruction.set_memory_index(Register::AL);
                continue;
            }
            let op = match (kind, bitness) {
                (seg_rSI, 16) => OpKind::MemorySegSI,
                (seg_rSI, 32) => OpKind::MemorySegESI,
                (seg_rSI, _) => OpKind::MemorySegRSI,
                (es_rDI, 16) => OpKind::MemoryESDI,
                (es_rDI, 32) => OpKind::MemoryESEDI,
                (es_rDI, _) => OpKind::MemoryESRDI,
                _ => return Err(BindError::Mismatch),
            };
            instruction.set_op_kind(index as u32, op);
        }
        return Ok(Option::None);
    }
    // The text of `maskmovq` leaves out the memory at DS:DI.
    let hidden = usize::from(kinds.first() == Some(&seg_rDI));
    if hidden + operands.len() != kinds.len() {
        return Err(BindError::Mismatch);
    }
    if hidden != 0 {
        instruction.set_op_kind(
            0,
            match bitness {
                16 => OpKind::MemorySegDI,
                32 => OpKind::MemorySegEDI,
                _ => OpKind::MemorySegRDI,
            },
        );
    }
    if source.branch_form == BranchForm::FarMemory
        && (!instruction.is_jmp_far_indirect() && !instruction.is_call_far_indirect())
    {
        return Err(BindError::Mismatch);
    }
    if source.branch_form != BranchForm::FarMemory
        && (instruction.is_jmp_far_indirect() || instruction.is_call_far_indirect())
    {
        return Err(BindError::Mismatch);
    }
    let mut branch = Option::None;
    for (index, (&kind, &operand)) in kinds.iter().skip(hidden).zip(operands).enumerate() {
        let index = index + hidden;
        let index = index as u32;
        let relative = match kind {
            br16_1 => Some((16, 8)),
            br32_1 => Some((32, 8)),
            br64_1 => Some((64, 8)),
            br16_2 => Some((16, 16)),
            br32_4 => Some((32, 32)),
            br64_4 => Some((64, 32)),
            _ => std::option::Option::None,
        };
        if let Some((ip_bits, displacement_bits)) = relative {
            let short = displacement_bits == 8;
            if ip_bits != bitness
                || (source.mnemonic == Mnemonic::Jmp
                    && short != (source.branch_form == BranchForm::Short))
            {
                return Err(BindError::Mismatch);
            }
            let Operand::Number(value) = operand else {
                return Err(BindError::Mismatch);
            };
            let target = u64::try_from(value).map_err(|_| {
                BindError::Range("Branch target is outside the virtual address space")
            })?;
            // Short and near 16/32-bit encodings use the low architectural IP.
            // The caller also checks the displacement in the full linear address space.
            match ip_bits {
                16 => {
                    instruction.set_op_kind(index, OpKind::NearBranch16);
                    instruction.set_near_branch16(target as u16);
                }
                32 => {
                    instruction.set_op_kind(index, OpKind::NearBranch32);
                    instruction.set_near_branch32(target as u32);
                }
                _ => {
                    instruction.set_op_kind(index, OpKind::NearBranch64);
                    instruction.set_near_branch64(target);
                }
            }
            branch = Some((target, displacement_bits));
            continue;
        }
        if source.branch_form == BranchForm::Short {
            return Err(BindError::Mismatch);
        }
        match operand {
            Operand::Register(register) => {
                let register = selector_register(source.mnemonic, index, kind, register);
                if !register_matches(kind, register) {
                    return Err(BindError::Mismatch);
                }
                instruction.set_op_register(index, register);
            }
            Operand::Number(value) => immediate(instruction, index, kind, value)?,
            Operand::Memory(mut memory) => {
                if memory.size.is_none() {
                    memory.size = match source.mnemonic {
                        Mnemonic::Nop => Some(if bitness == 16 { 2 } else { 4 }),
                        // Decode names the size of the two longer forms.
                        Mnemonic::Fisttp => Some(2),
                        // Decode names only the size of the 64-bit form.
                        Mnemonic::Cvtsi2sd | Mnemonic::Cvtsi2ss => Some(4),
                        // The size of the x87 state has no name in the source.
                        Mnemonic::Fldenv | Mnemonic::Fnstenv => {
                            Some(if bitness == 16 { 14 } else { 28 })
                        }
                        Mnemonic::Frstor | Mnemonic::Fnsave => {
                            Some(if bitness == 16 { 94 } else { 108 })
                        }
                        Mnemonic::Call | Mnemonic::Jmp
                            if source.branch_form != BranchForm::FarMemory =>
                        {
                            Some((bitness / 8) as usize)
                        }
                        _ => Option::None,
                    };
                }
                set_memory(instruction, index, kind, info, memory, bitness)?;
            }
            Operand::Far { selector, offset } => {
                let long = bitness == 32 || (bitness == 16 && !fits_bits(offset, 16));
                if (kind == farbr2_2 && bitness != 16) || (kind == farbr4_2 && !long) {
                    return Err(BindError::Mismatch);
                }
                set_far(instruction, index, kind, selector, offset)?;
            }
        }
    }
    Ok(branch)
}

/// The operands that the manuals and Decode leave out: ST(0) of a comparison
/// or an exchange, both registers of an operation that pops, and the source of
/// a multiplication by a constant when it is the destination too.
fn implied_operands(source: &Source) -> Option<Vec<Operand>> {
    use Mnemonic::{Faddp, Fcom, Fcomp, Fdivp, Fdivrp, Fmulp, Fsubp, Fsubrp, Fucom, Fucomp, Fxch};
    if let (Mnemonic::Imul, &[target @ Operand::Register(_), factor @ Operand::Number(_)]) =
        (source.mnemonic, source.operands.as_slice())
    {
        return Some(vec![target, target, factor]);
    }
    let [first, second] = match (source.mnemonic, source.operands.as_slice()) {
        (Fcom | Fcomp | Fucom | Fucomp | Fxch, []) => [Register::ST0, Register::ST1],
        (Fcom | Fcomp | Fucom | Fucomp | Fxch, &[Operand::Register(other)]) if other.is_st() => {
            [Register::ST0, other]
        }
        (Faddp | Fdivp | Fdivrp | Fmulp | Fsubp | Fsubrp, []) => [Register::ST1, Register::ST0],
        _ => return None,
    };
    Some(vec![Operand::Register(first), Operand::Register(second)])
}

/// LAR and LSL read a 16-bit selector in every operand size. Decode shows it as
/// a 16-bit register, and the encoding is the one of the full register.
fn selector_register(mnemonic: Mnemonic, index: u32, kind: Kind, register: Register) -> Register {
    if index == 1
        && matches!(mnemonic, Mnemonic::Lar | Mnemonic::Lsl)
        && matches!(kind, Kind::r32_or_mem | Kind::r64_or_mem)
        && register.is_gpr16()
    {
        if kind == Kind::r32_or_mem {
            register.full_register32()
        } else {
            register.full_register()
        }
    } else {
        register
    }
}

fn register_matches(kind: Kind, register: Register) -> bool {
    use Kind::*;
    match kind {
        r8_or_mem | r8_reg | r8_opcode => register.is_gpr8(),
        r16_or_mem | r16_reg | r16_rm | r16_opcode => register.is_gpr16(),
        r32_or_mem | r32_reg | r32_rm | r32_opcode | r32_vvvv => register.is_gpr32(),
        r64_or_mem | r64_reg | r64_rm | r64_opcode | r64_vvvv => register.is_gpr64(),
        seg_reg => register.is_segment_register(),
        mm_or_mem | mm_reg | mm_rm => register.is_mm(),
        xmm_or_mem | xmm_reg | xmm_rm | xmm_vvvv | xmm_is4 => register.is_xmm(),
        ymm_or_mem | ymm_reg | ymm_rm | ymm_vvvv | ymm_is4 => register.is_ymm(),
        cr_reg => register.is_cr(),
        dr_reg => register.is_dr(),
        tr_reg => register.is_tr(),
        sti_opcode => register.is_st(),
        es => register == Register::ES,
        cs => register == Register::CS,
        ss => register == Register::SS,
        ds => register == Register::DS,
        fs => register == Register::FS,
        gs => register == Register::GS,
        al => register == Register::AL,
        cl => register == Register::CL,
        ax => register == Register::AX,
        dx => register == Register::DX,
        eax => register == Register::EAX,
        rax => register == Register::RAX,
        st0 => register == Register::ST0,
        _ => false,
    }
}

fn set_memory(
    instruction: &mut Instruction,
    index: u32,
    kind: Kind,
    info: &OpCodeInfo,
    memory: Memory,
    bitness: u32,
) -> Result<(), BindError> {
    use Kind::*;
    if !matches!(
        kind,
        mem_offs
            | mem
            | r8_or_mem
            | r16_or_mem
            | r32_or_mem
            | r64_or_mem
            | mm_or_mem
            | xmm_or_mem
            | ymm_or_mem
    ) || memory
        .size
        .is_some_and(|size| size != info.memory_size().size())
    {
        return Err(BindError::Mismatch);
    }
    if matches!(memory.base, Register::RIP | Register::EIP) {
        if bitness != 64 || kind == mem_offs || memory.index != Register::None {
            return Err(BindError::Mismatch);
        }
        if !memory.rip_address && !fits_signed(memory.displacement, 32) {
            return Err(BindError::Range(
                "Instruction-pointer-relative displacement does not fit 32 bits",
            ));
        }
        instruction.set_op_kind(index, OpKind::Memory);
        instruction.set_memory_base(memory.base);
        instruction.set_segment_prefix(memory.segment);
        instruction.set_memory_displ_size(memory.base.size() as u32);
        instruction.set_memory_displacement64(memory.displacement as u64);
        return Ok(());
    }
    let mut address_bits = bitness;
    for reg in [memory.base, memory.index] {
        if reg != Register::None {
            address_bits = (reg.size() * 8) as u32;
            break;
        }
    }
    if address_bits < 16
        || (bitness == 64 && address_bits == 16)
        || (bitness != 64 && address_bits == 64)
        || (memory.index != Register::None && memory.index.size() * 8 != address_bits as usize)
        || (address_bits == 16 && memory.scale != 1)
        || (kind == mem_offs && (memory.base != Register::None || memory.index != Register::None))
    {
        return Err(BindError::Mismatch);
    }
    let displacement = memory.displacement;
    // An address without registers can have 32 bits in 16-bit code.
    if address_bits == 16
        && memory.base == Register::None
        && memory.index == Register::None
        && !fits_bits(displacement, 16)
    {
        address_bits = 32;
    }
    if address_bits == 64 && kind != mem_offs {
        let fits = same_sign_extended_bits(displacement, 32, 64);
        // Code shows the address of a RIP operand. A higher address without
        // registers has no other form.
        if !fits
            && fits_bits(displacement, 64)
            && memory.base == Register::None
            && memory.index == Register::None
        {
            instruction.set_op_kind(index, OpKind::Memory);
            instruction.set_memory_base(Register::RIP);
            instruction.set_segment_prefix(memory.segment);
            instruction.set_memory_displ_size(8);
            instruction.set_memory_displacement64(displacement as u64);
            return Ok(());
        }
        if !fits_bits(displacement, 64) || !fits {
            return Err(BindError::Range(
                "Memory displacement does not fit a signed 32-bit field",
            ));
        }
    } else if !fits_bits(displacement, address_bits) {
        return Err(BindError::Range(
            "Memory address does not fit the selected address size",
        ));
    }
    instruction.set_op_kind(index, OpKind::Memory);
    instruction.set_memory_base(memory.base);
    instruction.set_memory_index(memory.index);
    instruction.set_memory_index_scale(memory.scale);
    instruction.set_segment_prefix(memory.segment);
    let displacement_mask = ((1_i128 << address_bits) - 1) as u64;
    instruction.set_memory_displacement64(displacement as u64 & displacement_mask);
    instruction.set_memory_displ_size(
        if memory.base == Register::None && memory.index == Register::None {
            address_bits / 8
        } else if displacement == 0 {
            0
        } else if same_sign_extended_bits(displacement, 8, address_bits) {
            1
        } else {
            address_bits / 8
        },
    );
    Ok(())
}

fn set_far(
    instruction: &mut Instruction,
    index: u32,
    kind: Kind,
    selector: i128,
    offset: i128,
) -> Result<(), BindError> {
    match kind {
        Kind::farbr2_2 => {
            let offset = u16::try_from(offset)
                .map_err(|_| BindError::Range("Far offset does not fit 16 bits"))?;
            instruction.set_op_kind(index, OpKind::FarBranch16);
            instruction.set_far_branch16(offset);
        }
        Kind::farbr4_2 => {
            let offset = u32::try_from(offset)
                .map_err(|_| BindError::Range("Far offset does not fit 32 bits"))?;
            instruction.set_op_kind(index, OpKind::FarBranch32);
            instruction.set_far_branch32(offset);
        }
        _ => return Err(BindError::Mismatch),
    }
    let selector = u16::try_from(selector)
        .map_err(|_| BindError::Range("Far selector does not fit 16 bits"))?;
    instruction.set_far_branch_selector(selector);
    Ok(())
}

fn immediate(
    instruction: &mut Instruction,
    index: u32,
    kind: Kind,
    value: i128,
) -> Result<(), BindError> {
    use Kind::*;
    let (op, bits, width) = match kind {
        imm8 => {
            let op = if instruction
                .op_kinds()
                .take(index as usize)
                .any(|kind| matches!(kind, OpKind::Immediate8 | OpKind::Immediate16))
            {
                OpKind::Immediate8_2nd
            } else {
                OpKind::Immediate8
            };
            (op, 8, 8)
        }
        imm8_const_1 if value == 1 => (OpKind::Immediate8, 8, 8),
        imm16 => (OpKind::Immediate16, 16, 16),
        imm32 => (OpKind::Immediate32, 32, 32),
        imm64 => (OpKind::Immediate64, 64, 64),
        imm8sex16 => (OpKind::Immediate8to16, 8, 16),
        imm8sex32 => (OpKind::Immediate8to32, 8, 32),
        imm8sex64 => (OpKind::Immediate8to64, 8, 64),
        imm32sex64 => (OpKind::Immediate32to64, 32, 64),
        _ => return Err(BindError::Mismatch),
    };
    if !fits_bits(value, width) || (bits < width && !same_sign_extended_bits(value, bits, width)) {
        return Err(BindError::Range(
            "Immediate is outside the selected operand width",
        ));
    }
    instruction.set_op_kind(index, op);
    instruction
        .try_set_immediate_u64(index, value as u64)
        .map_err(|_| BindError::Mismatch)
}

pub(super) fn fits_signed(value: i128, bits: u32) -> bool {
    let sign = 1_i128 << (bits - 1);
    (-sign..sign).contains(&value)
}

fn fits_bits(value: i128, bits: u32) -> bool {
    (-(1_i128 << (bits - 1))..(1_i128 << bits)).contains(&value)
}

fn same_sign_extended_bits(value: i128, bits: u32, width: u32) -> bool {
    let sign = 1_i128 << (bits - 1);
    let narrow = (value & (sign * 2 - 1)) ^ sign;
    let mask = (1_i128 << width) - 1;
    (narrow - sign) & mask == value & mask
}
