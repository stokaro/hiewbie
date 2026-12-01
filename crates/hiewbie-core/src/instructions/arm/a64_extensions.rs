//! Independently decoded A64 forms absent from the current yaxpeax adapter.
//! The finite scope and independent LLVM inputs are in aarch64-decode-coverage.md.

pub(super) fn decode(word: u32) -> Option<String> {
    let alias = match word {
        0xd503_241f => "bti",
        0xd503_245f => "bti c",
        0xd503_249f => "bti j",
        0xd503_24df => "bti jc",
        0xd503_477f => "smstart",
        0xd503_437f => "smstart sm",
        0xd503_457f => "smstart za",
        0xd503_467f => "smstop",
        0xd503_427f => "smstop sm",
        0xd503_447f => "smstop za",
        _ => "",
    };
    if !alias.is_empty() {
        return Some(alias.into());
    }

    let destination = word & 31;
    let first = (word >> 5) & 31;
    let second = (word >> 16) & 31;
    let element = ELEMENTS[((word >> 22) & 3) as usize];
    if word & 0xff3f_fc10 == 0x2518_e000 {
        let pattern = (word >> 5) & 31;
        let predicate = destination & 15;
        return Some(match pattern {
            31 => format!("ptrue p{predicate}.{element}"),
            29 => format!("ptrue p{predicate}.{element}, mul4"),
            30 => format!("ptrue p{predicate}.{element}, mul3"),
            0 => format!("ptrue p{predicate}.{element}, pow2"),
            1..=13 => {
                const LANES: [u16; 13] = [1, 2, 3, 4, 5, 6, 7, 8, 16, 32, 64, 128, 256];
                format!(
                    "ptrue p{predicate}.{element}, vl{}",
                    LANES[pattern as usize - 1]
                )
            }
            _ => format!("ptrue p{predicate}.{element}, #{pattern}"),
        });
    }
    if let Some(mnemonic) = match word & 0xff20_ec10 {
        0x2520_0400 => Some("whilelt"),
        0x2520_0c00 => Some("whilelo"),
        _ => None,
    } {
        let width = if word & (1 << 12) == 0 { 'w' } else { 'x' };
        let predicate = destination & 15;
        return Some(format!(
            "{mnemonic} p{predicate}.{element}, {}, {}",
            scalar(width, first),
            scalar(width, second)
        ));
    }
    if let Some(mnemonic) = match word & 0xff20_fc00 {
        0x0420_0000 => Some("add"),
        0x0420_0400 => Some("sub"),
        _ => None,
    } {
        return Some(format!(
            "{mnemonic} z{destination}.{element}, z{first}.{element}, z{second}.{element}"
        ));
    }
    if word & 0xffe0_fc00 == 0x0420_3800 {
        return Some(format!(
            "eor3 z{destination}.d, z{destination}.d, z{second}.d, z{first}.d"
        ));
    }
    if let Some(mnemonic) = match word & 0xffa7_fc00 {
        0x4520_4000 => Some("sqxtnb"),
        0x4520_4400 => Some("sqxtnt"),
        _ => None,
    } {
        let size = match word & 0x0058_0000 {
            0x0008_0000 => 0,
            0x0010_0000 => 1,
            0x0040_0000 => 2,
            _ => return None,
        };
        return Some(format!(
            "{mnemonic} z{destination}.{}, z{first}.{}",
            ELEMENTS[size],
            ELEMENTS[size + 1]
        ));
    }
    predicated_binary(word, destination, first, element)
        .or_else(|| predicated_multiply_add(word, destination, first, second, element))
        .or_else(|| contiguous_transfer(word, destination, first))
}

const ELEMENTS: [char; 4] = ['b', 'h', 's', 'd'];

fn predicated_binary(word: u32, destination: u32, source: u32, element: char) -> Option<String> {
    let opcode = word & 0xff3f_e000;
    if (matches!(opcode, 0x0414_0000..=0x0417_0000) && matches!(element, 'b' | 'h'))
        || (opcode >> 24 == 0x65 && element == 'b')
    {
        return None;
    }
    let mnemonic = match opcode {
        0x0400_0000 => "add",
        0x0401_0000 => "sub",
        0x0403_0000 => "subr",
        0x0408_0000 => "smax",
        0x0409_0000 => "umax",
        0x040a_0000 => "smin",
        0x040b_0000 => "umin",
        0x040c_0000 => "sabd",
        0x040d_0000 => "uabd",
        0x0410_0000 => "mul",
        0x0412_0000 => "smulh",
        0x0413_0000 => "umulh",
        0x0414_0000 => "sdiv",
        0x0415_0000 => "udiv",
        0x0416_0000 => "sdivr",
        0x0417_0000 => "udivr",
        0x0418_0000 => "orr",
        0x0419_0000 => "eor",
        0x041a_0000 => "and",
        0x041b_0000 => "bic",
        0x6500_8000 => "fadd",
        0x6501_8000 => "fsub",
        0x6502_8000 => "fmul",
        0x6503_8000 => "fsubr",
        0x6504_8000 => "fmaxnm",
        0x6505_8000 => "fminnm",
        0x6506_8000 => "fmax",
        0x6507_8000 => "fmin",
        0x6508_8000 => "fabd",
        0x6509_8000 => "fscale",
        0x650a_8000 => "fmulx",
        0x650c_8000 => "fdivr",
        0x650d_8000 => "fdiv",
        _ => return None,
    };
    let predicate = (word >> 10) & 7;
    // The destination is also the first source for these merging forms.
    Some(format!(
        "{mnemonic} z{destination}.{element}, p{predicate}/m, z{destination}.{element}, z{source}.{element}"
    ))
}

