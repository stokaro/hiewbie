//! Unpredicated SVE multiply, dot product, and complex arithmetic with vector operands.

use std::fmt::Write;

pub(super) fn decode(word: u32, render: bool) -> Option<String> {
    let element_sizes = ['b', 'h', 's', 'd'];
    let size = ((word >> 22) & 3) as usize;
    let element = element_sizes[size];
    // The mask excludes the element-size selector and all three Z registers.
    let opcode = word & 0xff20_fc00;
    let (mnemonic, destination_element, source_element, rotated) = match opcode {
        0x0420_6000 => ("mul", element, element, false),
        0x0420_6400 if size == 0 => ("pmul", 'b', 'b', false),
        0x0420_6800 => ("smulh", element, element, false),
        0x0420_6c00 => ("umulh", element, element, false),
        0x0420_7000 => ("sqdmulh", element, element, false),
        0x0420_7400 => ("sqrdmulh", element, element, false),
        0x4400_7000 => ("sqrdmlah", element, element, false),
        0x4400_7400 => ("sqrdmlsh", element, element, false),
        0x4400_2000..=0x4400_2c00 => ("cmla", element, element, true),
        0x4400_3000..=0x4400_3c00 => ("sqrdcmlah", element, element, true),
        0x4400_0000 if size >= 2 => ("sdot", element, element_sizes[size - 2], false),
        0x4400_0400 if size >= 2 => ("udot", element, element_sizes[size - 2], false),
        0x4400_1000..=0x4400_1c00 if size >= 2 => ("cdot", element, element_sizes[size - 2], true),
        0x4400_c800 if size == 0 => ("sdot", 's', 'h', false),
        0x4400_cc00 if size == 0 => ("udot", 's', 'h', false),
        0x4400_7800 if size == 2 => ("usdot", 's', 'b', false),
        _ => {
            let (mnemonic, destination, source) = float_encoding(word)?;
            (mnemonic, destination, source, false)
        }
    };
    if !render {
        return Some(String::new());
    }

    let destination = word & 31;
    let first = (word >> 5) & 31;
    let second = (word >> 16) & 31;
    let mut text = format!(
        "{mnemonic} z{destination}.{destination_element}, z{first}.{source_element}, z{second}.{source_element}"
    );
    if rotated {
        let rotation = ((word >> 10) & 3) * 90;
        let _ = write!(text, ", #{rotation}");
    }
    Some(text)
}

fn float_encoding(word: u32) -> Option<(&'static str, char, char)> {
    // All floating-point forms have fixed layouts rather than a size field.
    Some(match word & 0xffe0_fc00 {
        0x6420_8000 => ("fdot", 's', 'h'),
        0x6420_8400 => ("fdot", 'h', 'b'),
        0x6460_8400 => ("fdot", 's', 'b'),
        0x6460_8000 => ("bfdot", 's', 'h'),
        0x64a0_8000 => ("fmlalb", 's', 'h'),
        0x64a0_8400 => ("fmlalt", 's', 'h'),
        0x64a0_a000 => ("fmlslb", 's', 'h'),
        0x64a0_a400 => ("fmlslt", 's', 'h'),
        0x64e0_8000 => ("bfmlalb", 's', 'h'),
        0x64e0_8400 => ("bfmlalt", 's', 'h'),
        0x64e0_a000 => ("bfmlslb", 's', 'h'),
        0x64e0_a400 => ("bfmlslt", 's', 'h'),
        0x64a0_8800 => ("fmlalb", 'h', 'b'),
        0x64a0_9800 => ("fmlalt", 'h', 'b'),
        0x6420_8800 => ("fmlallbb", 's', 'b'),
        0x6420_9800 => ("fmlallbt", 's', 'b'),
        0x6420_a800 => ("fmlalltb", 's', 'b'),
        0x6420_b800 => ("fmlalltt", 's', 'b'),
        _ => return None,
    })
}
