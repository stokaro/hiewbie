//! Operand checks and halfword selection for A32 integer multiply.

use yaxpeax_arm::armv7::{Instruction, Opcode, Operand, Reg};

use super::condition_from_bits;

const INVALID_PC: &str = "PC is invalid in an A32 multiply";
const EQUAL_RESULTS: &str = "A32 long multiply requires distinct destination registers";

// DDI 0406C.d, table A5-7. The caller has already selected conditional A32.
pub(super) fn scalar_problem(word: u32) -> Option<&'static str> {
    if word & 0x0f00_00f0 != 0x0000_0090 {
        return None;
    }
    let opcode = (word >> 20) & 15;
    let second = (word >> 12) & 15;
    let destination = (word >> 16) & 15;
    if matches!(opcode, 5 | 7) {
        return Some("unallocated A32 multiply selector");
    }
    if opcode <= 1 && second != 0 {
        return Some("A32 MUL requires a zero fixed register field");
    }
    if [destination, second, (word >> 8) & 15, word & 15].contains(&15) {
        return Some(INVALID_PC);
    }
    if (opcode == 4 || opcode >= 8) && destination == second {
        return Some(EQUAL_RESULTS);
    }
    None
}

// DDI 0406C.d, table A5-9 and the A1 encodings for SMLA, SMLAL, SMLAW, SMUL, SMULW.
pub(super) fn halfword(bytes: &[u8]) -> Option<Result<Instruction, &'static str>> {
    let word = u32::from_le_bytes(*bytes.first_chunk()?);
    let condition = (word >> 28) as u8;
    if condition == 15 || word & 0x0f90_0090 != 0x0100_0080 {
        return None;
    }
    let first_top = word & 0x20 != 0;
    let second_top = word & 0x40 != 0;
    let opcode = match (word >> 21) & 3 {
        0 => Opcode::SMLA(first_top, second_top),
        1 if first_top => Opcode::SMULW(second_top),
        1 => Opcode::SMLAW(second_top),
        2 => Opcode::SMLAL_halfword(first_top, second_top),
        _ => Opcode::SMUL(first_top, second_top),
    };
    let destination = ((word >> 16) & 15) as u8;
    let extra = ((word >> 12) & 15) as u8;
    let first = (word & 15) as u8;
    let second = ((word >> 8) & 15) as u8;
    let long = matches!(opcode, Opcode::SMLAL_halfword(..));
    let standalone = matches!(opcode, Opcode::SMUL(..) | Opcode::SMULW(..));
    if standalone && extra != 0 {
        return Some(Err("A32 SMUL requires a zero fixed register field"));
    }
    if [destination, extra, first, second].contains(&15) {
        return Some(Err(INVALID_PC));
    }
    if long && destination == extra {
        return Some(Err(EQUAL_RESULTS));
    }
    let reg = |number| Operand::Reg(Reg::from_u8(number));
    let operands = if long {
        [reg(extra), reg(destination), reg(first), reg(second)]
    } else {
        let accumulator = if standalone {
            Operand::Nothing
        } else {
            reg(extra)
        };
        [reg(destination), reg(first), reg(second), accumulator]
    };
    Some(Ok(Instruction {
        condition: condition_from_bits(condition),
        opcode,
        operands,
        ..Instruction::default()
    }))
}
