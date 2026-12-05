//! Thumb-2 integer encodings and operand corrections for yaxpeax-arm 0.5.0.

use yaxpeax_arm::armv7::{Instruction, Opcode, Operand, Reg};

use super::{ArmRevision, DecodeStatus, VirtualAddress};

pub(super) fn special_data_problem(
    bytes: &[u8],
    address: VirtualAddress,
    revision: Option<ArmRevision>,
) -> Option<(DecodeStatus, &'static str)> {
    let &[low, opcode @ 0x44..=0x47, ..] = bytes else {
        return None;
    };
    let rm = (low >> 3) & 15;
    let rdn = ((low >> 4) & 8) | (low & 7);
    let status = DecodeStatus::InvalidEncoding;
    let classic = revision == Some(ArmRevision::V6);
    // DDI 0100I A7.1.6 and A7.1.23 define the classic PC operands.
    // Use DDI 0406C.d A6-224/308/348/351/370 for the later profiles.
    match opcode {
        0x44 if rdn < 8 && rm < 8 && classic => Some((
            DecodeStatus::Unsupported,
            "this Thumb ADD encoding requires ARMv6T2",
        )),
        0x44 if rdn == 15 && rm == 15 && !classic => Some((status, "invalid Thumb ADD operands")),
        0x45 if rdn == 15 || (rm == 15 && !classic) || (rdn < 8 && rm < 8) => {
            Some((status, "invalid Thumb CMP operands"))
        }
        0x47 if low & 7 == 4 && !matches!(rm, 13 | 15) => Some((
            DecodeStatus::Unsupported,
            "BXNS and BLXNS require the Armv8-M Security Extension",
        )),
        0x47 if low & 7 != 0 => Some((status, "invalid Thumb BX or BLX fixed bits")),
        0x47 if low == 0xf8 => Some((status, "invalid Thumb BLX PC operand")),
        0x47 if low == 0x78 && !address.get().is_multiple_of(4) => Some((
            status,
            "Thumb BX PC requires a word-aligned instruction address",
        )),
        _ => None,
    }
}

pub(super) fn modified_immediate_problem(
    bytes: &[u8],
    revision: Option<ArmRevision>,
) -> Option<(DecodeStatus, &'static str)> {
    let (first, second) = halfwords(bytes)?;
    if first & 0xfa00 != 0xf000 || second & 0x8000 != 0 {
        return None;
    }

    // Arm DDI 0406C.d, A6.3.1 and A6.3.2. The second halfword's high bit
    // separates this class from branches and miscellaneous control.
    let opcode = (first >> 5) & 15;
    let invalid = DecodeStatus::InvalidEncoding;
    if !matches!(opcode, 0..=4 | 8 | 10 | 11 | 13 | 14) {
        return Some((invalid, "unallocated Thumb modified immediate opcode"));
    }
    if first & 0x0400 == 0 && matches!(second >> 12, 1..=3) && second & 0xff == 0 {
        return Some((invalid, "invalid zero byte in a Thumb replicated immediate"));
    }

    let rn = first & 15;
    let rd = (second >> 8) & 15;
    let sets_flags = first & 16 != 0;
    let test_alias = sets_flags && matches!(opcode, 0 | 4 | 8 | 13);
    let move_alias = matches!(opcode, 2 | 3);
    if (rd == 15 && !test_alias) || (rn == 15 && !move_alias) {
        return Some((invalid, "invalid PC operand in a Thumb modified immediate"));
    }

    // ADD/SUB with Rn = SP, including CMN/CMP, already allow SP in
    // ARMv6T2. Other SP operands in this class require Armv8-A.
    let later_sp = if matches!(opcode, 8 | 13) {
        rd == 13 && rn != 13
    } else {
        rd == 13 || rn == 13
    };
    if later_sp && revision.is_some() {
        return Some((
            DecodeStatus::Unsupported,
            "this Thumb modified immediate SP operand requires Armv8-A",
        ));
    }
    None
}

pub(super) fn plain_immediate_problem(
    bytes: &[u8],
    revision: Option<ArmRevision>,
) -> Option<(DecodeStatus, &'static str)> {
    let (first, second) = halfwords(bytes)?;
    if first & 0xfa00 != 0xf200 || second & 0x8000 != 0 {
        return None;
    }

    // Arm DDI 0406C.c, A6.3.3. Bit 15 of the second halfword separates
    // this space from branch and miscellaneous-control instructions.
    let rn = first & 15;
    let rd = (second >> 8) & 15;
    let opcode = first & 0x01f0;
    let (invalid, later_sp) = match opcode {
        // Rn = PC selects ADR. SP as both input and output is available
        // in ARMv6T2 through the ADD/SUB (SP plus/minus immediate) forms.
        0x0000 | 0x00a0 => (false, rd == 13 && rn != 13),
        // MOVW/MOVT encode part of the immediate in the Rn field.
        0x0040 | 0x00c0 => (false, rd == 13),
        0x0100 | 0x0120 | 0x0180 | 0x01a0 => {
            let halfwords = first & 0x0020 != 0 && second & 0x70c0 == 0;
            let reserved = first & 0x0400 != 0 || second & 0x0020 != 0;
            (
                reserved || rn == 15 || (halfwords && second & 0x0010 != 0),
                rd == 13 || rn == 13,
            )
        }
        // Rn = PC selects BFC for the insert opcode.
        0x0140 | 0x0160 | 0x01c0 => (
            first & 0x0400 != 0 || second & 0x0020 != 0 || (rn == 15 && opcode != 0x0160),
            rd == 13 || rn == 13,
        ),
        _ => {
            return Some((
                DecodeStatus::InvalidEncoding,
                "unallocated Thumb plain immediate opcode",
            ));
        }
    };
    if invalid || rd == 15 {
        Some((
            DecodeStatus::InvalidEncoding,
            "invalid Thumb plain immediate encoding or registers",
        ))
    } else if later_sp && revision.is_some() {
        Some((
            DecodeStatus::Unsupported,
            "this Thumb plain immediate SP operand requires Armv8-A",
        ))
    } else {
        None
    }
}

