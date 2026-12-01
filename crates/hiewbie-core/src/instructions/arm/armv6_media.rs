//! A32 media forms missing from the selected ARM decoder.

use std::fmt::Write;

use super::{TextBuffer, condition_from_bits};

const REGISTERS: [&str; 15] = [
    "r0", "r1", "r2", "r3", "r4", "r5", "r6", "r7", "r8", "r9", "r10", "r11", "r12", "sp", "lr",
];

pub(super) fn decode(word: u32) -> Option<Result<String, &'static str>> {
    // The all-ones condition belongs to a different A32 encoding space.
    let condition = (word >> 28) as u8;
    if condition == 0xf {
        return None;
    }
    let reverse = match word & 0x0fff_0ff0 {
        0x06bf_0f30 => Some("rev"),
        0x06bf_0fb0 => Some("rev16"),
        0x06ff_0fb0 => Some("revsh"),
        _ => None,
    };
    let (mnemonic, add_register, rotate) = if let Some(reverse) = reverse {
        (reverse, None, 0)
    } else {
        let (plain, add) = match word & 0x0ff0_03f0 {
            0x0680_0070 => ("sxtb16", "sxtab16"),
            0x06a0_0070 => ("sxtb", "sxtab"),
            0x06b0_0070 => ("sxth", "sxtah"),
            0x06c0_0070 => ("uxtb16", "uxtab16"),
            0x06e0_0070 => ("uxtb", "uxtab"),
            0x06f0_0070 => ("uxth", "uxtah"),
            _ => return None,
        };
        let rn = ((word >> 16) & 0xf) as u8;
        let (name, register) = if rn == 15 {
            (plain, None)
        } else {
            (add, Some(REGISTERS[usize::from(rn)]))
        };
        (name, register, ((word >> 10) & 3) * 8)
    };
    let rd = ((word >> 12) & 0xf) as u8;
    let rm = (word & 0xf) as u8;
    if rd == 15 || rm == 15 {
        return Some(Err("invalid ARM media instruction register"));
    }
    let mut text = TextBuffer::new();
    let _ = write!(
        text,
        "{mnemonic}{} {}, ",
        condition_from_bits(condition),
        REGISTERS[usize::from(rd)]
    );
    if let Some(register) = add_register {
        let _ = write!(text, "{register}, ");
    }
    text.append(REGISTERS[usize::from(rm)]);
    if rotate != 0 {
        let _ = write!(text, ", ror 0x{rotate:x}");
    }
    Some(Ok(text.finish()))
}
