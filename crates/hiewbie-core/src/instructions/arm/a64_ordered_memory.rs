//! Allocated FEAT_LSE128 and FEAT_LRCPC3 forms missing from yaxpeax-arm 0.5.0.

use super::{a64_extensions::scalar, a64_sve_memory::scalar_base};

pub(super) fn decode(word: u32, render: bool) -> Option<Result<String, &'static str>> {
    let rt = word & 31;
    let rn = (word >> 5) & 31;
    let rt2 = (word >> 16) & 31;
    let load = word & (1 << 22) != 0;
    if let Some(mnemonic) = match word & 0xff20_fc00 {
        0x1920_1000 => Some("ldclrp"),
        0x1920_3000 => Some("ldsetp"),
        0x1920_8000 => Some("swpp"),
        _ => None,
    } {
        if rt == 31 || rt2 == 31 {
            return Some(Err("unallocated AArch64 LSE128 data register"));
        }
        let order = ["", "l", "a", "al"][((word >> 22) & 3) as usize];
        return Some(Ok(if render {
            let base = scalar_base(word);
            let note = overlap_note(rt == rt2);
            format!("{mnemonic}{order} x{rt}, x{rt2}, [{base}]{note}")
        } else {
            String::new()
        }));
    }

    let pair = word & 0xbfa0_ec00 == 0x9900_0800;
    if pair || word & 0xbfbf_fc00 == 0x9980_0800 {
        return Some(Ok(if render {
            let wide = word & (1 << 30) != 0;
            let width = if wide { 'x' } else { 'w' };
            let base = scalar_base(word);
            let mut registers = scalar(width, rt);
            if pair {
                registers.push_str(", ");
                registers.push_str(&scalar(width, rt2));
            }
            let writeback = !pair || word & (1 << 12) == 0;
            let base_overlap = rn != 31 && (rn == rt || pair && rn == rt2);
            let note = overlap_note(writeback && base_overlap || pair && load && rt == rt2);
            let amount = 4 << (u8::from(wide) + u8::from(pair));
            let address = match (writeback, load) {
                (false, _) => format!("[{base}]"),
                (true, true) => format!("[{base}], #{amount}"),
                (true, false) => format!("[{base}, #-{amount}]!"),
            };
            let mnemonic = match (pair, load) {
                (true, true) => "ldiapp",
                (true, false) => "stilp",
                (false, true) => "ldapr",
                (false, false) => "stlr",
            };
            format!("{mnemonic} {registers}, {address}{note}")
        } else {
            String::new()
        }));
    }

    if word & 0x3f20_0c00 == 0x1d00_0800 {
        let size = (word >> 30) as usize;
        let quadword = word & (1 << 23) != 0;
        if quadword && size != 0 {
            return Some(Err("unallocated AArch64 RCpc3 SIMD operand size"));
        }
        return Some(Ok(if render {
            let mnemonic = if load { "ldapur" } else { "stlur" };
            let register = if quadword {
                'q'
            } else {
                ['b', 'h', 's', 'd'][size]
            };
            let base = scalar_base(word);
            let offset = (((word >> 12) & 0x1ff) as i32 ^ 0x100) - 0x100;
            if offset == 0 {
                format!("{mnemonic} {register}{rt}, [{base}]")
            } else {
                format!("{mnemonic} {register}{rt}, [{base}, #{offset}]")
            }
        } else {
            String::new()
        }));
    }

    if word & 0xbfbf_fc00 == 0x0d01_8400 {
        return Some(Ok(if render {
            let mnemonic = if load { "ldap1" } else { "stl1" };
            let lane = (word >> 30) & 1;
            let base = scalar_base(word);
            format!("{mnemonic} {{ v{rt}.d }}[{lane}], [{base}]")
        } else {
            String::new()
        }));
    }
    None
}

pub(super) fn overlap_note(overlap: bool) -> &'static str {
    if overlap {
        " ; constrained-unpredictable register overlap"
    } else {
        ""
    }
}
