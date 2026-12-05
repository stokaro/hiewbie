//! System and preload forms with explicit ARM revision boundaries.

use std::fmt::Write;

use yaxpeax_arm::armv7::{Instruction, Opcode, Operand, Reg};

use super::{AddressOperand, ArmRevision, DecodeStatus, VirtualAddress, armv6_media::REGISTERS};

pub(super) const A32_CLREX: u32 = 0xf57f_f01f;

// DDI 0406C.d, tables A5-23 and A6-16, and B9.3.15–16.
pub(super) fn srs_problem(
    bytes: &[u8],
    thumb: bool,
    revision: Option<ArmRevision>,
) -> Option<(DecodeStatus, &'static str)> {
    let &[a, b, c, d] = bytes else { return None };
    let mode = if thumb {
        let first = u16::from_le_bytes([a, b]);
        let second = u16::from_le_bytes([c, d]);
        if !matches!(first & 0xffd0, 0xe800 | 0xe980) {
            return None;
        }
        if first & 15 != 13 || second & 0xffe0 != 0xc000 {
            return Some((
                DecodeStatus::InvalidEncoding,
                "invalid Thumb SRS fixed bits",
            ));
        }
        (second & 31) as u8
    } else {
        let word = u32::from_le_bytes([a, b, c, d]);
        if word & 0xfe50_0000 != 0xf840_0000 {
            return None;
        }
        if word & 0x000f_ffe0 != 0x000d_0500 {
            return Some((DecodeStatus::InvalidEncoding, "invalid A32 SRS fixed bits"));
        }
        (word & 31) as u8
    };
    // The destination is encoded. The current mode and security state are runtime values.
    match mode {
        0x10..=0x13 | 0x17 | 0x1b | 0x1f => None,
        0x16 if revision.is_none() => None,
        0x16 => Some((
            DecodeStatus::Unsupported,
            "SRS Monitor destination requires the Security Extensions",
        )),
        0x1a => Some((
            DecodeStatus::InvalidEncoding,
            "SRS cannot use the Hyp stack",
        )),
        _ => Some((
            DecodeStatus::InvalidEncoding,
            "invalid SRS destination mode",
        )),
    }
}

// DDI 0100I A4.1.38–39 and DDI 0406C.d B9.3.8, B9.3.11–12.
pub(super) fn a32_status_register_problem(word: u32) -> Option<&'static str> {
    let fields = (word >> 16) & 15;
    match word & 0x0fb0_02f0 {
        0x0100_0000 => {
            return (word & 0x000f_0fff != 0x000f_0000 || (word >> 12) & 15 == 15)
                .then_some("invalid A32 MRS destination or fixed bits");
        }
        0x0120_0000 => {
            return (fields == 0 || word & 0x0000_fff0 != 0xf000 || word & 15 == 15)
                .then_some("invalid A32 MSR source, field mask, or fixed bits");
        }
        _ => {}
    }

    // The CPSR immediate selector with a zero mask belongs to the hint space.
    let saved_status = word & 0x0040_0000 != 0;
    (word & 0x0fb0_0000 == 0x0320_0000
        && (saved_status || fields != 0)
        && (fields == 0 || word & 0xf000 != 0xf000))
        .then_some("invalid A32 immediate MSR field mask or fixed bits")
}

pub(super) fn thumb_status_register_problem(
    first: u16,
    second: u16,
    revision: Option<ArmRevision>,
) -> Option<&'static str> {
    // A branch and a banked-register transfer each have their own selector.
    if second & 0xd020 != 0x8000 {
        return None;
    }
    let invalid_register = |register| register == 15 || (register == 13 && revision.is_some());
    match first & 0xffe0 {
        0xf3e0 => {
            (first & 15 != 15 || second & 0xf0ff != 0x8000 || invalid_register((second >> 8) & 15))
                .then_some("invalid Thumb MRS destination or fixed bits")
        }
        0xf380 => {
            (second & 0xf0ff != 0x8000 || second & 0x0f00 == 0 || invalid_register(first & 15))
                .then_some("invalid Thumb MSR source, field mask, or fixed bits")
        }
        _ => None,
    }
}

