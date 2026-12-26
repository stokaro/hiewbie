//! Advanced SIMD arrangements and supplementary floating-point instructions.

pub(super) fn problem(word: u32) -> Option<&'static str> {
    if word & 0xffe0_8400 == 0x0e00_0400 {
        // Q=0 and op=0 select the narrow vector copy space. INS from a
        // general register requires Q=1. DUP from a vector element has no
        // one-lane 64-bit destination.
        let operation = (word >> 11) & 15;
        if operation == 3 || (operation == 0 && (word >> 16) & 15 == 8) {
            return Some("reserved AArch64 Advanced SIMD copy width");
        }
    }
    // The copy space has zeros in bits 23 to 21. With bit 22 the same places
    // belong to FP16 instructions, which have zero in bit 14.
    if word & 0x9f20_8400 == 0x0e00_0400
        && (word >> 22) & 3 != 0
        && (word & (1 << 22) == 0 || word & (1 << 14) != 0)
    {
        return Some("unallocated AArch64 Advanced SIMD copy");
    }
    let size = (word >> 22) & 3;
    let q = word & (1 << 30) != 0;
    let unsigned = word & (1 << 29) != 0;
    if word & 0x9f80_0400 == 0x0f00_0400 {
        return vector_immediate_problem(word, q, unsigned);
    }
    let invalid = if word & 0x9f00_0400 == 0x0f00_0000 {
        vector_indexed_problem(word, size, q, unsigned)
    } else if word & 0xdf00_0400 == 0x5f00_0000 {
        scalar_indexed_problem(word, size, unsigned)
    } else if word & 0x9f20_fc00 == 0x0e00_9400 {
        size != 2 // SDOT and UDOT add bytes to S elements.
    } else if word & 0xbf20_e400 == 0x2e00_c400 || word & 0xbf20_ec00 == 0x2e00_e400 {
        size == 0 // FCMLA and FCADD have no byte elements.
    } else if word & 0xff7f_0c00 == 0x5e70_0800 || word & 0xbf7f_0c00 == 0x0e70_0800 {
        // FP16 pairwise and across lanes have a fixed zero in bit 22. The other
        // operations in this place are the integer ones, such as SADDLV.
        matches!((word >> 12) & 15, 12 | 13 | 15)
    } else if word & 0x9f20_0c00 == 0x0e20_0000 {
        // SQDMLAL, SQDMLSL, and SQDMULL widen H or S elements.
        !unsigned && matches!((word >> 12) & 15, 9 | 11 | 13) && !matches!(size, 1 | 2)
    } else if word & 0x9f20_0400 == 0x0e20_0400 {
        vector_three_same_problem((word >> 11) & 31, size, q, unsigned)
    } else if word & 0xdf20_0400 == 0x5e20_0400 {
        match (word >> 11) & 31 {
            6..=8 | 10 | 16 | 17 => size != 3,
            22 => !matches!(size, 1 | 2),
            _ => false,
        }
    } else if word & 0x9f3e_0c00 == 0x0e20_0800 {
        match ((word >> 12) & 31, unsigned) {
            (0, true) => size >= 2,
            (12..=15, _) => size < 2,
            (22, true) => size != 1,
            (28, _) => size == 3,
            (30 | 31, _) => size == 1 && !q,
            _ => false,
        }
    } else if word & 0xdf3e_0c00 == 0x5e20_0800 {
        match ((word >> 12) & 31, unsigned) {
            (8 | 9 | 11, _) | (10, false) => size != 3,
            _ => false,
        }
    } else {
        false
    };
    invalid.then_some("reserved AArch64 Advanced SIMD arrangement")
}

fn vector_indexed_problem(word: u32, size: u32, q: bool, unsigned: bool) -> bool {
    match (unsigned, (word >> 12) & 15, size) {
        // FCMLA selects a complex pair. L is fixed for FP32, and the
        // 64-bit FP16 form has space for only the two lower pairs.
        (true, 1 | 3 | 5 | 7, 0 | 3) => true,
        (true, 1 | 3 | 5 | 7, 1) => !q && word & (1 << 11) != 0,
        (true, 1 | 3 | 5 | 7, 2) => !q || word & (1 << 21) != 0,
        // FMLAL2/FMLSL2 require size=10. Some of the other size selectors
        // in this space belong to FP8 FMLALL, with unrelated operand fields.
        (true, 8 | 12, 3) => true,
        // Indexed FP64 FMULX requires two D elements.
        (true, 9, 3) => !q || word & (1 << 21) != 0,
        _ => false,
    }
}

fn scalar_indexed_problem(word: u32, size: u32, unsigned: bool) -> bool {
    match (unsigned, (word >> 12) & 15) {
        (false, 3 | 7 | 11..=13) | (true, 13 | 15) => !matches!(size, 1 | 2),
        (false, 15) => true,
        _ => false,
    }
}

fn vector_immediate_problem(word: u32, q: bool, op: bool) -> Option<&'static str> {
    let immh = (word >> 19) & 15;
    if immh == 0 {
        let cmode = (word >> 12) & 15;
        let o2 = word & (1 << 11) != 0;
        // This bit is allocated only for FP16 FMOV. FP64 FMOV needs two lanes.
        let invalid = o2 && (op || cmode != 15) || !q && op && cmode == 15;
        return invalid.then_some("reserved AArch64 Advanced SIMD modified immediate");
    }

    let opcode = (word >> 11) & 31;
    // SSHLL and USHLL can widen B, H, or S elements, using either source half.
    (opcode == 20 && immh >= 8).then_some("reserved AArch64 Advanced SIMD widening shift size")
}