fn predicated_multiply_add(
    word: u32,
    destination: u32,
    first: u32,
    second: u32,
    element: char,
) -> Option<String> {
    let (mnemonic, left, right) = match word & 0xff20_e000 {
        0x0400_4000 => ("mla", first, second),
        0x0400_6000 => ("mls", first, second),
        0x0400_c000 => ("mad", second, first),
        0x0400_e000 => ("msb", second, first),
        _ if element == 'b' => return None,
        0x6520_0000 => ("fmla", first, second),
        0x6520_2000 => ("fmls", first, second),
        0x6520_4000 => ("fnmla", first, second),
        0x6520_6000 => ("fnmls", first, second),
        0x6520_8000 => ("fmad", first, second),
        0x6520_a000 => ("fmsb", first, second),
        0x6520_c000 => ("fnmad", first, second),
        0x6520_e000 => ("fnmsb", first, second),
        _ => return None,
    };
    let predicate = (word >> 10) & 7;
    Some(format!(
        "{mnemonic} z{destination}.{element}, p{predicate}/m, z{left}.{element}, z{right}.{element}"
    ))
}

fn scalar(width: char, register: u32) -> String {
    if register == 31 {
        format!("{width}zr")
    } else {
        format!("{width}{register}")
    }
}

// Single-vector contiguous SVE transfers. See Arm DDI 0602 (2025-03).
// The opcode selects the address form. Loads and stores share the unsigned
// dtype layout, and the remaining load types reverse both size fields.
fn contiguous_transfer(word: u32, vector: u32, base: u32) -> Option<String> {
    let index = (word >> 16) & 31;
    let (mnemonic, register_index, non_temporal) = match word & 0xfe00_e000 {
        0xa400_a000 if index < 16 => ("ld1", false, false),
        0xa400_a000 => ("ldnf1", false, false),
        0xa400_4000 => ("ld1", true, false),
        0xa400_6000 => ("ldff1", true, false),
        0xa400_e000 if index < 16 => ("ldnt1", false, true),
        0xa400_c000 => ("ldnt1", true, true),
        0xe400_e000 if index < 16 => ("st1", false, false),
        0xe400_4000 => ("st1", true, false),
        0xe400_e000 => ("stnt1", false, true),
        0xe400_6000 => ("stnt1", true, true),
        _ => return None,
    };
    if register_index && index == 31 && mnemonic != "ldff1" {
        return None;
    }

    let store = word & (1 << 30) != 0;
    let memory = ((word >> 23) & 3) as usize;
    let lane = ((word >> 21) & 3) as usize;
    let (memory, lane, sign) = if non_temporal {
        // Adjacent encodings with other low dtype bits include LD2 and ST2.
        if lane != 0 {
            return None;
        }
        (memory, memory, "")
    } else if lane >= memory {
        (memory, lane, "")
    } else if store {
        return None;
    } else {
        (3 - memory, 3 - lane, "s")
    };
    let base = if base == 31 {
        "sp".into()
    } else {
        scalar('x', base)
    };
    let address = if register_index {
        if index == 31 {
            base // LDFF1 uses XZR for its base-only form.
        } else if memory == 0 {
            format!("{base}, x{index}")
        } else {
            format!("{base}, x{index}, lsl #{memory}")
        }
    } else {
        let displacement = ((index & 15) as i32 ^ 8) - 8;
        if displacement == 0 {
            base
        } else {
            format!("{base}, #{displacement}, mul vl")
        }
    };
    let predicate = (word >> 10) & 7;
    let element = ELEMENTS[lane];
    let memory = ['b', 'h', 'w', 'd'][memory];
    let zeroing = if store { "" } else { "/z" };
    Some(format!(
        "{mnemonic}{sign}{memory} {{ z{vector}.{element} }}, p{predicate}{zeroing}, [{address}]"
    ))
}

#[cfg(test)]
mod tests {
    use super::contiguous_transfer;

    #[test]
    fn other_sve_memory_families_do_not_alias_single_vector_contiguous_transfers() {
        // Adjacent instructions checked with LLVM objdump 23.1.6.
        for word in [
            0xa420_e000, // LD2B immediate
            0xa43e_c000, // LD2B scalar index
            0xe430_e000, // ST2B immediate
            0xa400_2000, // LD1RQB
            0xe400_2000, // STNT1B vector base
            0x8440_0000, // LD1SB gather
        ] {
            assert_eq!(contiguous_transfer(word, 0, 0), None, "{word:08X}");
        }
    }
}