pub(super) fn normalize_a32(decoded: &mut Instruction, word: u32) {
    if decoded.opcode == Opcode::MSR && word & 0x0200_0000 != 0 {
        // The backend exposes the packed immediate instead of its value.
        decoded.operands[1] = Operand::Imm32((word & 0xff).rotate_right(((word >> 8) & 15) * 2));
    }
    if matches!(decoded.opcode, Opcode::SRS(..)) {
        // yaxpeax 0.5.0 drops bit 4 of the A32 mode field.
        decoded.operands[1] = Operand::Imm32(word & 0x1f);
    }
}

// Arm DDI 0406C.d, A8.8.248. The backend already handles narrow Thumb UDF.
pub(super) fn udf(bytes: &[u8], thumb: bool) -> Option<Instruction> {
    let word = u32::from_le_bytes(bytes.try_into().ok()?);
    let immediate = if thumb {
        let word = word.rotate_left(16);
        if word & 0xfff0_f000 != 0xf7f0_a000 {
            return None;
        }
        ((word >> 4) & 0xf000) | (word & 0x0fff)
    } else {
        if word & 0xfff0_00f0 != 0xe7f0_00f0 {
            return None;
        }
        ((word >> 4) & 0xfff0) | (word & 0x000f)
    };
    Some(Instruction {
        opcode: Opcode::UDF,
        operands: [
            Operand::Imm32(immediate),
            Operand::Nothing,
            Operand::Nothing,
            Operand::Nothing,
        ],
        wide: thumb,
        thumb_w: thumb,
        thumb,
        ..Instruction::default()
    })
}

pub(super) fn a32_bxj(bytes: &[u8]) -> Option<Result<Instruction, &'static str>> {
    let word = u32::from_le_bytes(bytes.try_into().ok()?);
    let condition = (word >> 28) as u8;
    if condition == 15 || word & 0x0fff_fff0 != 0x012f_ff20 {
        return None;
    }
    let register = (word & 15) as u8;
    if register == 15 {
        return Some(Err("invalid ARM BXJ register"));
    }
    Some(Ok(Instruction {
        condition: super::condition_from_bits(condition),
        opcode: Opcode::BXJ,
        operands: [
            Operand::Reg(Reg::from_u8(register)),
            Operand::Nothing,
            Operand::Nothing,
            Operand::Nothing,
        ],
        ..Instruction::default()
    }))
}

pub(super) fn thumb_v6t2_reserved_hint(
    bytes: &[u8],
    revision: Option<ArmRevision>,
) -> Option<Instruction> {
    let [hint, 0xbf, ..] = bytes else { return None };
    // Arm DDI 0406C.d, table A6-7. Reserved narrow hints have NOP behavior.
    if revision != Some(ArmRevision::V6T2) || hint & 15 != 0 || *hint < 0x50 {
        return None;
    }
    Some(Instruction {
        opcode: Opcode::NOP,
        thumb: true,
        ..Instruction::default()
    })
}

pub(super) fn thumb_v6t2_exception_return(
    bytes: &[u8],
    revision: Option<ArmRevision>,
) -> Option<Instruction> {
    // This zero-immediate SUBS encoding gained the ERET spelling with the
    // ARMv7 Virtualization Extensions. ARMv6T2 already implements the SUBS.
    if revision != Some(ArmRevision::V6T2) || bytes != [0xde, 0xf3, 0, 0x8f] {
        return None;
    }
    Some(Instruction {
        opcode: Opcode::SUB,
        operands: [
            Operand::Reg(Reg::from_u8(15)),
            Operand::Reg(Reg::from_u8(14)),
            Operand::Imm12(0),
            Operand::Nothing,
        ],
        s: true,
        wide: true,
        thumb: true,
        thumb_w: true,
        ..Instruction::default()
    })
}