fn vector_three_same_problem(operation: u32, size: u32, q: bool, unsigned: bool) -> bool {
    match operation {
        0 | 2 | 4 | 12..=15 | 18 | 20 | 21 => size == 3,
        19 if unsigned => size != 0, // PMUL uses bytes.
        19 => size == 3,
        22 => !matches!(size, 1 | 2), // SQDMULH and SQRDMULH use H or S.
        1 | 5..=11 | 16 | 17 | 23 => size == 3 && !q,
        24..=31 if !q && size & 1 != 0 => {
            // These floating-point forms require two lanes for D elements.
            match operation {
                24 | 26 | 27 | 30 => true,
                25 => !unsigned,
                28 => unsigned || size == 1,
                29 => unsigned,
                31 => !unsigned || size == 1,
                _ => false,
            }
        }
        _ => false,
    }
}

pub(super) fn decode(word: u32, render: bool) -> Option<String> {
    if word & 0x9f00_0400 == 0x0f00_0000 {
        return decode_indexed(word, render);
    }
    let q = word & (1 << 30) != 0;
    let rd = word & 31;
    let rn = (word >> 5) & 31;
    let double = word & (1 << 22) != 0;
    if word & 0xbfff_fc00 == 0x0ea1_6800 {
        let (mnemonic, destination) = if q {
            ("bfcvtn2", "8h")
        } else {
            ("bfcvtn", "4h")
        };
        return Some(if render {
            format!("{mnemonic} v{rd}.{destination}, v{rn}.4s")
        } else {
            String::new()
        });
    }
    if word & 0xbfbf_ec00 == 0x2e21_e800 {
        let mnemonic = if word & (1 << 12) != 0 {
            "frint64x"
        } else {
            "frint32x"
        };
        let lanes = fp_arrangement(q, double)?;
        return Some(if render {
            format!("{mnemonic} v{rd}.{lanes}, v{rn}.{lanes}")
        } else {
            String::new()
        });
    }

    let lanes = if word & 0x9fa0_fc00 == 0x0ea0_dc00 {
        fp_arrangement(q, double)?
    } else if word & 0x9fe0_fc00 == 0x0ec0_1c00 {
        if q { "8h" } else { "4h" }
    } else {
        return None;
    };
    Some(if render {
        let mnemonic = if word & (1 << 29) == 0 {
            "famax"
        } else {
            "famin"
        };
        let rm = (word >> 16) & 31;
        format!("{mnemonic} v{rd}.{lanes}, v{rn}.{lanes}, v{rm}.{lanes}")
    } else {
        String::new()
    })
}

enum IndexedElement {
    Byte,
    Halfword,
    BytePair,
    HalfwordPair,
    ByteQuad,
}

fn decode_indexed(word: u32, render: bool) -> Option<String> {
    use IndexedElement::{Byte, BytePair, ByteQuad, Halfword, HalfwordPair};

    let q = word & (1 << 30) != 0;
    let unsigned = word & (1 << 29) != 0;
    let size = (word >> 22) & 3;
    let operation = (word >> 12) & 15;
    let (singles, halves, same_lanes_halves, bytes) = if q {
        ("4s", "8h", "4h", "16b")
    } else {
        ("2s", "4h", "2h", "8b")
    };
    let (mnemonic, destination, input, element) = match (unsigned, size, operation) {
        (false, 0, 0) => ("fdot", singles, bytes, ByteQuad),
        (false, 1, 0) => ("fdot", halves, bytes, BytePair),
        (false, 1, 9) => ("fdot", singles, halves, HalfwordPair),
        (false, 0, 15) => ("sudot", singles, bytes, ByteQuad),
        (false, 1, 15) => ("bfdot", singles, halves, HalfwordPair),
        (false, 2, 15) => ("usdot", singles, bytes, ByteQuad),
        (false, 3, 15) => (if q { "bfmlalt" } else { "bfmlalb" }, "4s", "8h", Halfword),
        (false, 2, 0) => ("fmlal", singles, same_lanes_halves, Halfword),
        (false, 2, 4) => ("fmlsl", singles, same_lanes_halves, Halfword),
        (true, 2, 8) => ("fmlal2", singles, same_lanes_halves, Halfword),
        (true, 2, 12) => ("fmlsl2", singles, same_lanes_halves, Halfword),
        (false, 3, 0) => (if q { "fmlalt" } else { "fmlalb" }, "8h", "16b", Byte),
        (true, 0 | 1, 8) => {
            let mnemonic = match (q, size) {
                (false, 0) => "fmlallbb",
                (false, _) => "fmlallbt",
                (true, 0) => "fmlalltb",
                (true, _) => "fmlalltt",
            };
            (mnemonic, "4s", "16b", Byte)
        }
        _ => return None,
    };
    if !render {
        return Some(String::new());
    }
    let rd = word & 31;
    let rn = (word >> 5) & 31;
    let rm = (word >> 16) & 15;
    let m = (word >> 20) & 1;
    let lane = ((word >> 11) & 1) << 2 | ((word >> 20) & 3);
    // Bits M and Rm[3] can extend the lane instead of the register number.
    let (rm, lane, suffix) = match element {
        Byte => (rm & 7, (lane << 1) | (rm >> 3), "b"),
        Halfword => (rm, lane, "h"),
        BytePair => (rm, lane, "2b"),
        HalfwordPair => (m << 4 | rm, lane >> 1, "2h"),
        ByteQuad => (m << 4 | rm, lane >> 1, "4b"),
    };
    Some(format!(
        "{mnemonic} v{rd}.{destination}, v{rn}.{input}, v{rm}.{suffix}[{lane}]"
    ))
}

fn fp_arrangement(q: bool, double: bool) -> Option<&'static str> {
    match (q, double) {
        (false, false) => Some("2s"),
        (true, false) => Some("4s"),
        (true, true) => Some("2d"),
        (false, true) => None,
    }
}
