//! Arm DDI0602 2025-03 Memory Copy and Memory Set encodings.

use super::{a64_extensions::scalar, a64_ordered_memory::overlap_note};

const COPY_SUFFIXES: [&str; 16] = [
    "", "wt", "rt", "t", "wn", "wtwn", "rtwn", "twn", "rn", "wtrn", "rtrn", "trn", "n", "wtn",
    "rtn", "tn",
];
const SET_SUFFIXES: [&str; 4] = ["", "t", "n", "tn"];

pub(super) fn decode(word: u32, render: bool) -> Option<Result<String, &'static str>> {
    if word & 0x3b20_0c00 != 0x1900_0400 {
        return None;
    }
    let phase = ((word >> 22) & 3) as usize;
    let option = ((word >> 12) & 15) as usize;
    let copy = phase != 3;
    if word >> 30 != 0 {
        return Some(Err("unallocated AArch64 MOPS operand size"));
    }
    if !copy && option >= 12 {
        return Some(Err("unallocated AArch64 MOPS set option"));
    }
    if !render {
        return Some(Ok(String::new()));
    }

    let variant = ((word >> 26) & 1) as usize;
    let destination = word & 31;
    let count = (word >> 5) & 31;
    let input = (word >> 16) & 31;
    // The overlap and register 31 rules are execution constraints on allocated
    // instructions. Preserve the encoded register even when execution varies.
    let overlap = overlap_note(input == count || input == destination || count == destination);
    let register_31 = if destination == 31 || count == 31 || copy && input == 31 {
        " ; constrained-unpredictable register 31"
    } else {
        ""
    };
    let destination = scalar('x', destination);
    let count = scalar('x', count);
    let input = scalar('x', input);
    let text = if copy {
        let mnemonic = [["cpyfp", "cpyfm", "cpyfe"], ["cpyp", "cpym", "cpye"]][variant][phase];
        let suffix = COPY_SUFFIXES[option];
        format!("{mnemonic}{suffix} [{destination}]!, [{input}]!, {count}!{overlap}{register_31}")
    } else {
        let mnemonic =
            [["setp", "setm", "sete"], ["setgp", "setgm", "setge"]][variant][option >> 2];
        let suffix = SET_SUFFIXES[option & 3];
        format!("{mnemonic}{suffix} [{destination}]!, {count}!, {input}{overlap}{register_31}")
    };
    Some(Ok(text))
}
