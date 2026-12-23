//! Generic ARMv6 A32 and ARMv6T2 coprocessor instruction encodings.

use yaxpeax_arm::armv7::{CReg, ConditionCode, Instruction, Opcode, Operand, Reg};

use super::{AddressOperand, ArmRevision, DecodeStatus, VirtualAddress, condition_from_bits};

// DDI 0100I A3.15 and A5.5, and DDI 0406C.d tables A5-22 to A5-24
// and A6-30. These encodings describe the interface to a coprocessor.
// Its registers, operations, and presence depend on the inspected CPU.
pub(super) fn decode(
    input: &[u8],
    thumb: bool,
    revision: Option<ArmRevision>,
) -> Option<Result<Instruction, (DecodeStatus, &'static str)>> {
    let word = u32::from_le_bytes(*input.first_chunk::<4>()?);
    let word = if thumb { word.rotate_left(16) } else { word };
    let cond = (word >> 28) as u8;
    if thumb && (!matches!(cond, 14 | 15) || ArmRevision::lacks(revision, ArmRevision::V6T2)) {
        return None;
    }
    let class = (word >> 24) & 15;
    if !matches!(class, 12..=14) {
        return None;
    }
    let second_space = cond == 15;
    let cp = (word >> 8) as u8 & 15;
    if class != 14 && word & 0x01e0_0000 == 0 {
        return Some(Err((
            DecodeStatus::InvalidEncoding,
            "reserved coprocessor transfer selector",
        )));
    }
    // The scalar floating-point decoder has already taken the allocated
    // encodings. ARMv4T and ARMv5T have no VFP, so the numbers stay generic.
    if matches!(cp, 10 | 11) && !ArmRevision::lacks(revision, ArmRevision::V5TE) {
        return Some(Err((
            DecodeStatus::InvalidEncoding,
            if second_space {
                "reserved coprocessor number in the second encoding space"
            } else {
                "unallocated floating-point encoding"
            },
        )));
    }
    let rt = (word >> 12) as u8 & 15;
    let rn = (word >> 16) as u8 & 15;
    let rm = word as u8 & 15;
    let read = word & 0x0010_0000 != 0;
    // Armv8-A permits SP in primary T32 CP14/CP15 register transfers.
    // Earlier Thumb encodings and legacy coprocessor spaces retain the restriction.
    let forbid_thumb_sp =
        thumb && (ArmRevision::lacks(revision, ArmRevision::V8) || second_space || cp < 14);
    let (opcode, operands) = if class == 14 {
        let opc2 = (word >> 5) as u8 & 7;
        if word & 0x10 == 0 {
            let opc1 = (word >> 20) as u8 & 15;
            (
                Opcode::CDP(cp, opc1, opc2, second_space),
                [creg(rt), creg(rn), creg(rm), Operand::Nothing],
            )
        } else {
            if (!read && rt == 15) || (forbid_thumb_sp && rt == 13) {
                return Some(Err((
                    DecodeStatus::InvalidEncoding,
                    "invalid coprocessor transfer register",
                )));
            }
            let opc1 = (word >> 21) as u8 & 7;
            let opcode = if read {
                Opcode::MRC(cp, opc1, opc2, second_space)
            } else {
                Opcode::MCR(cp, opc1, opc2, second_space)
            };
            (opcode, [reg(rt), creg(rn), creg(rm), Operand::Nothing])
        }
    } else if word & 0x01e0_0000 == 0x0040_0000 {
        // ARMv6 rejects identical input registers in MCRR. ARMv7 relaxes
        // this for MCRR only. MRRC still requires two distinct outputs.
        if rt == 15
            || rn == 15
            || (forbid_thumb_sp && (rt == 13 || rn == 13))
            || (rt == rn && (read || ArmRevision::lacks(revision, ArmRevision::V7)))
        {
            return Some(Err((
                DecodeStatus::InvalidEncoding,
                "invalid coprocessor transfer register pair",
            )));
        }
        let opc = (word >> 4) as u8 & 15;
        let opcode = if read {
            Opcode::MRRC(cp, opc, second_space)
        } else {
            Opcode::MCRR(cp, opc, second_space)
        };
        (opcode, [reg(rt), reg(rn), creg(rm), Operand::Nothing])
    } else {
        let indexed = word & 0x0100_0000 != 0;
        let add = word & 0x0080_0000 != 0;
        let long = word & 0x0040_0000 != 0;
        let writeback = word & 0x0020_0000 != 0;
        if rn == 15 && (writeback || (thumb && (!read || !indexed))) {
            return Some(Err((
                DecodeStatus::InvalidEncoding,
                "invalid PC base for coprocessor memory transfer",
            )));
        }
        let offset = u16::from(word as u8) * 4;
        let base = Reg::from_u8(rn);
        let (memory, option) = if indexed {
            (
                Operand::RegDerefPreindexOffset(base, offset, add, writeback),
                Operand::Nothing,
            )
        } else if writeback {
            (
                Operand::RegDerefPostindexOffset(base, offset, add, true),
                Operand::Nothing,
            )
        } else {
            (Operand::RegDeref(base), Operand::CoprocOption(word as u8))
        };
        let opcode = match (read, long) {
            (true, false) => Opcode::LDC(cp, second_space),
            (true, true) => Opcode::LDCL(cp, second_space),
            (false, false) => Opcode::STC(cp, second_space),
            (false, true) => Opcode::STCL(cp, second_space),
        };
        (opcode, [creg(rt), memory, option, Operand::Nothing])
    };
    // DDI 0100I B3.2.1 and DDI 0406C.d B3.15.2 restrict CP15 to the
    // primary register-transfer space. Individual registers and optional
    // range operations may have narrower CPU-specific availability.
    if cp == 15
        && !matches!(
            opcode,
            Opcode::MCR(_, _, _, false)
                | Opcode::MRC(_, _, _, false)
                | Opcode::MCRR(_, _, false)
                | Opcode::MRRC(_, _, false)
        )
    {
        return Some(Err((
            DecodeStatus::InvalidEncoding,
            "undefined CP15 operation",
        )));
    }
    // Armv8-A keeps CP14 and CP15 register transfers, and one CP14 debug
    // register for LDC and STC.
    if revision == Some(ArmRevision::V8) {
        let kept = match opcode {
            Opcode::LDC(14, false) | Opcode::STC(14, false) => rt == 5,
            Opcode::MCR(14 | 15, _, _, false)
            | Opcode::MRC(14 | 15, _, _, false)
            | Opcode::MCRR(14 | 15, _, false)
            | Opcode::MRRC(14 | 15, _, false) => true,
            _ => false,
        };
        if !kept {
            return Some(Err((DecodeStatus::Unsupported, "not in ARMv8")));
        }
    }
    Some(Ok(Instruction {
        opcode,
        operands,
        condition: if thumb {
            ConditionCode::AL
        } else {
            condition_from_bits(cond)
        },
        thumb,
        wide: thumb,
        ..Instruction::default()
    }))
}

