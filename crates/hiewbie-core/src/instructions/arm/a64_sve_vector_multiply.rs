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
        0x6420_8000 if size == 1 => ("bfdot", 's', 'h', false),
        0x6420_8000 if size == 3 => ("bfmlalb", 's', 'h', false),
        0x6420_8400 if size == 3 => ("bfmlalt", 's', 'h', false),
        0x6420_a000 if size == 3 => ("bfmlslb", 's', 'h', false),
        0x6420_a400 if size == 3 => ("bfmlslt", 's', 'h', false),
        _ => return None,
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
