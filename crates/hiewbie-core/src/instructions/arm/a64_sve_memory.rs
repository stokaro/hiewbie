//! Scalable-vector memory instructions.
//! Encodings and operand semantics are from Arm DDI 0602 (2025-03).

mod gather;
mod prefetch;

use std::fmt::Write as _;

const LANES: [char; 4] = ['b', 'h', 's', 'd'];
const MEMORY_WIDTHS: [char; 4] = ['b', 'h', 'w', 'd'];

pub(super) fn decode(word: u32) -> Option<String> {
    contiguous_transfer(word)
        .or_else(|| replicate_load(word))
        .or_else(|| gather::decode(word))
        .or_else(|| gather::decode_non_temporal(word))
        .or_else(|| prefetch::decode(word))
        .or_else(|| whole_register_transfer(word))
}

fn contiguous_transfer(word: u32) -> Option<String> {
    let index = (word >> 16) & 31;
    let (mnemonic, register_index, grouped) = match word & 0xfe00_e000 {
        0xa400_a000 if index < 16 => ("ld1", false, false),
        0xa400_a000 => ("ldnf1", false, false),
        0xa400_4000 => ("ld1", true, false),
        0xa400_6000 => ("ldff1", true, false),
        0xa400_e000 if index < 16 => ("ld", false, true),
        0xa400_c000 => ("ld", true, true),
        0xe400_e000 if index < 16 => ("st1", false, false),
        0xe400_4000 => ("st1", true, false),
        0xe400_e000 => ("st", false, true),
        0xe400_6000 => ("st", true, true),
        _ => return None,
    };
    if register_index && index == 31 && mnemonic != "ldff1" {
        return None;
    }

    let store = word & (1 << 30) != 0;
    let memory = ((word >> 23) & 3) as usize;
    let size_field = ((word >> 21) & 3) as usize;
    let (memory, lane, sign, count) = if grouped {
        // This encoding has a register-count field in place of lane width.
        // Count one is the non-temporal form.
        (memory, memory, "", size_field + 1)
    } else {
        if store && size_field < memory {
            return None;
        }
        let (memory, lane, sign) = load_sizes(memory, size_field);
        (memory, lane, sign, 1)
    };
    let mnemonic = if grouped && count == 1 {
        format!("{mnemonic}nt1")
    } else if grouped {
        format!("{mnemonic}{count}")
    } else {
        mnemonic.to_owned()
    };
    let base = scalar_base(word);
    let address = if register_index {
        register_address(&base, index, memory)
    } else {
        immediate_address(&base, signed_index(index) * count as i32, ", mul vl")
    };
    let predicate = (word >> 10) & 7;
    let elements = vector_list(word & 31, count, LANES[lane]);
    let memory = MEMORY_WIDTHS[memory];
    let zeroing = if store { "" } else { "/z" };
    Some(format!(
        "{mnemonic}{sign}{memory} {{ {elements} }}, p{predicate}{zeroing}, [{address}]"
    ))
}

fn replicate_load(word: u32) -> Option<String> {
    let memory = ((word >> 23) & 3) as usize;
    let (mnemonic, memory, lane, sign, address) = if word & 0xfe40_8000 == 0x8440_8000 {
        // LD1R uses an unsigned six-bit offset in memory-element units.
        let (memory, lane, sign) = load_sizes(memory, ((word >> 13) & 3) as usize);
        let displacement = (((word >> 16) & 63) as i32) << memory;
        let address = immediate_address(&scalar_base(word), displacement, "");
        ("ld1r", memory, lane, sign, address)
    } else {
        let (mnemonic, block_bytes) = match (word >> 21) & 3 {
            0 => ("ld1rq", 16),
            1 => ("ld1ro", 32), // FEAT_F64MM
            _ => return None,
        };
        let index = (word >> 16) & 31;
        let address = match word & 0xfe00_e000 {
            0xa400_2000 if index < 16 => {
                immediate_address(&scalar_base(word), signed_index(index) * block_bytes, "")
            }
            0xa400_0000 if index != 31 => register_address(&scalar_base(word), index, memory),
            _ => return None,
        };
        (mnemonic, memory, memory, "", address)
    };
    let vector = word & 31;
    let predicate = (word >> 10) & 7;
    let memory = MEMORY_WIDTHS[memory];
    let lane = LANES[lane];
    Some(format!(
        "{mnemonic}{sign}{memory} {{ z{vector}.{lane} }}, p{predicate}/z, [{address}]"
    ))
}

