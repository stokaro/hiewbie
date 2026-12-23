//! System forms with explicit ARM revision boundaries.

use std::fmt::Write;

use yaxpeax_arm::armv7::{Instruction, Opcode, Operand, Reg};

use super::{ArmRevision, DecodeStatus, condition_from_bits};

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
        mode if baseline_mode(mode) => None,
        0x16 if !ArmRevision::lacks(revision, ArmRevision::V6K) => None,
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

fn baseline_mode(mode: u8) -> bool {
    matches!(mode, 0x10..=0x13 | 0x17 | 0x1b | 0x1f)
}

// DDI 0406C.d, table A5-24 and B9.3.2. The CPS allocation includes
// bits 15:9 that must be zero, and excludes the adjacent SETEND selector.
pub(super) fn a32_control_problem(
    word: u32,
    revision: Option<ArmRevision>,
) -> Option<(DecodeStatus, &'static str)> {
    if word >> 28 < 14 && word & 0x0ff0_00f0 == 0x0120_0070 {
        // A8.8.24 requires AL for BKPT. The all-ones condition is a separate space.
        return Some((
            DecodeStatus::InvalidEncoding,
            "A32 BKPT requires the AL condition",
        ));
    }
    if !is_a32_cps(word) {
        return None;
    }
    if word & 0xfe00 != 0 {
        return Some((DecodeStatus::InvalidEncoding, "invalid A32 CPS fixed bits"));
    }
    cps_problem(
        ((word >> 18) & 3) as u8,
        word & 0x0002_0000 != 0,
        ((word >> 6) & 7) as u8,
        (word & 31) as u8,
        revision,
    )
}

pub(super) fn thumb_cps_problem(
    bytes: &[u8],
    revision: Option<ArmRevision>,
) -> Option<(DecodeStatus, &'static str)> {
    let &[a, b, c, d] = bytes else { return None };
    let first = u16::from_le_bytes([a, b]);
    let second = u16::from_le_bytes([c, d]);
    if let Some(reason) = thumb_barrier_problem(first, second) {
        return Some((DecodeStatus::InvalidEncoding, reason));
    }
    // DDI 0406C.d, A6-233/234. Bits 14 and 12 distinguish branches,
    // while zero in bits 10:8 selects hints, with the same fixed bits.
    if first & 0xfff0 != 0xf3a0 || second & 0xd000 != 0x8000 {
        return None;
    }
    let hint = second & 0x0700 == 0;
    if first & 15 != 15 || second & 0x2800 != 0 {
        return Some((
            DecodeStatus::InvalidEncoding,
            if hint {
                "invalid Thumb hint fixed bits"
            } else {
                "invalid Thumb CPS fixed bits"
            },
        ));
    }
    if hint {
        return None;
    }
    cps_problem(
        ((second >> 9) & 3) as u8,
        second & 0x0100 != 0,
        ((second >> 5) & 7) as u8,
        (second & 31) as u8,
        revision,
    )
}

// DDI 0406C.d, table A6-14: CLREX, the barriers and the ThumbEE state changes.
fn thumb_barrier_problem(first: u16, second: u16) -> Option<&'static str> {
    if first & 0xfff0 != 0xf3b0 || second & 0xd000 != 0x8000 {
        return None;
    }
    let low = second & 0xff;
    let valid = first & 15 == 15
        && second & 0x2f00 == 0x0f00
        && matches!(low, 0x0f | 0x1f | 0x2f | 0x40..=0x6f | 0x70);
    (!valid).then_some("invalid Thumb barrier or CLREX fixed bits")
}

fn cps_problem(
    effect: u8,
    change_mode: bool,
    flags: u8,
    mode: u8,
    revision: Option<ArmRevision>,
) -> Option<(DecodeStatus, &'static str)> {
    if !matches!(
        (effect, change_mode, flags),
        (0, true, 0) | (2 | 3, _, 1..=7)
    ) {
        return Some((
            DecodeStatus::InvalidEncoding,
            "invalid CPS effect or interrupt mask",
        ));
    }
    if !change_mode {
        return (mode != 0).then_some((DecodeStatus::InvalidEncoding, "invalid CPS mode field"));
    }
    // Monitor mode belongs to the Security Extensions, Hyp to Virtualization.
    let since = match mode {
        0x16 => ArmRevision::V6K,
        0x1a => ArmRevision::V7,
        _ => {
            return (!baseline_mode(mode)).then_some((
                DecodeStatus::InvalidEncoding,
                "invalid CPS destination mode",
            ));
        }
    };
    ArmRevision::lacks(revision, since).then_some((
        DecodeStatus::Unsupported,
        "CPS destination requires a later processor extension",
    ))
}

