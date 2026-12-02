//! Scalar AArch64 extensions absent from the bundled decoder.

use super::{a64_extensions::scalar, a64_sve_memory::scalar_base};

const MIN_MAX: [&str; 4] = ["smax", "umax", "smin", "umin"];

pub(super) fn decode(word: u32, render: bool) -> Option<String> {
    cssc(word, render).or_else(|| checked_pointer_arithmetic(word, render))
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
