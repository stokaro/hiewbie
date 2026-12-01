//! A64 Streaming SVE length arithmetic and instructions that address ZA.

use std::fmt::Write;

const ELEMENTS: [char; 5] = ['b', 'h', 's', 'd', 'q'];

pub(super) fn decode(word: u32) -> Option<String> {
    match word >> 24 {
        0x80 | 0x81 | 0xa0 | 0xa1 => outer_product(word),
        0xc0 => tile_add(word)
            .or_else(|| tile_move(word))
            .or_else(|| (word & 0xffff_ff00 == 0xc008_0000).then(|| zero(word as u8))),
        0xe0 | 0xe1 => tile_memory(word).or_else(|| array_vector_memory(word)),
        0x04 => streaming_length(word),
        _ => None,
    }
}

fn outer_product(word: u32) -> Option<String> {
    let subtract = word & 0x10 != 0;
    let (operation, output, input) = match word & 0xffe0_0008 {
        0x8080_0000 => ("fmop", 's', 's'),
        0x8080_0008 => ("bmop", 's', 's'),
        0x80a0_0000 if !subtract => ("fmop", 's', 'b'),
        0x80a0_0008 if !subtract => ("fmop", 'h', 'b'),
        0x80c0_0000 => ("fmop", 'd', 'd'),
        0x8180_0000 => ("bfmop", 's', 'h'),
        0x8180_0008 => ("fmop", 'h', 'h'),
        0x81a0_0000 => ("fmop", 's', 'h'),
        0x81a0_0008 => ("bfmop", 'h', 'h'),
        0xa080_0000 => ("smop", 's', 'b'),
        0xa080_0008 => ("smop", 's', 'h'),
        0xa0a0_0000 => ("sumop", 's', 'b'),
        0xa0c0_0000 => ("smop", 'd', 'h'),
        0xa0e0_0000 => ("sumop", 'd', 'h'),
        0xa180_0000 => ("usmop", 's', 'b'),
        0xa180_0008 => ("umop", 's', 'h'),
        0xa1a0_0000 => ("umop", 's', 'b'),
        0xa1c0_0000 => ("usmop", 'd', 'h'),
        0xa1e0_0000 => ("umop", 'd', 'h'),
        _ => return None,
    };
    let tile = word & 7;
    // ZA has two halfword, four word, and eight doubleword tiles.
    if (output == 'h' && tile >= 2) || (output == 's' && tile >= 4) {
        return None;
    }
    let suffix = if subtract { 's' } else { 'a' };
    let first = (word >> 5) & 31;
    let second = (word >> 16) & 31;
    let row_predicate = (word >> 10) & 7;
    let column_predicate = (word >> 13) & 7;
    Some(format!(
        "{operation}{suffix} za{tile}.{output}, p{row_predicate}/m, p{column_predicate}/m, z{first}.{input}, z{second}.{input}"
    ))
}

fn tile_add(word: u32) -> Option<String> {
    let (operation, element) = match word & 0xffff_0018 {
        0xc090_0000 => ("addha", 's'),
        0xc091_0000 => ("addva", 's'),
        0xc0d0_0000 => ("addha", 'd'),
        0xc0d1_0000 => ("addva", 'd'),
        _ => return None,
    };
    let tile = word & 7;
    if element == 's' && tile >= 4 {
        return None;
    }
    let vector = (word >> 5) & 31;
    let row_predicate = (word >> 10) & 7;
    let column_predicate = (word >> 13) & 7;
    Some(format!(
        "{operation} za{tile}.{element}, p{row_predicate}/m, p{column_predicate}/m, z{vector}.{element}"
    ))
}

fn tile_slice(word: u32, size: usize, encoded_slice: u32) -> String {
    // At the minimum streaming vector length, the four-bit field partitions
    // into the tile number and an element index within the tile slice.
    let index_bits = 4 - size;
    let tile = encoded_slice >> index_bits;
    let offset = encoded_slice & ((1 << index_bits) - 1);
    let orientation = if word & (1 << 15) == 0 { 'h' } else { 'v' };
    let selector = 12 + ((word >> 13) & 3);
    let element = ELEMENTS[size];
    format!("za{tile}{orientation}.{element}[w{selector}, {offset}]")
}

