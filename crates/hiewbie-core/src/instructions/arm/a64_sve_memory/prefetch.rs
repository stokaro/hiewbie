//! SVE contiguous and gather prefetch from Arm DDI 0602 (2025-03).

use super::{
    MEMORY_WIDTHS, immediate_address, index_extension, register_address, scalar_base,
    scalar_vector_address, vector_immediate_address,
};

pub(super) fn decode(word: u32) -> Option<String> {
    if word & 16 != 0 {
        return None; // The operation field holds four bits.
    }
    let transfer_size = ((word >> 23) & 3) as usize;
    let prefetch_size = ((word >> 13) & 3) as usize;
    let lane = if word & (1 << 30) == 0 { 's' } else { 'd' };
    let (size, address) = match word {
        word if word & 0xbe60_e000 == 0x8400_e000 => (
            transfer_size,
            vector_immediate_address(word, lane, transfer_size),
        ),
        word if word & 0xbfa0_8000 == 0x8420_0000 => {
            let extend = Some(index_extension(word & (1 << 22) != 0));
            (
                prefetch_size,
                scalar_vector_address(word, lane, extend, prefetch_size),
            )
        }
        word if word & 0xffe0_8000 == 0xc460_8000 => (
            prefetch_size,
            scalar_vector_address(word, 'd', None, prefetch_size),
        ),
        word if word & 0xfe60_e000 == 0x8400_c000 => {
            let index = (word >> 16) & 31;
            if index == 31 {
                return None;
            }
            (
                transfer_size,
                register_address(&scalar_base(word), index, transfer_size),
            )
        }
        word if word & 0xffc0_8000 == 0x85c0_0000 => {
            let offset = (((word >> 16) & 63) as i32 ^ 32) - 32;
            (
                prefetch_size,
                immediate_address(&scalar_base(word), offset, ", mul vl"),
            )
        }
        _ => return None,
    };
    let operation = word & 15;
    let hint = match operation {
        0 => "pldl1keep",
        1 => "pldl1strm",
        2 => "pldl2keep",
        3 => "pldl2strm",
        4 => "pldl3keep",
        5 => "pldl3strm",
        8 => "pstl1keep",
        9 => "pstl1strm",
        10 => "pstl2keep",
        11 => "pstl2strm",
        12 => "pstl3keep",
        13 => "pstl3strm",
        _ => {
            return Some(format_prefetch(
                word,
                size,
                &format!("#{operation}"),
                &address,
            ));
        }
    };
    Some(format_prefetch(word, size, hint, &address))
}

fn format_prefetch(word: u32, size: usize, hint: &str, address: &str) -> String {
    let width = MEMORY_WIDTHS[size];
    let predicate = (word >> 10) & 7;
    format!("prf{width} {hint}, p{predicate}, [{address}]")
}
