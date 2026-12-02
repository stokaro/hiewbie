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
    if let Some(mnemonic) = match word & 0xff20_fc00 {
        0x0420_0000 => Some("add"),
        0x0420_0400 => Some("sub"),
        _ => None,
    } {
        return Some(format!(
            "{mnemonic} z{destination}.{element}, z{first}.{element}, z{second}.{element}"
        ));
    }
    if let Some(mnemonic) = match word & 0xffa7_fc00 {
        0x4520_4000 => Some("sqxtnb"),
        0x4520_4400 => Some("sqxtnt"),
        0x4520_4800 => Some("uqxtnb"),
        0x4520_4c00 => Some("uqxtnt"),
        0x4520_5000 => Some("sqxtunb"),
        0x4520_5400 => Some("sqxtunt"),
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
    sve2_bitwise(word, destination, first, second, element)
        .or_else(|| predicated_binary(word, destination, first, element))
        .or_else(|| predicated_multiply_add(word, destination, first, second, element))
        .or_else(|| super::a64_crypto::decode_sve(word))
        .or_else(|| super::a64_sve2_integer::decode(word))
        .or_else(|| super::a64_sve_indexed::decode(word))
        .or_else(|| super::a64_sve_memory::decode(word))
        .or_else(|| super::a64_sve_permute::decode(word))
        .or_else(|| super::a64_sve_predicate::decode(word))
        .or_else(|| super::a64_sme::decode(word))
}

const ELEMENTS: [char; 4] = ['b', 'h', 's', 'd'];

fn sve2_bitwise(
    word: u32,
    destination: u32,
    first: u32,
    second: u32,
    element: char,
) -> Option<String> {
    if let Some(mnemonic) = match word & 0xffe0_fc00 {
        0x0420_3800 => Some("eor3"),
        0x0460_3800 => Some("bcax"),
        0x0420_3c00 => Some("bsl"),
        0x0460_3c00 => Some("bsl1n"),
        0x04a0_3c00 => Some("bsl2n"),
        0x04e0_3c00 => Some("nbsl"),
        _ => None,
    } {
        return Some(format!(
            "{mnemonic} z{destination}.d, z{destination}.d, z{second}.d, z{first}.d"
        ));
    }

    let opcode = word & 0xff20_fc00;
    if opcode == 0x0420_3400 {
        // The high set bit of tszh:tszl:imm3 selects the element width.
        let encoded = ((word >> 17) & 0x60) | second;
        if encoded < 8 {
            return None;
        }
        let size = encoded.ilog2();
        let element = ELEMENTS[(size - 3) as usize];
        let rotation = (2 << size) - encoded;
        return Some(format!(
            "xar z{destination}.{element}, z{destination}.{element}, z{first}.{element}, #{rotation}"
        ));
    }

    let (mnemonic, destination_element, source_element) = match opcode {
        0x4500_9000 => ("eorbt", element, element),
        0x4500_9400 => ("eortb", element, element),
        0x4500_b000 => ("bext", element, element),
        0x4500_b400 => ("bdep", element, element),
        0x4500_b800 => ("bgrp", element, element),
        0x4500_6800 | 0x4500_6c00 => {
            let mnemonic = if opcode == 0x4500_6800 {
                "pmullb"
            } else {
                "pmullt"
            };
            let (wide, narrow) = match element {
                'b' => ('q', 'd'),
                'h' => ('h', 'b'),
                'd' => ('d', 's'),
                _ => return None,
            };
            (mnemonic, wide, narrow)
        }
        _ => return None,
    };
    Some(format!(
        "{mnemonic} z{destination}.{destination_element}, z{first}.{source_element}, z{second}.{source_element}"
    ))
}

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

pub(super) fn scalar(width: char, register: u32) -> String {
    if register == 31 {
        format!("{width}zr")
    } else {
        format!("{width}{register}")
    }
}
