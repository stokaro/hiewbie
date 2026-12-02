//! Advanced SIMD arrangements and supplementary floating-point instructions.

pub(super) fn problem(word: u32) -> Option<&'static str> {
    let size = (word >> 22) & 3;
    let q = word & (1 << 30) != 0;
    let unsigned = word & (1 << 29) != 0;
    if word & 0x9f80_0400 == 0x0f00_0400 {
        return vector_immediate_problem(word, q, unsigned);
    }
    let invalid = if word & 0x9f20_0400 == 0x0e20_0400 {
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

fn fp_arrangement(q: bool, double: bool) -> Option<&'static str> {
    match (q, double) {
        (false, false) => Some("2s"),
        (true, false) => Some("4s"),
        (true, true) => Some("2d"),
        (false, true) => None,
    }
}
