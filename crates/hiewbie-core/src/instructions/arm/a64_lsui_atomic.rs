//! FEAT_LSUI atomic memory instructions absent from the bundled decoder.

use super::{
    a64_extensions::scalar, a64_ordered_memory::overlap_note, a64_sve_memory::scalar_base,
};

const ORDER: [&str; 4] = ["", "l", "a", "al"];

pub(super) fn decode(word: u32, render: bool) -> Option<Result<String, &'static str>> {
    if word & 0x3fa0_0000 == 0x0980_0000 {
        Some(compare_swap(word, render))
    } else if word & 0xbf20_0c00 == 0x1920_0400 {
        Some(update(word, render))
    } else if word & 0xbfa0_0000 == 0x8900_0000 {
        Some(Ok(exclusive(word, render)))
    } else {
        None
    }
}

fn compare_swap(word: u32, render: bool) -> Result<String, &'static str> {
    if word & (1 << 30) == 0 || (word >> 10) & 31 != 31 {
        return Err("unallocated AArch64 LSUI compare-and-swap fields");
    }
    let pair = word >> 31 == 0;
    let compare = (word >> 16) & 31;
    let replacement = word & 31;
    if pair && (compare | replacement) & 1 != 0 {
        return Err("odd first register in AArch64 LSUI compare-and-swap pair");
    }
    if !render {
        return Ok(String::new());
    }

    let order = ORDER[(((word >> 21) & 2) | ((word >> 15) & 1)) as usize];
    let base = scalar_base(word);
    let compare_first = scalar('x', compare);
    let replacement_first = scalar('x', replacement);
    if pair {
        let compare_second = scalar('x', compare + 1);
        let replacement_second = scalar('x', replacement + 1);
        Ok(format!(
            "casp{order}t {compare_first}, {compare_second}, {replacement_first}, {replacement_second}, [{base}]"
        ))
    } else {
        Ok(format!(
            "cas{order}t {compare_first}, {replacement_first}, [{base}]"
        ))
    }
}

fn update(word: u32, render: bool) -> Result<String, &'static str> {
    let operation = (word >> 12) & 15;
    let name = match operation {
        0 => "add",
        1 => "clr",
        3 => "set",
        8 => "",
        _ => return Err("unallocated AArch64 LSUI atomic operation"),
    };
    if !render {
        return Ok(String::new());
    }

    let ordering = ((word >> 22) & 3) as usize;
    let order = ORDER[ordering];
    let width = data_width(word);
    let source = scalar(width, (word >> 16) & 31);
    let target = word & 31;
    let base = scalar_base(word);
    if operation != 8 && target == 31 && ordering < 2 {
        return Ok(format!("stt{name}{order} {source}, [{base}]"));
    }
    let target = scalar(width, target);
    let prefix = if operation == 8 { "swpt" } else { "ldt" };
    Ok(format!(
        "{prefix}{name}{order} {source}, {target}, [{base}]"
    ))
}

fn exclusive(word: u32, render: bool) -> String {
    if !render {
        return String::new();
    }

    let base = scalar_base(word);
    let data = word & 31;
    let target = scalar(data_width(word), data);
    let ordered = word & (1 << 15) != 0;
    if word & (1 << 22) != 0 {
        let mnemonic = if ordered { "ldatxr" } else { "ldtxr" };
        // Exclusive loads ignore Rs and Rt2. Exclusive stores ignore Rt2.
        return format!("{mnemonic} {target}, [{base}]");
    }

    let mnemonic = if ordered { "stltxr" } else { "sttxr" };
    let status = (word >> 16) & 31;
    let address_register = (word >> 5) & 31;
    let note = overlap_note(status == data || status == address_register && address_register != 31);
    let status = scalar('w', status);
    format!("{mnemonic} {status}, {target}, [{base}]{note}")
}

fn data_width(word: u32) -> char {
    if word & (1 << 30) != 0 { 'x' } else { 'w' }
}
