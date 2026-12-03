//! SVE register and immediate logical operations and vector address generation.

use super::a64_encoding::logical_mask_width;

const ELEMENTS: [char; 4] = ['b', 'h', 's', 'd'];

pub(super) fn decode(word: u32, render: bool) -> Option<Result<String, &'static str>> {
    if word & 0xff30_0000 == 0x0500_0000 {
        return Some(logical_immediate(word, render));
    }
    if word & 0xff20_f000 == 0x0420_2000 {
        return Some(Err("reserved SVE logical register opcode"));
    }
    if word & 0xff20_fc00 == 0x0420_3000 {
        return Some(Ok(if render {
            logical_register(word)
        } else {
            String::new()
        }));
    }
    if word & 0xff20_f000 == 0x0420_a000 {
        return Some(Ok(if render {
            vector_address(word)
        } else {
            String::new()
        }));
    }
    None
}

fn logical_immediate(word: u32, render: bool) -> Result<String, &'static str> {
    if word & 0x000c_0000 != 0 {
        return Err("reserved SVE logical immediate opcode");
    }
    let n = (word >> 17) & 1;
    let imms = (word >> 5) & 63;
    let width = logical_mask_width(n, imms).ok_or("reserved SVE logical immediate element size")?;
    let levels = width - 1;
    if imms & levels == levels {
        return Err("reserved all-ones SVE logical immediate element");
    }
    if !render {
        return Ok(String::new());
    }

    let ones = (1_u64 << ((imms & levels) + 1)) - 1;
    let rotation = (word >> 11) & levels;
    let mask = u64::MAX >> (64 - width);
    let mut value = ((ones >> rotation) | (ones << ((width - rotation) & levels))) & mask;
    // The printed arrangement is at least one byte, even when the mask
    // repeats every two or four bits.
    let mut display_width = width;
    while display_width < 8 {
        value |= value << display_width;
        display_width *= 2;
    }
    let element = ELEMENTS[(display_width.trailing_zeros() - 3) as usize];
    let destination = word & 31;
    let mnemonic = ["orr", "eor", "and", "dupm"][((word >> 22) & 3) as usize];
    if mnemonic == "dupm" {
        let shift = 64 - display_width;
        let signed = ((value << shift) as i64) >> shift;
        let fits_duplicate = i8::try_from(signed).is_ok()
            || (signed & 255 == 0 && i8::try_from(signed >> 8).is_ok());
        let mnemonic = if fits_duplicate { "dupm" } else { "mov" };
        Ok(format!("{mnemonic} z{destination}.{element}, #{value:#x}"))
    } else {
        Ok(format!(
            "{mnemonic} z{destination}.{element}, z{destination}.{element}, #{value:#x}"
        ))
    }
}

fn logical_register(word: u32) -> String {
    let destination = word & 31;
    let left = (word >> 5) & 31;
    let right = (word >> 16) & 31;
    let mnemonic = ["and", "orr", "eor", "bic"][((word >> 22) & 3) as usize];
    if mnemonic == "orr" && left == right {
        format!("mov z{destination}.d, z{left}.d")
    } else {
        format!("{mnemonic} z{destination}.d, z{left}.d, z{right}.d")
    }
}

fn vector_address(word: u32) -> String {
    let destination = word & 31;
    let base = (word >> 5) & 31;
    let index = (word >> 16) & 31;
    let shift = (word >> 10) & 3;
    let (element, extension) = match (word >> 22) & 3 {
        0 => ('d', Some("sxtw")),
        1 => ('d', Some("uxtw")),
        2 => ('s', None),
        _ => ('d', None),
    };
    let operands = format!("adr z{destination}.{element}, [z{base}.{element}, z{index}.{element}");
    match (extension, shift) {
        (None, 0) => format!("{operands}]"),
        (Some(extension), 0) => format!("{operands}, {extension}]"),
        (extension, shift) => format!("{operands}, {} #{shift}]", extension.unwrap_or("lsl")),
    }
}
