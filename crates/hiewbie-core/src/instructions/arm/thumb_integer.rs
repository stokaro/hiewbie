//! Thumb-2 integer encodings and operand corrections for yaxpeax-arm 0.5.0.

use yaxpeax_arm::armv7::{Instruction, Opcode, Operand, Reg};

pub(super) fn decode(bytes: &[u8]) -> Option<Result<Instruction, &'static str>> {
    let (first, second) = halfwords(bytes)?;
    if first & 0xfff0 != 0xfb70 {
        return None;
    }
    // USAD8 and USADA8 use a zero operation field. The pinned backend
    // rejects that field and accepts a reserved neighboring value.
    let rn = first & 15;
    let rm = second & 15;
    let rd = (second >> 8) & 15;
    let ra = second >> 12;
    if second & 0xf0 != 0 || ![rn, rm, rd].into_iter().all(ordinary) || ra == 13 {
        return Some(Err("invalid Thumb USAD8 or USADA8 encoding or operands"));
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
