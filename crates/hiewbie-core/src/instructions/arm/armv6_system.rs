//! Unconditional A32 system and preload forms in the ARMv6 integer profiles.

use std::fmt::Write;

use super::armv6_media::REGISTERS;

pub(super) fn decode(word: u32) -> Option<Result<String, &'static str>> {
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
    if word & 0xff70_f000 == 0xf550_f000 {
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
