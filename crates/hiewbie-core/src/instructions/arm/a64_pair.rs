//! AArch64 pair addressing and unprivileged loads and stores.

use super::{
    a64_extensions::scalar, a64_ordered_memory::overlap_note, a64_sve_memory::scalar_base,
};

pub(super) fn decode_unprivileged(word: u32, render: bool) -> Option<String> {
    if word & 0xfa00_0000 != 0xe800_0000 {
        return None;
    }
    if !render {
        return Some(String::new());
    }

    let mode = (word >> 23) & 3;
    let load = word & (1 << 22) != 0;
    let vector = word & (1 << 26) != 0;
    let rt = word & 31;
    let rt2 = (word >> 10) & 31;
    let rn = (word >> 5) & 31;
    let mnemonic = match (mode, load) {
        (0, false) => "sttnp",
        (0, true) => "ldtnp",
        (_, false) => "sttp",
        (_, true) => "ldtp",
    };
    let writeback_overlap = !vector && mode & 1 != 0 && rn != 31 && (rn == rt || rn == rt2);
    let note = overlap_note(writeback_overlap || load && rt == rt2);
    let (first, second, scale) = if vector {
        (format!("q{rt}"), format!("q{rt2}"), 16)
    } else {
        (scalar('x', rt), scalar('x', rt2), 8)
    };
    let address = pair_address(word, scale);
    Some(format!("{mnemonic} {first}, {second}, {address}{note}"))
}

pub(super) fn pair_address(word: u32, scale: i32) -> String {
    let base = scalar_base(word);
    let offset = ((((word >> 15) & 127) as i32 ^ 64) - 64) * scale;
    let sign = if offset < 0 { "-" } else { "" };
    let displacement = offset.unsigned_abs();
    match (word >> 23) & 3 {
        1 => format!("[{base}], #{sign}{displacement:#x}"),
        3 => format!("[{base}, #{sign}{displacement:#x}]!"),
        _ if displacement == 0 => format!("[{base}]"),
        _ => format!("[{base}, #{sign}{displacement:#x}]"),
    }
}
