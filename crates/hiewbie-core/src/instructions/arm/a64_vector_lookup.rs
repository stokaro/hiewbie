//! A64 FEAT_LUT forms that read lookup tables in ordinary vector registers.

pub(super) fn decode(word: u32, render_text: bool) -> Option<Result<String, &'static str>> {
    let (mnemonic, bank, arrangement, table_count, index) = if word & 0xffa0_8c00 == 0x4e80_0000 {
        let segment_and_op = (word >> 12) & 7;
        if word & (1 << 22) != 0 {
            ("luti2", 'v', "8h", 1, segment_and_op)
        } else if segment_and_op & 1 != 0 {
            ("luti2", 'v', "16b", 1, segment_and_op >> 1)
        } else {
            return Some(Err("reserved Advanced SIMD LUTI2 segment selector"));
        }
    } else if word & 0xffe0_8c00 == 0x4e40_0000 {
        let segment_and_op = (word >> 12) & 7;
        if segment_and_op & 1 != 0 {
            ("luti4", 'v', "8h", 2, segment_and_op >> 1)
        } else if segment_and_op & 2 != 0 {
            ("luti4", 'v', "16b", 1, segment_and_op >> 2)
        } else {
            return Some(Err("reserved Advanced SIMD LUTI4 segment selector"));
        }
    } else {
        let high_index = (word >> 22) & 3;
        match word & 0xff20_fc00 {
            0x4520_b000 => ("luti2", 'z', "b", 1, high_index),
            0x4520_a800 | 0x4520_b800 => {
                ("luti2", 'z', "h", 1, high_index * 2 + ((word >> 12) & 1))
            }
            0x4520_a400 if word & (1 << 22) != 0 => ("luti4", 'z', "b", 1, high_index >> 1),
            0x4520_b400 => ("luti4", 'z', "h", 2, high_index),
            0x4520_bc00 => ("luti4", 'z', "h", 1, high_index),
            _ => return None,
        }
    };
    if !render_text {
        return Some(Ok(String::new()));
    }

    let destination = word & 31;
    let table = (word >> 5) & 31;
    let source = (word >> 16) & 31;
    let tables = if table_count == 1 {
        format!("{bank}{table}.{arrangement}")
    } else {
        let next = (table + 1) & 31;
        format!("{bank}{table}.{arrangement}, {bank}{next}.{arrangement}")
    };
    Some(Ok(format!(
        "{mnemonic} {bank}{destination}.{arrangement}, {{{tables}}}, {bank}{source}[{index}]"
    )))
}