pub(super) fn memory_operand(
    decoded: &Instruction,
    address: VirtualAddress,
) -> Option<AddressOperand> {
    if !matches!(
        decoded.opcode,
        Opcode::LDC(..) | Opcode::LDCL(..) | Opcode::STC(..) | Opcode::STCL(..)
    ) {
        return None;
    }
    let pc = Reg::from_u8(15);
    let displacement = match decoded.operands[1] {
        Operand::RegDerefPreindexOffset(base, offset, add, false) if base == pc => {
            if add {
                i32::from(offset)
            } else {
                -i32::from(offset)
            }
        }
        Operand::RegDeref(base) if base == pc => 0,
        _ => return None,
    };
    let address = u32::try_from(address.get()).ok()?;
    let bias = if decoded.thumb { 4 } else { 8 };
    let target = (address.wrapping_add(bias) & !3).wrapping_add_signed(displacement);
    Some(AddressOperand::Memory(VirtualAddress::new(u64::from(
        target,
    ))))
}

pub(super) fn names_flags_destination(decoded: &Instruction) -> bool {
    matches!(decoded.opcode, Opcode::MRC(..)) && decoded.operands[0] == reg(15)
}

fn reg(index: u8) -> Operand {
    Operand::Reg(Reg::from_u8(index))
}

fn creg(index: u8) -> Operand {
    Operand::CReg(CReg::from_u8(index))
}
