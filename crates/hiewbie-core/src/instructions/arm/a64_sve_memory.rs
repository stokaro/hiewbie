//! Contiguous and replicated scalable-vector memory instructions.
//! Encodings and operand semantics are from Arm DDI 0602 (2025-03).

mod gather;

use std::fmt::Write as _;

const LANES: [char; 4] = ['b', 'h', 's', 'd'];
const MEMORY_WIDTHS: [char; 4] = ['b', 'h', 'w', 'd'];

pub(super) fn decode(word: u32) -> Option<String> {
    contiguous_transfer(word)
        .or_else(|| replicate_load(word))
        .or_else(|| gather::decode(word))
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

fn load_sizes(memory: usize, lane: usize) -> (usize, usize, &'static str) {
    if lane >= memory {
        (memory, lane, "")
    } else {
        (3 - memory, 3 - lane, "s")
    }
}

fn scalar_base(word: u32) -> String {
    let base = (word >> 5) & 31;
    if base == 31 {
        "sp".into()
    } else {
        format!("x{base}")
    }
}

fn signed_index(index: u32) -> i32 {
    ((index & 15) as i32 ^ 8) - 8
}

fn register_address(base: &str, index: u32, shift: usize) -> String {
    if index == 31 {
        base.into() // LDFF1 uses XZR for its base-only form.
    } else if shift == 0 {
        format!("{base}, x{index}")
    } else {
        format!("{base}, x{index}, lsl #{shift}")
    }
}

fn immediate_address(base: &str, displacement: i32, unit: &str) -> String {
    if displacement == 0 {
        base.into()
    } else {
        format!("{base}, #{displacement}{unit}")
    }
}

fn vector_list(first: u32, count: usize, lane: char) -> String {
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
