//! The instructions of the F type.

use hiewbie_decoder_guest::Kind;

use super::integer::plain;
use super::{Known, Row, name, signed};

/// The status field of the FPSR.
const STATUS: [&str; 4] = [".s0", ".s1", ".s2", ".s3"];

pub(super) fn decode(row: &mut Row<'_>) -> Known {
    let slot = row.slot;
    let status = name(&STATUS, slot.field(34, 2))?;
    match slot.opcode() {
        0x0 | 0x1 if slot.bit(33) => {
            let mnemonic = match (slot.bit(37), slot.bit(36)) {
                (false, false) => "frcpa",
                (false, true) => "frsqrta",
                (true, false) => "fprcpa",
                (true, true) => "fprsqrta",
            };
            row.start(&[mnemonic, status]);
            row.f(slot.r1());
            row.p(slot.p2());
            row.from();
            if !slot.bit(36) {
                row.f(slot.r2());
            }
            row.f(slot.r3());
        }
        0x0 => return miscellaneous(row, status),
        0x1 => return parallel(row, status),
        0x4 => {
            let relation = match (slot.bit(33), slot.bit(36)) {
                (false, false) => ".eq",
                (false, true) => ".lt",
                (true, false) => ".le",
                (true, true) => ".unord",
            };
            let unconditional = if slot.bit(12) { ".unc" } else { "" };
            row.start(&["fcmp", relation, unconditional, status]);
            row.p(slot.p1());
            row.p(slot.p2());
            row.from();
            row.f(slot.r2());
            row.f(slot.r3());
        }
        0x5 => {
            row.start(&["fclass.m", if slot.bit(12) { ".unc" } else { "" }]);
            row.p(slot.p1());
            row.p(slot.p2());
            row.from();
            row.f(slot.r2());
            row.hex(slot.field(20, 7) << 2 | slot.field(33, 2));
        }
        0x8..=0xd => arithmetic(row, status),
        0xe => return fixed(row),
        _ => return None,
    }
    Some(())
}

/// Multiply and add, with the short forms for a factor of 1 and an addend
/// of 0.
fn arithmetic(row: &mut Row<'_>, status: &str) {
    let slot = row.slot;
    let single = slot.bit(36);
    let double = slot.bit(37);
    let parallel = single && double;
    let kind = (slot.opcode() - 8) >> 1;
    let (f2, f3, f4) = (slot.r2(), slot.r3(), slot.field(27, 7));
    let (one, zero) = (f4 == 1, f2 == 0);
    let short = match (kind, one, zero) {
        (0, true, true) if !parallel => Some("norm"),
        (0, _, true) => Some("mpy"),
        (0, true, _) if !parallel => Some("add"),
        (1, true, _) if !parallel => Some("sub"),
        (2, _, true) => Some("nmpy"),
        _ => None,
    };
    let full = match kind {
        0 => "ma",
        1 => "ms",
        _ => "nma",
    };
    let precision = match (single, double) {
        (true, false) => ".s",
        (false, true) => ".d",
        _ => "",
    };
    row.start(&[
        if parallel { "fp" } else { "f" },
        short.unwrap_or(full),
        precision,
        status,
    ]);
    row.f(slot.r1());
    row.from();
    row.f(f3);
    if !matches!(short, Some("norm" | "add" | "sub")) {
        row.f(f4);
    }
    if !matches!(short, Some("norm" | "mpy" | "nmpy")) {
        row.f(f2);
    }
}

fn fixed(row: &mut Row<'_>) -> Known {
    let slot = row.slot;
    let mut addend = true;
    if slot.bit(36) {
        let part = name(&[".l", "", ".hu", ".h"], slot.field(34, 2))?;
        addend = slot.r2() != 0;
        row.start(&[if addend { "xma" } else { "xmpy" }, part]);
    } else {
        row.start(&["fselect"]);
    }
    row.f(slot.r1());
    row.from();
    row.f(slot.r3());
    row.f(slot.field(27, 7));
    if addend {
        row.f(slot.r2());
    }
    Some(())
}