fn tile_move(word: u32) -> Option<String> {
    if word & 0xff3c_0000 != 0xc000_0000 {
        return None;
    }
    let size = match ((word >> 22) & 3, word & (1 << 16) != 0) {
        (3, true) => 4,
        (size, false) => size as usize,
        _ => return None,
    };
    let element = ELEMENTS[size];
    let predicate = (word >> 10) & 7;
    if word & (1 << 17) == 0 {
        if word & (1 << 4) != 0 {
            return None;
        }
        let slice = tile_slice(word, size, word & 15);
        let vector = (word >> 5) & 31;
        return Some(format!("mov {slice}, p{predicate}/m, z{vector}.{element}"));
    }

    let vector = word & 31;
    let slice = tile_slice(word, size, (word >> 5) & 15);
    if word & (1 << 9) == 0 {
        Some(format!("mov z{vector}.{element}, p{predicate}/m, {slice}"))
    } else if predicate == 0 {
        Some(format!("movaz z{vector}.{element}, {slice}"))
    } else {
        None
    }
}

fn tile_memory(word: u32) -> Option<String> {
    if word & 0xfe00_0010 != 0xe000_0000 {
        return None;
    }
    let (size, suffix) = match (word >> 22) & 7 {
        0 => (0, 'b'),
        1 => (1, 'h'),
        2 => (2, 'w'),
        3 => (3, 'd'),
        7 => (4, 'q'),
        _ => return None,
    };
    let slice = tile_slice(word, size, word & 15);
    let predicate = (word >> 10) & 7;
    let (operation, predication) = if word & (1 << 21) == 0 {
        ("ld1", "/z")
    } else {
        ("st1", "")
    };
    let base = stack_or_register((word >> 5) & 31);
    let index = (word >> 16) & 31;
    let address = match (index, size) {
        (31, _) => format!("[{base}]"),
        (index, 0) => format!("[{base}, x{index}]"),
        (index, size) => format!("[{base}, x{index}, lsl #{size}]"),
    };
    Some(format!(
        "{operation}{suffix} {{{slice}}}, p{predicate}{predication}, {address}"
    ))
}

fn array_vector_memory(word: u32) -> Option<String> {
    if word & 0xffdf_9c10 != 0xe100_0000 {
        return None;
    }
    let operation = if word & (1 << 21) == 0 { "ldr" } else { "str" };
    let selector = 12 + ((word >> 13) & 3);
    let base = stack_or_register((word >> 5) & 31);
    let offset = word & 15;
    let address = if offset == 0 {
        format!("[{base}]")
    } else {
        format!("[{base}, #{offset}, mul vl]")
    };
    Some(format!("{operation} za[w{selector}, {offset}], {address}"))
}

fn zero(mask: u8) -> String {
    match mask {
        0 => return "zero {}".into(),
        0xff => return "zero {za}".into(),
        0x55 => return "zero {za0.h}".into(),
        0xaa => return "zero {za1.h}".into(),
        _ => {}
    }
    // A word tile aliases doubleword tiles whose numbers differ by four.
    let (mask, element) = if mask & 15 == mask >> 4 {
        (mask & 15, 's')
    } else {
        (mask, 'd')
    };
    let mut text = String::from("zero {");
    for (index, tile) in (0..8).filter(|tile| mask & (1 << tile) != 0).enumerate() {
        if index != 0 {
            text.push_str(", ");
        }
        let _ = write!(text, "za{tile}.{element}");
    }
    text.push('}');
    text
}

fn streaming_length(word: u32) -> Option<String> {
    let offset = super::sign_extend((word >> 5) & 63, 6);
    let destination = word & 31;
    if word & 0xffff_f800 == 0x04bf_5800 {
        let register = if destination == 31 {
            "xzr".into()
        } else {
            format!("x{destination}")
        };
        return Some(format!("rdsvl {register}, #{offset}"));
    }
    let operation = match word & 0xffe0_f800 {
        0x0420_5800 => "addsvl",
        0x0460_5800 => "addspl",
        _ => return None,
    };
    let source = stack_or_register((word >> 16) & 31);
    let destination = stack_or_register(destination);
    Some(format!("{operation} {destination}, {source}, #{offset}"))
}

fn stack_or_register(register: u32) -> String {
    if register == 31 {
        "sp".into()
    } else {
        format!("x{register}")
    }
}
