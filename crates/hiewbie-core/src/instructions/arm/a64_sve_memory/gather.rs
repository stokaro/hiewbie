//! SVE1 noncontiguous loads and stores from Arm DDI 0602 (2025-03).

use super::{MEMORY_WIDTHS, scalar_base};

pub(super) fn decode(word: u32) -> Option<String> {
    let size = ((word >> 23) & 3) as usize;
    let store = word >> 29 == 0b111;
    let (lane, address) = if store {
        scatter_address(word, size)?
    } else {
        gather_address(word, size)?
    };
    let lane_size = if lane == 's' { 2 } else { 3 };
    let signed = !store && word & (1 << 14) == 0;
    if size > lane_size || (signed && size == lane_size) {
        return None;
    }
    let mnemonic = if store {
        "st1"
    } else if word & (1 << 13) == 0 {
        "ld1"
    } else {
        "ldff1"
    };
    let extension = if signed { "s" } else { "" };
    let predicate_suffix = if store { "" } else { "/z" };
    let register = word & 31;
    let predicate = (word >> 10) & 7;
    let width = MEMORY_WIDTHS[size];
    Some(format!(
        "{mnemonic}{extension}{width} {{ z{register}.{lane} }}, p{predicate}{predicate_suffix}, [{address}]"
    ))
}

fn gather_address(word: u32, size: usize) -> Option<(char, String)> {
    let lane = if word & (1 << 30) == 0 { 's' } else { 'd' };
    let scaled = word & (1 << 21) != 0;
    let address = match word {
        word if word & 0xbe60_8000 == 0x8420_8000 => vector_base(word, lane, size),
        // The scaled byte encodings in these spaces belong to prefetch.
        word if word & 0xfe40_8000 == 0xc440_8000 => scalar_index(word, lane, "lsl", scaled, size)?,
        word if word & 0xbe00_8000 == 0x8400_0000 => {
            let extend = index_extension(word & (1 << 22) != 0);
            scalar_index(word, lane, extend, scaled, size)?
        }
        _ => return None,
    };
    Some((lane, address))
}

fn scatter_address(word: u32, size: usize) -> Option<(char, String)> {
    if word & 0xfe00_0000 != 0xe400_0000 {
        return None;
    }
    let bit_22 = word & (1 << 22) != 0;
    let bit_21 = word & (1 << 21) != 0;
    let (lane, address) = match (word >> 13) & 7 {
        5 if bit_22 => {
            let lane = if bit_21 { 's' } else { 'd' };
            (lane, vector_base(word, lane, size))
        }
        5 => ('d', scalar_index(word, 'd', "lsl", bit_21, size)?),
        4 | 6 => {
            let lane = if bit_22 { 's' } else { 'd' };
            let extend = index_extension(word & (1 << 14) != 0);
            (lane, scalar_index(word, lane, extend, bit_21, size)?)
        }
        _ => return None,
    };
    Some((lane, address))
}

fn index_extension(signed: bool) -> &'static str {
    if signed { "sxtw" } else { "uxtw" }
}

fn scalar_index(
    word: u32,
    lane: char,
    extension: &str,
    scaled: bool,
    size: usize,
) -> Option<String> {
    let base = scalar_base(word);
    let index = (word >> 16) & 31;
    match (scaled, size, extension) {
        (true, 0, _) => None,
        (true, _, _) => Some(format!("{base}, z{index}.{lane}, {extension} #{size}")),
        (false, _, "lsl") => Some(format!("{base}, z{index}.{lane}")),
        (false, _, _) => Some(format!("{base}, z{index}.{lane}, {extension}")),
    }
}

fn vector_base(word: u32, lane: char, size: usize) -> String {
    let base = (word >> 5) & 31;
    let offset = ((word >> 16) & 31) << size;
    if offset == 0 {
        format!("z{base}.{lane}")
    } else {
        format!("z{base}.{lane}, #{offset}")
    }
}