const EXTREMES: [&str; 4] = ["min", "max", "amin", "amax"];
const CONVERSIONS: [&str; 4] = [".fx", ".fxu", ".fx.trunc", ".fxu.trunc"];

/// The operands `f1=f2,f3`.
fn three(row: &mut Row<'_>) {
    let slot = row.slot;
    row.f(slot.r1());
    row.from();
    row.f(slot.r2());
    row.f(slot.r3());
}

/// A merge of a sign, with the short forms that move, negate or clear it.
fn merge(row: &mut Row<'_>, prefix: &str) -> Known {
    let slot = row.slot;
    let kind = slot.field(27, 6) - 0x10;
    let (same, positive) = (slot.r2() == slot.r3(), slot.r2() == 0);
    let short = match (kind, same, positive) {
        (0, true, _) if prefix == "f" => "",
        (1, true, _) => "neg",
        (0, _, true) => "abs",
        (1, _, true) => "negabs",
        _ => {
            row.start(&[prefix, "merge", name(&[".s", ".ns", ".se"], kind)?]);
            three(row);
            return Some(());
        }
    };
    if short.is_empty() {
        row.start(&["mov"]);
    } else {
        row.start(&[prefix, short]);
    }
    row.f(slot.r1());
    row.from();
    row.f(slot.r3());
    Some(())
}

fn convert(row: &mut Row<'_>, prefix: &str, status: &str) -> Known {
    let slot = row.slot;
    let kind = name(&CONVERSIONS, slot.field(27, 2))?;
    row.start(&[prefix, "cvt", kind, status]);
    row.f(slot.r1());
    row.from();
    row.f(slot.r2());
    Some(())
}

fn miscellaneous(row: &mut Row<'_>, status: &str) -> Known {
    let slot = row.slot;
    let kind = slot.field(27, 6);
    match kind {
        0x00 => plain(row, &["break.f"], slot.immediate21()),
        0x01 => plain(
            row,
            &[if slot.bit(26) { "hint.f" } else { "nop.f" }],
            slot.immediate21(),
        ),
        0x04 => {
            row.start(&["fsetc", status]);
            row.hex(slot.r2());
            row.hex(slot.r3());
        }
        0x05 => row.start(&["fclrf", status]),
        0x08 => {
            row.start(&["fchkf", status]);
            row.branch(Kind::Branch, signed(slot.immediate21(), 21) << 4);
        }
        0x10..=0x12 => return merge(row, "f"),
        0x14..=0x17 => {
            row.start(&["f", name(&EXTREMES, kind - 0x14)?, status]);
            three(row);
        }
        0x18..=0x1b => return convert(row, "f", status),
        0x1c => {
            row.start(&["fcvt.xf"]);
            row.f(slot.r1());
            row.from();
            row.f(slot.r2());
        }
        0x28..=0x3d => {
            const LOGIC: [&str; 22] = [
                "fpack", "", "", "", "fand", "fandcm", "for", "fxor", "", "", "", "", "fswap",
                "fswap.nl", "fswap.nr", "", "", "fmix.lr", "fmix.r", "fmix.l", "fsxt.r", "fsxt.l",
            ];
            row.start(&[name(&LOGIC, kind - 0x28)?]);
            three(row);
        }
        _ => return None,
    }
    Some(())
}

fn parallel(row: &mut Row<'_>, status: &str) -> Known {
    let slot = row.slot;
    let kind = slot.field(27, 6);
    match kind {
        0x10..=0x12 => return merge(row, "fp"),
        0x14..=0x17 => row.start(&["fp", name(&EXTREMES, kind - 0x14)?, status]),
        0x18..=0x1b => return convert(row, "fp", status),
        0x30..=0x37 => {
            const RELATIONS: [&str; 8] = [
                ".eq", ".lt", ".le", ".unord", ".neq", ".nlt", ".nle", ".ord",
            ];
            row.start(&["fpcmp", name(&RELATIONS, kind - 0x30)?, status]);
        }
        _ => return None,
    }
    three(row);
    Some(())
}
