//! A32 data-processing operand rules and file-independent PC writes.

use super::{armv6_media::REGISTERS, condition_from_bits};
use crate::formats::VirtualAddress;
use crate::instructions::{AddressOperand, ArmRevision, BranchTarget, DecodeMode};

// DDI 0406C.d, MOV (immediate) A2 and MOVT A1. Neither writes PC.
pub(super) fn wide_move_mnemonic(word: u32) -> Option<&'static str> {
    match word & 0x0ff0_0000 {
        0x0300_0000 => Some("movw"),
        0x0340_0000 => Some("movt"),
        _ => None,
    }
}

pub(super) fn decode_wide_move(word: u32) -> Option<Result<String, &'static str>> {
    let condition = (word >> 28) as u8;
    if condition == 15 {
        return None;
    }
    let mnemonic = wide_move_mnemonic(word)?;
    let condition = condition_from_bits(condition);
    let immediate = ((word >> 4) & 0xf000) | (word & 0xfff);
    let destination = REGISTERS
        .get(((word >> 12) & 15) as usize)
        .ok_or("PC is invalid as the A32 wide move destination");
    Some(destination.map(|rd| format!("{mnemonic}{condition} {rd}, 0x{immediate:x}")))
}

#[derive(Clone, Copy)]
pub(super) struct DataProcessing(u32);

impl DataProcessing {
    pub(super) fn from_word(word: u32) -> Option<Self> {
        let instruction = Self(word);
        // DDI 0406C.d, A5.2. Multiply, extra transfers and miscellaneous
        // instructions share this space, as do MOVW/MOVT and immediate hints.
        if word >> 28 == 15
            || word & 0x0c00_0000 != 0
            || (!instruction.immediate() && word & 0x90 == 0x90)
            || (instruction.comparison() && !instruction.set_flags())
        {
            return None;
        }
        Some(instruction)
    }