pub(super) fn decode(word: u32) -> Option<Result<String, &'static str>> {
    if word == A32_CLREX {
        return Some(Ok("clrex".to_owned()));
    }
    if word & !0x200 == 0xf101_0000 {
        return Some(Ok(if word & 0x200 == 0 {
            "setend le".to_owned()
        } else {
            "setend be".to_owned()
        }));
    }
    if is_cps(word) {
        return Some(decode_cps(word));
    }
    let negative = word & 0x0080_0000 == 0;
    let sign = if negative { "-" } else { "" };
    let base = REGISTERS
        .get(((word >> 16) & 0xf) as usize)
        .copied()
        .unwrap_or("pc");
    if is_a32_pld_immediate(word) {
        let displacement = word & 0xfff;
        return Some(Ok(if displacement != 0 || negative {
            format!("pld [{base}, {sign}0x{displacement:x}]")
        } else {
            format!("pld [{base}]")
        }));
    }
    if word & 0xff70_f010 != 0xf750_f000 {
        return None;
    }
    let Some(index) = REGISTERS.get((word & 0xf) as usize) else {
        return Some(Err("invalid ARM preload index register"));
    };
    let amount = (word >> 7) & 0x1f;
    let mut text = format!("pld [{base}, {sign}{index}");
    let _ = match ((word >> 5) & 3, amount) {
        (0, 0) => Ok(()),
        (0, amount) => write!(text, ", lsl 0x{amount:x}"),
        (1, 0) => write!(text, ", lsr 0x20"),
        (1, amount) => write!(text, ", lsr 0x{amount:x}"),
        (2, 0) => write!(text, ", asr 0x20"),
        (2, amount) => write!(text, ", asr 0x{amount:x}"),
        (_, 0) => write!(text, ", rrx"),
        (_, amount) => write!(text, ", ror 0x{amount:x}"),
    };
    text.push(']');
    Some(Ok(text))
}

fn is_a32_pld_immediate(word: u32) -> bool {
    word & 0xff70_f000 == 0xf550_f000
}

pub(super) fn a32_preload_operand(word: u32, address: VirtualAddress) -> Option<AddressOperand> {
    let ip = u32::try_from(address.get()).ok()?;
    if !ip.is_multiple_of(4) || !is_a32_pld_immediate(word) || (word >> 16) & 15 != 15 {
        return None;
    }
    // DDI 0406C.d, A8.8.128. The instruction PC is eight bytes ahead.
    let pc = ip.wrapping_add(8);
    let offset = word & 0xfff;
    let target = if word & 0x0080_0000 == 0 {
        pc.wrapping_sub(offset)
    } else {
        pc.wrapping_add(offset)
    };
    Some(AddressOperand::Memory(VirtualAddress::new(u64::from(
        target,
    ))))
}

fn is_cps(word: u32) -> bool {
    word & 0xfff1_fe20 == 0xf100_0000
}

// Monitor and Hyp require optional extensions outside the integer profiles.
pub(super) fn cps_optional_mode(word: u32) -> bool {
    is_cps(word) && word & 0x0002_0000 != 0 && matches!(word & 0x1f, 0x16 | 0x1a)
}

fn decode_cps(word: u32) -> Result<String, &'static str> {
    let change_mode = word & 0x0002_0000 != 0;
    let mode = word & 0x1f;
    let flags = (word >> 6) & 7;
    let effect = (word >> 18) & 3;
    if !change_mode && mode != 0 {
        return Err("invalid ARM CPS mode field");
    }
    let mut text = match (effect, flags) {
        (0, 0) if change_mode => return Ok(format!("cps 0x{mode:x}")),
        (2, 1..=7) => String::from("cpsie "),
        (3, 1..=7) => String::from("cpsid "),
        _ => return Err("invalid ARM CPS interrupt mask"),
    };
    for (bit, flag) in [(4, 'a'), (2, 'i'), (1, 'f')] {
        if flags & bit != 0 {
            text.push(flag);
        }
    }
    if change_mode {
        let _ = write!(text, ", 0x{mode:x}");
    }
    Ok(text)
}