pub(super) fn shifted_register_problem(
    bytes: &[u8],
    revision: Option<ArmRevision>,
) -> Option<(DecodeStatus, &'static str)> {
    let (first, second) = halfwords(bytes)?;
    if first & 0xfe00 != 0xea00 {
        return None;
    }

    // Arm DDI 0406C.d, A6.3.11. PKH reserves both S and the low shift bit.
    let opcode = (first >> 5) & 15;
    let sets_flags = first & 16 != 0;
    let invalid = DecodeStatus::InvalidEncoding;
    if second & 0x8000 != 0
        || !matches!(opcode, 0..=4 | 6 | 8 | 10 | 11 | 13 | 14)
        || (opcode == 6 && (sets_flags || second & 16 != 0))
    {
        return Some((invalid, "unallocated Thumb shifted register encoding"));
    }

    let rn = first & 15;
    let rd = (second >> 8) & 15;
    let rm = second & 15;
    let test_alias = sets_flags && matches!(opcode, 0 | 4 | 8 | 13);
    let move_alias = matches!(opcode, 2 | 3);
    if rm == 15 || (rd == 15 && !test_alias) || (rn == 15 && !move_alias) {
        return Some((
            invalid,
            "invalid PC operand in a Thumb shifted register instruction",
        ));
    }

    // ARMv6T2 permits SP-based ADD/SUB and CMN/CMP, with at most LSL #3
    // when ADD/SUB also writes SP. Unshifted MOV without flags can use a
    // single SP operand. Armv8-A lifted the other R13 restrictions here.
    let later_sp = match opcode {
        8 | 13 if rn == 13 => rm == 13 || (rd == 13 && second & 0x7030 != 0),
        2 if rn == 15 && !sets_flags && second & 0x70f0 == 0 => rd == 13 && rm == 13,
        _ => [rd, rn, rm].contains(&13),
    };
    if later_sp && revision.is_some() {
        return Some((
            DecodeStatus::Unsupported,
            "this Thumb shifted register SP operand requires Armv8-A",
        ));
    }
    None
}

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

pub(super) fn armv8m_pacbti(bytes: &[u8]) -> bool {
    let Some((first, second)) = multiply_halfwords(bytes) else {
        return false;
    };
    // These Armv8.1-M encodings overlap otherwise invalid A-profile
    // multiply operand fields. The selected decoder does not cover PACBTI.
    match (first >> 4) & 15 {
        5 => matches!(second & 0x0ff0, 0x0f00 | 0x0f10), // AUTG, BXAUT
        6 => second & 0xf0f0 == 0xf000,                  // PACG
        _ => false,
    }
}

pub(super) fn register_encoding_problem(bytes: &[u8]) -> Option<&'static str> {
    let (first, second) = halfwords(bytes)?;
    if first >> 8 != 0xfa {
        return None;
    }
    let opcode = (first >> 4) & 15;
    let selector = (second >> 4) & 15;
    let rn = first & 15;
    let rd = (second >> 8) & 15;
    let rm = second & 15;

    // Arm DDI 0406C.d, A6-243 through A6-246. The extend group has
    // a should-be-zero bit next to its rotate field.
    let extend = matches!((opcode, selector), (0..=5, 8..=11));
    let allocated = extend
        || matches!(
            (opcode, selector),
            (0..=7, 0)
                | (8..=10 | 12..=14, 0..=2 | 4..=6)
                | (8 | 9, 8..=11)
                | (10 | 11, 8)
        );
    if second >> 12 != 15 || !allocated {
        return Some("invalid Thumb register data-processing encoding");
    }

    // R15 selects extend-only forms. The reverse, RBIT and CLZ encodings
    // repeat the source register in both fields.
    let repeated_source = matches!((opcode, selector), (9, 8..=11) | (11, 8));
    if rd == 15 || rm == 15 || rn == 15 && !extend || repeated_source && rn != rm {
        return Some("invalid Thumb data-processing register operands");
    }
    None
}

pub(super) fn uses_later_sp_operand(bytes: &[u8]) -> bool {
    let Some((first, second)) = halfwords(bytes) else {
        return false;
    };
    let sp_auxiliary = first >> 8 == 0xfb && second >> 12 == 13;
    matches!(first >> 8, 0xfa | 0xfb)
        && (sp_auxiliary || [first & 15, second & 15, (second >> 8) & 15].contains(&13))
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
        Opcode::BXJ if first & 0xfff0 != 0xf3c0 || second != 0x8f00 || !ordinary(first & 15) => {
            return Err("invalid Thumb BXJ encoding or register");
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
