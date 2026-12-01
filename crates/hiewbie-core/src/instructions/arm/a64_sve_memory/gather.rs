//! SVE noncontiguous loads and stores from Arm DDI 0602 (2025-03).

use super::{
    MEMORY_WIDTHS, index_extension, register_address, scalar_vector_address, vector_base,
    vector_immediate_address,
};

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
        word if word & 0xbe60_8000 == 0x8420_8000 => vector_immediate_address(word, lane, size),
        // The scaled byte encodings in these spaces belong to prefetch.
        word if word & 0xfe40_8000 == 0xc440_8000 => scalar_index(word, lane, None, scaled, size)?,
        word if word & 0xbe00_8000 == 0x8400_0000 => {
            let extend = index_extension(word & (1 << 22) != 0);
            scalar_index(word, lane, Some(extend), scaled, size)?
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
            (lane, vector_immediate_address(word, lane, size))
        }
        5 => ('d', scalar_index(word, 'd', None, bit_21, size)?),
        4 | 6 => {
            let lane = if bit_22 { 's' } else { 'd' };
            let extend = index_extension(word & (1 << 14) != 0);
            (lane, scalar_index(word, lane, Some(extend), bit_21, size)?)
        }
        _ => return None,
    };
    Some((lane, address))
}

fn scalar_index(
    word: u32,
    lane: char,
    extension: Option<&str>,
    scaled: bool,
    size: usize,
) -> Option<String> {
    if scaled && size == 0 {
        return None;
    }
    let shift = if scaled { size } else { 0 };
    Some(scalar_vector_address(word, lane, extension, shift))
}

pub(super) fn decode_non_temporal(word: u32) -> Option<String> {
    // SVE2 puts the vector in the base field and the unscaled scalar in the
    // index field. The load opcode selects signedness differently for S and D.
    let (lane, mnemonic, max_size, zeroing) = match word & 0xfe60_e000 {
        0x8400_8000 => ('s', "ldnt1s", 1, "/z"),
        0x8400_a000 => ('s', "ldnt1", 2, "/z"),
        0xc400_8000 => ('d', "ldnt1s", 2, "/z"),
        0xc400_c000 => ('d', "ldnt1", 3, "/z"),
        0xe440_2000 => ('s', "stnt1", 2, ""),
        0xe400_2000 => ('d', "stnt1", 3, ""),
        _ => return None,
    };
    let size = ((word >> 23) & 3) as usize;
    if size > max_size {
        return None;
    }
    let width = MEMORY_WIDTHS[size];
    let register = word & 31;
    let predicate = (word >> 10) & 7;
    let index = (word >> 16) & 31;
    let address = register_address(&vector_base(word, lane), index, 0);
    Some(format!(
        "{mnemonic}{width} {{ z{register}.{lane} }}, p{predicate}{zeroing}, [{address}]"
    ))
}
