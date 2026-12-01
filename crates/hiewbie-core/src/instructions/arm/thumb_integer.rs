//! Thumb-2 integer encodings and operand corrections for yaxpeax-arm 0.5.0.

use yaxpeax_arm::armv7::{Instruction, Opcode, Operand, Reg};

pub(super) fn decode(bytes: &[u8]) -> Option<Result<Instruction, &'static str>> {
    let (first, second) = multiply_halfwords(bytes)?;
    let opcode = (first >> 4) & 15;
    let selector = (second >> 4) & 15;
    let rn = first & 15;
    let rm = second & 15;
    let rd = (second >> 8) & 15;
    let ra = second >> 12;

    // Arm DDI 0406C.d, A6-247 and A6-248. The decoder accepts reserved
    // selectors for several multiply forms and ignores the divide fixed field.
    let allocated = match (opcode, selector) {
        (0, 0 | 1) | (1, 0..=3) | (2..=6, 0 | 1) | (7, 0) => true,
        (8 | 10 | 12 | 14, 0) | (12, 8..=13) | (13, 12 | 13) | (14, 6) => true,
        (9 | 11, 15) => ra == 15,
        _ => false,
    };
    if !allocated {
        return Some(Err("unallocated Thumb multiply or divide encoding"));
    }

    // In the short forms R15 selects a no-accumulate variant where allocated.
    // In the long forms this field holds RdLo, except for divide's fixed bits.
    let valid_auxiliary = match opcode {
        0 if selector == 1 => ra != 15,
        6 => ra != 15,
        0..=7 | 9 | 11 => true,
        _ => ra != 15 && ra != rd,
    };
    if [rn, rm, rd].contains(&15) || !valid_auxiliary {
        return Some(Err("invalid Thumb multiply or divide register operands"));
    }

    // USAD8 and USADA8 use a zero operation field. The pinned backend
    // rejects that field and accepts a reserved neighboring value.
    if opcode != 7 {
        return None;
    }
    Some(Ok(Instruction {
        opcode: if ra == 15 {
            Opcode::USAD8
        } else {
            Opcode::USADA8
        },
        operands: [
            register(rd),
            register(rn),
            register(rm),
            if ra == 15 {
                Operand::Nothing
            } else {
                register(ra)
            },
        ],
        wide: true,
        thumb: true,
        ..Instruction::default()
    }))
}

pub(super) fn multiply_uses_sp(bytes: &[u8]) -> bool {
    multiply_halfwords(bytes).is_some_and(|(first, second)| {
        [first & 15, second & 15, (second >> 8) & 15, second >> 12].contains(&13)
    })
}

pub(super) fn correct_multiply_text(decoded: &Instruction, bytes: &[u8], text: &mut String) {
    let Some((_, second)) = multiply_halfwords(bytes) else {
        return;
    };
    let (from, to) = match (decoded.opcode, second & 16 != 0) {
        (Opcode::SMLAD, true) => ("smlad", "smladx"),
        (Opcode::SMUAD, true) => ("smuad", "smuadx"),
        (Opcode::SMLSD, true) => ("smlsd", "smlsdx"),
        (Opcode::SMUSD, true) => ("smusd", "smusdx"),
        (Opcode::SMMUL, true) => ("smmul", "smmulr"),
        (Opcode::SMLALD(false), _) => ("smlaldb", "smlald"),
        (Opcode::SMLALD(true), _) => ("smlaldt", "smlaldx"),
        (Opcode::SMLSLD(false), _) => ("smlsldb", "smlsld"),
        (Opcode::SMLSLD(true), _) => ("smlsldt", "smlsldx"),
        _ => return,
    };
    // Preserve the formatter's condition, width, and operands.
    if text.starts_with(from)
        && text.len() - from.len() + to.len() <= super::super::MAX_INSTRUCTION_TEXT_BYTES
    {
        text.replace_range(..from.len(), to);
    }
}

fn multiply_halfwords(bytes: &[u8]) -> Option<(u16, u16)> {
    let (first, second) = halfwords(bytes)?;
    (first & 0xff00 == 0xfb00).then_some((first, second))
}

pub(super) fn normalize(decoded: &mut Instruction, bytes: &[u8]) -> Result<(), &'static str> {
    let Some((first, second)) = halfwords(bytes) else {
        return Ok(());
    };
    match decoded.opcode {
        Opcode::BFI | Opcode::BFC | Opcode::SBFX | Opcode::UBFX => {
            let (rn, rd) = (first & 15, (second >> 8) & 15);
            let lsb = ((second >> 10) & 0x1c) | ((second >> 6) & 3);
            let last = second & 31;
            let clear = decoded.opcode == Opcode::BFC;
            if first & 0x0400 != 0 || second & 0x20 != 0 || !ordinary(rd) || !clear && !ordinary(rn)
            {
                return Err("invalid Thumb bit field encoding or registers");
            }
            // Insert/clear encode a final bit index. Extract encodes width minus one.
            let width = match decoded.opcode {
                Opcode::BFI | Opcode::BFC => last.checked_sub(lsb).map(|width| width + 1),
                _ => (lsb + last <= 31).then_some(last + 1),
            };
            let Some(width) = width else {
                return Err("invalid Thumb bit field range");
            };
            decoded.operands = if clear {
                [
                    register(rd),
                    Operand::Imm12(lsb),
                    Operand::Imm12(width),
                    Operand::Nothing,
                ]
            } else {
                [
                    register(rd),
                    register(rn),
                    Operand::Imm12(lsb),
                    Operand::Imm12(width),
                ]
            };
        }
        Opcode::LSR | Opcode::ASR
            if matches!(decoded.operands[2], Operand::Imm12(0) | Operand::Imm32(0)) =>
        {
            decoded.operands[2] = Operand::Imm12(32);
        }
        Opcode::SRS(..) => {
            if !matches!(first & !0x20, 0xe80d | 0xe98d) || second & 0xffe0 != 0xc000 {
                return Err("invalid Thumb SRS encoding");
            }
            decoded.operands[1] = Operand::Imm12(second & 31);
        }
        _ => {}
    }
    Ok(())
}

fn halfwords(bytes: &[u8]) -> Option<(u16, u16)> {
    let &[a, b, c, d] = bytes else { return None };
    Some((u16::from_le_bytes([a, b]), u16::from_le_bytes([c, d])))
}

fn ordinary(register: u16) -> bool {
    !matches!(register, 13 | 15)
}

fn register(field: u16) -> Operand {
    Operand::Reg(Reg::from_u8(field as u8))
}
