//! Unpredicated SVE and Advanced SIMD matrix multiply-accumulate encodings.

pub(super) fn decode(word: u32, render: bool) -> Option<String> {
    // All ten forms use the same three five-bit register fields.
    let (mnemonic, register, destination_layout, source_layout) = match word & 0xffe0_fc00 {
        0x64a0_e400 => ("fmmla", 'z', "s", "s"),
        0x64e0_e400 => ("fmmla", 'z', "d", "d"),
        0x4500_9800 => ("smmla", 'z', "s", "b"),
        0x45c0_9800 => ("ummla", 'z', "s", "b"),
        0x4580_9800 => ("usmmla", 'z', "s", "b"),
        0x6460_e400 => ("bfmmla", 'z', "s", "h"),
        0x4e80_a400 => ("smmla", 'v', "4s", "16b"),
        0x6e80_a400 => ("ummla", 'v', "4s", "16b"),
        0x4e80_ac00 => ("usmmla", 'v', "4s", "16b"),
        0x6e40_ec00 => ("bfmmla", 'v', "4s", "8h"),
        _ => return None,
    };
    if !render {
        return Some(String::new());
    }
    let destination = word & 31;
    let first = (word >> 5) & 31;
    let second = (word >> 16) & 31;
    Some(format!(
        "{mnemonic} {register}{destination}.{destination_layout}, {register}{first}.{source_layout}, {register}{second}.{source_layout}"
    ))
}