    pub(super) fn invalid_operand(self) -> Option<&'static str> {
        if self.comparison() && self.rd() != 0 {
            return Some("A32 test and compare require a zero destination field");
        }
        if self.unary() && self.rn() != 0 {
            return Some("A32 move and bitwise NOT require a zero first-operand field");
        }
        if self.register_shift()
            && (self.0 & 15 == 15 || (self.0 >> 8) & 15 == 15 || self.rn() == 15 || self.rd() == 15)
        {
            return Some("PC is invalid in register-shifted A32 data processing");
        }
        None
    }

    pub(super) fn pc_write(
        self,
        source: VirtualAddress,
        revision: Option<ArmRevision>,
    ) -> Option<Result<BranchTarget, &'static str>> {
        if self.comparison() || self.rd() != 15 {
            return None;
        }
        Some(self.pc_target(source, revision))
    }

    fn pc_target(
        self,
        source: VirtualAddress,
        revision: Option<ArmRevision>,
    ) -> Result<BranchTarget, &'static str> {
        if self.set_flags() {
            return Err(
                "A32 exception return requires runtime register state, including saved status",
            );
        }
        if self.register_shift()
            || matches!(self.opcode(), 5..=7)
            || (!self.unary() && self.rn() != 15)
        {
            return Err("A32 ALU branch requires runtime register state or the carry flag");
        }
        let source = u32::try_from(source.get())
            .ok()
            .filter(|address| address.is_multiple_of(4))
            .ok_or("A32 ALU branch requires an aligned 32-bit instruction address")?;
        let pc = source.wrapping_add(8);
        let rhs = self.static_operand(pc)?;
        let result = match self.opcode() {
            0 => pc & rhs,
            1 => pc ^ rhs,
            2 => pc.wrapping_sub(rhs),
            3 => rhs.wrapping_sub(pc),
            4 => pc.wrapping_add(rhs),
            12 => pc | rhs,
            13 => rhs,
            14 => pc & !rhs,
            15 => !rhs,
            _ => return Err("A32 ALU branch requires runtime register state or the carry flag"),
        };

        // Before Armv7, ALUWritePC in A32 preserves ARM state and aligns down.
        // Armv7 and later use BXWritePC. The unrestricted profile does not
        // establish which rule to apply when the result's low bits are set.
        let interworking = revision.is_some() && !ArmRevision::lacks(revision, ArmRevision::V7);
        let (address, mode) = match result & 3 {
            0 => (result, DecodeMode::Arm),
            _ if revision.is_none() => {
                return Err("A32 ALU branch alignment or mode depends on the processor revision");
            }
            2 if interworking => return Err("A32 ALU branch to a misaligned ARM address"),
            _ if interworking => (result & !1, DecodeMode::Thumb),
            _ => (result & !3, DecodeMode::Arm),
        };
        Ok(BranchTarget {
            address: VirtualAddress::new(u64::from(address)),
            mode,
        })
    }

    fn static_operand(self, pc: u32) -> Result<u32, &'static str> {
        if self.immediate() {
            return Ok(self.expanded_immediate());
        }
        if self.0 & 15 != 15 {
            return Err("A32 ALU branch requires runtime register state");
        }
        let amount = (self.0 >> 7) & 31;
        Ok(match (self.0 >> 5) & 3 {
            0 => pc << amount,
            1 => pc
                .checked_shr(if amount == 0 { 32 } else { amount })
                .unwrap_or(0),
            2 => ((pc as i32) >> if amount == 0 { 31 } else { amount }) as u32,
            _ if amount == 0 => {
                return Err(
                    "A32 rotate with extend requires runtime register state for the carry flag",
                );
            }
            _ => pc.rotate_right(amount),
        })
    }

    pub(super) fn pc_relative_text(self, operand: Option<AddressOperand>) -> Option<String> {
        // The backend uses ADR for both signs, includes a spurious PC operand
        // in that spelling, and also aliases flag-setting ADD/SUB to ADR.
        if !self.immediate() || self.rn() != 15 || !matches!(self.opcode(), 2 | 4) {
            return None;
        }
        let condition = condition_from_bits((self.0 >> 28) as u8);
        let destination = REGISTERS.get(self.rd() as usize).copied().unwrap_or("pc");
        let immediate = self.expanded_immediate();
        let subtract = self.opcode() == 2;
        if !(subtract && immediate == 0)
            && let Some(AddressOperand::Literal(target)) = operand
        {
            return Some(format!(
                "adr{condition} {destination}, 0x{:x}",
                target.get()
            ));
        }
        let mnemonic = if subtract { "sub" } else { "add" };
        let flags = if self.set_flags() { "s" } else { "" };
        Some(format!(
            "{mnemonic}{flags}{condition} {destination}, pc, 0x{immediate:x}"
        ))
    }

    /// The backend shows the unused first operand of MVN with a constant.
    pub(super) fn correct_text(self, text: &mut String) {
        if self.immediate() && self.opcode() == 15 {
            *text = text.replacen(", r0,", ",", 1);
        }
    }

    fn opcode(self) -> u32 {
        (self.0 >> 21) & 15
    }

    fn rd(self) -> u32 {
        (self.0 >> 12) & 15
    }

    fn rn(self) -> u32 {
        (self.0 >> 16) & 15
    }

    fn immediate(self) -> bool {
        self.0 & (1 << 25) != 0
    }

    fn register_shift(self) -> bool {
        !self.immediate() && self.0 & (1 << 4) != 0
    }

    fn set_flags(self) -> bool {
        self.0 & (1 << 20) != 0
    }

    fn comparison(self) -> bool {
        matches!(self.opcode(), 8..=11)
    }

    fn unary(self) -> bool {
        matches!(self.opcode(), 13 | 15)
    }

    fn expanded_immediate(self) -> u32 {
        (self.0 & 0xff).rotate_right(((self.0 >> 8) & 15) * 2)
    }
}
