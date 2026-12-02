//! Scalar AArch64 extensions absent from the bundled decoder.

use super::{a64_extensions::scalar, a64_sve_memory::scalar_base};

const MIN_MAX: [&str; 4] = ["smax", "umax", "smin", "umin"];

pub(super) fn decode(word: u32, render: bool) -> Option<String> {
    cssc(word, render)
        .or_else(|| checked_pointer_arithmetic(word, render))
        .or_else(|| bfloat_convert(word, render))
        .or_else(|| fp_register_convert(word, render))
}

fn bfloat_convert(word: u32, render: bool) -> Option<String> {
    (word & 0xffff_fc00 == 0x1e63_4000).then(|| {
        if render {
            format!("bfcvt h{}, s{}", word & 31, (word >> 5) & 31)
        } else {
            String::new()
        }
    })
}

fn fp_register_convert(word: u32, render: bool) -> Option<String> {
    if word & 0x7f20_fc00 != 0x1e20_0000 {
        return None;
    }

    // FEAT_FPRCVT stores a converted integer in a SIMD&FP register, using
    // different integer and floating-point widths in these encodings.
    let (integer, float) = match (word >> 31 != 0, (word >> 22) & 3) {
        (false, 1) => ('s', 'd'),
        (false, 3) => ('s', 'h'),
        (true, 0) => ('d', 's'),
        (true, 3) => ('d', 'h'),
        _ => return None,
    };
    let operation = (word >> 16) & 31;
    let mnemonic = match operation {
        0x0a => "fcvtns",
        0x0b => "fcvtnu",
        0x12 => "fcvtps",
        0x13 => "fcvtpu",
        0x14 => "fcvtms",
        0x15 => "fcvtmu",
        0x16 => "fcvtzs",
        0x17 => "fcvtzu",
        0x1a => "fcvtas",
        0x1b => "fcvtau",
        0x1c => "scvtf",
        0x1d => "ucvtf",
        _ => return None,
    };
    let (destination, source) = if matches!(operation, 0x1c | 0x1d) {
        (float, integer)
    } else {
        (integer, float)
    };
    Some(if render {
        format!(
            "{mnemonic} {destination}{}, {source}{}",
            word & 31,
            (word >> 5) & 31
        )
    } else {
        String::new()
    })
}

fn cssc(word: u32, render: bool) -> Option<String> {
    let width = if word >> 31 == 0 { 'w' } else { 'x' };
    let destination = word & 31;
    let first = (word >> 5) & 31;
    let unary = match word & 0x7fff_fc00 {
        0x5ac0_1800 => Some("ctz"),
        0x5ac0_1c00 => Some("cnt"),
        0x5ac0_2000 => Some("abs"),
        _ => None,
    };
    if let Some(mnemonic) = unary {
        return Some(if render {
            format!(
                "{mnemonic} {}, {}",
                scalar(width, destination),
                scalar(width, first)
            )
        } else {
            String::new()
        });
    }

    if word & 0x7fe0_f000 == 0x1ac0_6000 {
        let mnemonic = MIN_MAX[((word >> 10) & 3) as usize];
        return Some(if render {
            format!(
                "{mnemonic} {}, {}, {}",
                scalar(width, destination),
                scalar(width, first),
                scalar(width, (word >> 16) & 31)
            )
        } else {
            String::new()
        });
    }

    if word & 0x7ff0_0000 != 0x11c0_0000 {
        return None;
    }
    let operation = (word >> 18) & 3;
    let mnemonic = MIN_MAX[operation as usize];
    let bits = ((word >> 10) & 255) as u8;
    let immediate = if operation & 1 == 0 {
        i32::from(bits as i8)
    } else {
        i32::from(bits)
    };
    Some(if render {
        format!(
            "{mnemonic} {}, {}, #{immediate}",
            scalar(width, destination),
            scalar(width, first)
        )
    } else {
        String::new()
    })
}

fn checked_pointer_arithmetic(word: u32, render: bool) -> Option<String> {
    let operation = word & 0xffe0_e000;
    if matches!(operation, 0x9a00_2000 | 0xda00_2000) {
        return Some(if render {
            let mnemonic = if operation == 0x9a00_2000 {
                "addpt"
            } else {
                "subpt"
            };
            let destination = if word & 31 == 31 {
                "sp".into()
            } else {
                scalar('x', word & 31)
            };
            let mut text = format!(
                "{mnemonic} {destination}, {}, {}",
                scalar_base(word),
                scalar('x', (word >> 16) & 31)
            );
            let shift = (word >> 10) & 7;
            if shift != 0 {
                use std::fmt::Write;
                let _ = write!(text, ", lsl #{shift}");
            }
            text
        } else {
            String::new()
        });
    }

    let mnemonic = match word & 0xffe0_8000 {
        0x9b60_0000 => "maddpt",
        0x9b60_8000 => "msubpt",
        _ => return None,
    };
    Some(if render {
        format!(
            "{mnemonic} {}, {}, {}, {}",
            scalar('x', word & 31),
            scalar('x', (word >> 5) & 31),
            scalar('x', (word >> 16) & 31),
            scalar('x', (word >> 10) & 31)
        )
    } else {
        String::new()
    })
}
