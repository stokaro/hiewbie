//! A64 SVE move prefixes and SVE/SME vector-length arithmetic.

use super::{a64_stack_or_register, sign_extend};

const ELEMENTS: [char; 4] = ['b', 'h', 's', 'd'];

pub(super) fn decode(word: u32, render_text: bool) -> Option<Result<String, &'static str>> {
    let destination = word & 31;
    let source = (word >> 5) & 31;
    if word & 0xff20_fc00 == 0x0420_bc00 {
        return Some(if word & 0x00df_0000 != 0 {
            Err("reserved unpredicated MOVPRFX selector")
        } else if render_text {
            Ok(format!("movprfx z{destination}, z{source}"))
        } else {
            Ok(String::new())
        });
    }
    if word & 0xff38_e000 == 0x0410_2000 {
        return Some(if word & 0x0006_0000 != 0 {
            Err("reserved predicated MOVPRFX selector")
        } else if render_text {
            let element = ELEMENTS[((word >> 22) & 3) as usize];
            let predicate = (word >> 10) & 7;
            let qualifier = if word & 0x0001_0000 == 0 { 'z' } else { 'm' };
            Ok(format!(
                "movprfx z{destination}.{element}, p{predicate}/{qualifier}, z{source}.{element}"
            ))
        } else {
            Ok(String::new())
        });
    }

    if word & 0xff20_f000 != 0x0420_5000 {
        return None;
    }
    let source = (word >> 16) & 31;
    let (mnemonic, reads_length) = match word & 0x00c0_0800 {
        0x0000_0000 => ("addvl", false),
        0x0040_0000 => ("addpl", false),
        0x0000_0800 => ("addsvl", false),
        0x0040_0800 => ("addspl", false),
        0x0080_0000 if source == 31 => ("rdvl", true),
        0x0080_0800 if source == 31 => ("rdsvl", true),
        _ => return Some(Err("reserved SVE stack frame size selector")),
    };
    if !render_text {
        return Some(Ok(String::new()));
    }

    let offset = sign_extend((word >> 5) & 63, 6);
    let text = if reads_length {
        let destination = if destination == 31 {
            "xzr".into()
        } else {
            format!("x{destination}")
        };
        format!("{mnemonic} {destination}, #{offset}")
    } else {
        let destination = a64_stack_or_register(destination);
        let source = a64_stack_or_register(source);
        format!("{mnemonic} {destination}, {source}, #{offset}")
    };
    Some(Ok(text))
}