fn whole_register_transfer(word: u32) -> Option<String> {
    let mnemonic = match word & 0xffc0_a000 {
        0x8580_0000 => "ldr",
        0xe580_0000 => "str",
        _ => return None,
    };
    let register = word & 31;
    let bank = if word & (1 << 14) == 0 {
        if register >= 16 {
            return None;
        }
        'p'
    } else {
        'z'
    };
    let encoded = (((word >> 16) & 63) << 3) | ((word >> 10) & 7);
    let offset = (encoded as i32 ^ 256) - 256;
    let address = immediate_address(&scalar_base(word), offset, ", mul vl");
    Some(format!("{mnemonic} {bank}{register}, [{address}]"))
}

fn vector_base(word: u32, lane: char) -> String {
    let base = (word >> 5) & 31;
    format!("z{base}.{lane}")
}

fn vector_immediate_address(word: u32, lane: char, size: usize) -> String {
    let offset = (((word >> 16) & 31) << size) as i32;
    immediate_address(&vector_base(word, lane), offset, "")
}

fn index_extension(signed: bool) -> &'static str {
    if signed { "sxtw" } else { "uxtw" }
}

fn scalar_vector_address(word: u32, lane: char, extension: Option<&str>, shift: usize) -> String {
    let base = scalar_base(word);
    let index = (word >> 16) & 31;
    match (extension, shift) {
        (None, 0) => format!("{base}, z{index}.{lane}"),
        (Some(extension), 0) => format!("{base}, z{index}.{lane}, {extension}"),
        (extension, _) => format!(
            "{base}, z{index}.{lane}, {} #{shift}",
            extension.unwrap_or("lsl")
        ),
    }
}

fn load_sizes(memory: usize, lane: usize) -> (usize, usize, &'static str) {
    if lane >= memory {
        (memory, lane, "")
    } else {
        (3 - memory, 3 - lane, "s")
    }
}

pub(super) fn scalar_base(word: u32) -> String {
    let base = (word >> 5) & 31;
    if base == 31 {
        "sp".into()
    } else {
        format!("x{base}")
    }
}

pub(super) fn signed_index(index: u32) -> i32 {
    ((index & 15) as i32 ^ 8) - 8
}

pub(super) fn register_address(base: &str, index: u32, shift: usize) -> String {
    if index == 31 {
        base.into() // The caller validated whether this form allows XZR.
    } else if shift == 0 {
        format!("{base}, x{index}")
    } else {
        format!("{base}, x{index}, lsl #{shift}")
    }
}

pub(super) fn immediate_address(base: &str, displacement: i32, unit: &str) -> String {
    if displacement == 0 {
        base.into()
    } else {
        format!("{base}, #{displacement}{unit}")
    }
}

pub(super) fn vector_list(first: u32, count: usize, lane: char) -> String {
    let last = first + count as u32 - 1;
    if count > 2 && last < 32 {
        return format!("z{first}.{lane} - z{last}.{lane}");
    }
    let mut list = format!("z{first}.{lane}");
    for register in first + 1..=last {
        let _ = write!(list, ", z{}.{lane}", register % 32);
    }
    list
}

#[cfg(test)]
mod tests {
    use super::{contiguous_transfer, gather, replicate_load};

    #[test]
    fn gather_and_vector_base_scatter_do_not_alias_scalar_transfers() {
        // Checked with LLVM objdump 23.1.6.
        for word in [
            0x8440_0000, // LD1SB gathering via vector index
            0xe400_2000, // STNT1B with vector base
        ] {
            assert_eq!(contiguous_transfer(word), None, "{word:08X}");
            assert_eq!(replicate_load(word), None, "{word:08X}");
        }
    }

    #[test]
    fn prefetch_and_sve2_non_temporal_forms_do_not_alias_gather_scatter() {
        for word in [
            0x8420_0000, // PRFB with packed vector index
            0x8460_4000, // PRFW with signed packed vector index
            0xc460_c000, // PRFW with 64-bit vector index
            0xe400_2000, // STNT1B with vector base
        ] {
            assert_eq!(gather::decode(word), None, "{word:08X}");
        }
    }
}
