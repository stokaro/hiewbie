//! Unpredicated SVE immediate arithmetic and destructive complex addition.

use super::sign_extend;

enum Immediate {
    Signed,
    Unsigned,
    Shiftable,
}

pub(super) fn decode(word: u32, render: bool) -> Option<Result<String, &'static str>> {
    let (mnemonic, immediate) = match word & 0xff3f_c000 {
        0x2520_c000 => ("add", Immediate::Shiftable),
        0x2521_c000 => ("sub", Immediate::Shiftable),
        0x2523_c000 => ("subr", Immediate::Shiftable),
        0x2524_c000 => ("sqadd", Immediate::Shiftable),
        0x2525_c000 => ("uqadd", Immediate::Shiftable),
        0x2526_c000 => ("sqsub", Immediate::Shiftable),
        0x2527_c000 => ("uqsub", Immediate::Shiftable),
        0x2528_c000 => ("smax", Immediate::Signed),
        0x2529_c000 => ("umax", Immediate::Unsigned),
        0x252a_c000 => ("smin", Immediate::Signed),
        0x252b_c000 => ("umin", Immediate::Unsigned),
        0x2530_c000 => ("mul", Immediate::Signed),
        _ => return decode_complex_add(word, render).map(Ok),
    };

    let size = (word >> 22) & 3;
    let shifted = word & 0x2000 != 0;
    if shifted {
        if !matches!(immediate, Immediate::Shiftable) {
            return None;
        }
        if size == 0 {
            return Some(Err("reserved shift for SVE byte arithmetic"));
        }
    }
    if !render {
        return Some(Ok(String::new()));
    }

    let encoded = (word >> 5) & 0xff;
    let value = match immediate {
        Immediate::Signed => sign_extend(encoded, 8),
        Immediate::Shiftable if shifted => i64::from(encoded << 8),
        _ => i64::from(encoded),
    };
    let zero_shift = if shifted && encoded == 0 {
        ", lsl #8"
    } else {
        ""
    };
    let destination = word & 31;
    let element = ['b', 'h', 's', 'd'][size as usize];
    Some(Ok(format!(
        "{mnemonic} z{destination}.{element}, z{destination}.{element}, #{value}{zero_shift}"
    )))
}

fn decode_complex_add(word: u32, render: bool) -> Option<String> {
    let mnemonic = match word & 0xff3f_f800 {
        0x4500_d800 => "cadd",
        0x4501_d800 => "sqcadd",
        _ => return None,
    };
    if !render {
        return Some(String::new());
    }
    let element = ['b', 'h', 's', 'd'][((word >> 22) & 3) as usize];
    let destination = word & 31;
    let source = (word >> 5) & 31;
    let rotation = 90 + ((word >> 10) & 1) * 180;
    Some(format!(
        "{mnemonic} z{destination}.{element}, z{destination}.{element}, z{source}.{element}, #{rotation}"
    ))
}