// DDI 0100I A4.1.38–39 and DDI 0406C.d B9.3.8, B9.3.11–12.
pub(super) fn a32_status_register_problem(
    word: u32,
    revision: Option<ArmRevision>,
) -> Option<&'static str> {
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

    // The CPSR immediate selector with a zero mask belongs to the hint space
    // from ARMv6K and ARMv6T2. Before, it is an MSR that writes no field.
    if word & 0x0fb0_0000 != 0x0320_0000 {
        return None;
    }
    let saved_status = word & 0x0040_0000 != 0;
    let hints = !lacks_a32_hints(revision);
    let invalid = if fields != 0 {
        word & 0xf000 != 0xf000
    } else if hints {
        saved_status
    } else {
        word & 0xf000 != 0xf000
    };
    invalid.then_some("invalid A32 immediate MSR field mask or fixed bits")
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
    let invalid_register = |register| {
        register == 15 || (register == 13 && ArmRevision::lacks(revision, ArmRevision::V8))
    };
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

/// ARMv6 and earlier have no hints in the A32 MSR immediate space.
pub(super) fn lacks_a32_hints(revision: Option<ArmRevision>) -> bool {
    ArmRevision::lacks(revision, ArmRevision::V6K)
        && ArmRevision::lacks(revision, ArmRevision::V6T2)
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

// Arm DDI 0406C.d, B9.3.5 and B9.3.14. These encodings describe
// exceptions whose destinations depend on processor state.
pub(super) fn exception_call(
    bytes: &[u8],
    thumb: bool,
) -> Option<Result<Instruction, &'static str>> {
    let word = u32::from_le_bytes(bytes.try_into().ok()?);
    let (opcode, immediate, condition) = if thumb {
        let word = word.rotate_left(16);
        match word & 0xfff0_f000 {
            0xf7e0_8000 => (
                Opcode::HVC,
                ((word >> 4) & 0xf000) | (word & 0xfff),
                condition_from_bits(14),
            ),
            0xf7f0_8000 => {
                if word & 0xfff != 0 {
                    return Some(Err("invalid Thumb SMC fixed bits"));
                }
                (Opcode::SMC, (word >> 16) & 15, condition_from_bits(14))
            }
            _ => return None,
        }
    } else {
        let condition = (word >> 28) as u8;
        if condition == 15 {
            return None;
        }
        match word & 0x0ff0_00f0 {
            0x0140_0070 => {
                if condition != 14 {
                    return Some(Err("A32 HVC requires the AL condition"));
                }
                (
                    Opcode::HVC,
                    ((word >> 4) & 0xfff0) | (word & 15),
                    condition_from_bits(condition),
                )
            }
            0x0160_0070 => {
                if word & 0x000f_ff00 != 0 {
                    return Some(Err("invalid A32 SMC fixed bits"));
                }
                (Opcode::SMC, word & 15, condition_from_bits(condition))
            }
            _ => return None,
        }
    };
    Some(Ok(Instruction {
        condition,
        opcode,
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
    }))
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

pub(super) fn a32_register_branch_problem(word: u32) -> Option<&'static str> {
    // DDI 0406C.d A8.8.26–28. The caller has excluded the unconditional
    // instruction space. Bits 19:8 must all be one in the allocated forms.
    let selector = word & 0x0ff0_00f0;
    if !matches!(selector, 0x0120_0010 | 0x0120_0020 | 0x0120_0030) {
        return None;
    }
    if word & 0x000f_ff00 != 0x000f_ff00 {
        return Some("invalid A32 register branch fixed bits");
    }
    (word & 15 == 15 && selector != 0x0120_0010).then_some("invalid A32 register branch PC operand")
}

pub(super) fn a32_bxj(bytes: &[u8]) -> Option<Instruction> {
    let word = u32::from_le_bytes(bytes.try_into().ok()?);
    let condition = (word >> 28) as u8;
    if condition == 15 || word & 0x0fff_fff0 != 0x012f_ff20 {
        return None;
    }
    Some(Instruction {
        condition: super::condition_from_bits(condition),
        opcode: Opcode::BXJ,
        operands: [
            Operand::Reg(Reg::from_u8((word & 15) as u8)),
            Operand::Nothing,
            Operand::Nothing,
            Operand::Nothing,
        ],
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
    if is_a32_cps(word) {
        return Some(decode_cps(word));
    }
    None
}

fn is_a32_cps(word: u32) -> bool {
    word & 0xfff1_0020 == 0xf100_0000
}

fn decode_cps(word: u32) -> Result<String, &'static str> {
    let change_mode = word & 0x0002_0000 != 0;
    let mode = word & 0x1f;
    let flags = (word >> 6) & 7;
    let effect = (word >> 18) & 3;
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
