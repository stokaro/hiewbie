//! The instructions of the B and L+X types.

use hiewbie_decoder_guest::Kind;

use super::integer::{TRACE, plain};
use super::{Known, Row, Slot, name, signed};

const WHETHER: [&str; 4] = [".sptk", ".spnt", ".dptk", ".dpnt"];

/// `.few` or `.many`, how much code to fetch at the target.
fn sequential(slot: Slot) -> &'static str {
    if slot.bit(12) { ".many" } else { ".few" }
}

/// Whether the processor may drop its record of the branch.
fn clear(slot: Slot) -> &'static str {
    if slot.bit(35) { ".clr" } else { "" }
}

/// `br.cond` and its long form. Without a predicate and with the usual hint
/// the text is only `br`, as in GNU objdump.
fn conditional(row: &mut Row<'_>, short: &str) -> Kind {
    let slot = row.slot;
    let whether = slot.field(33, 2);
    let always = slot.predicate() == 0;
    if always && whether == 0 {
        row.start(&[short, sequential(slot), clear(slot)]);
    } else {
        let whether = name(&WHETHER, whether).unwrap_or_default();
        row.start(&[short, ".cond", whether, sequential(slot), clear(slot)]);
    }
    if always { Kind::Jump } else { Kind::Branch }
}

fn call(row: &mut Row<'_>, mnemonic: &str) {
    let slot = row.slot;
    let whether = name(&WHETHER, slot.field(33, 2)).unwrap_or_default();
    row.start(&[mnemonic, whether, sequential(slot), clear(slot)]);
    row.b(slot.field(6, 3));
    row.from();
}

pub(super) fn decode(row: &mut Row<'_>) -> Known {
    let slot = row.slot;
    let kind = slot.field(6, 3);
    match slot.opcode() {
        0x0 => indirect(row),
        0x1 => {
            // The hint has three bits here, and the lowest one is set.
            if !slot.bit(32) {
                return None;
            }
            call(row, "br.call");
            row.b(slot.field(13, 3));
            Some(())
        }
        0x2 => match slot.field(27, 6) {
            0x00 => {
                plain(row, &["nop.b"], slot.immediate21());
                Some(())
            }
            0x01 => {
                plain(row, &["hint.b"], slot.immediate21());
                Some(())
            }
            kind @ (0x10 | 0x11) => {
                let whether = name(&[".sptk", "", ".dptk", ""], slot.field(3, 2))?;
                predict(row, if kind == 0x10 { "" } else { ".ret" }, whether)?;
                row.b(slot.field(13, 3));
                row.address(place(slot));
                Some(())
            }
            _ => None,
        },
        0x4 => {
            let target = match kind {
                0 => conditional(row, "br"),
                _ => {
                    const LOOPS: [&str; 8] =
                        ["", "", ".wexit", ".wtop", "", ".cloop", ".cexit", ".ctop"];
                    let mnemonic = name(&LOOPS, kind)?;
                    // The counted branches have no predicate.
                    if kind >= 5 && slot.predicate() != 0 {
                        return None;
                    }
                    let whether = name(&WHETHER, slot.field(33, 2))?;
                    row.start(&["br", mnemonic, whether, sequential(slot), clear(slot)]);
                    Kind::Branch
                }
            };
            row.branch(target, slot.distance());
            Some(())
        }
        0x5 => {
            call(row, "br.call");
            row.branch(Kind::Call, slot.distance());
            Some(())
        }
        0x7 => {
            let whether = name(&[".sptk", ".loop", ".dptk", ".exit"], slot.field(3, 2))?;
            predict(row, "", whether)?;
            row.address(slot.distance());
            row.address(place(slot));
            Some(())
        }
        _ => None,
    }
}

/// The place of the branch in a prediction: `t2e` and `timm7a` in bundles.
fn place(slot: Slot) -> i64 {
    signed(slot.field(33, 2) << 7 | slot.field(6, 7), 9) << 4
}

/// A prediction has hints where other instructions have the predicate.
fn predict(row: &mut Row<'_>, kind: &str, whether: &str) -> Known {
    let slot = row.slot;
    let trace = TRACE.get(slot.field(0, 3) as usize).copied()?;
    let many = if slot.bit(5) { ".many" } else { "" };
    let important = if slot.bit(35) { ".imp" } else { "" };
    row.slot = Slot(slot.0 & !0x3f);
    row.start(&["brp", kind, whether, many, trace, important]);
    row.slot = slot;
    Some(())
}

/// Major opcode 0.
fn indirect(row: &mut Row<'_>) -> Known {
    let slot = row.slot;
    let kind = slot.field(27, 6);
    let mnemonic = match (kind, slot.field(6, 3)) {
        (0x00, _) => {
            plain(row, &["break.b"], slot.immediate21());
            return Some(());
        }
        (0x20, 0) => {
            conditional(row, "br");
            row.b(slot.field(13, 3));
            return Some(());
        }
        (0x20, 1) => ".ia",
        (0x21, 4) => ".ret",
        (0x20 | 0x21, _) => return None,
        _ => {
            let mnemonic = match kind {
                0x02 => "cover",
                0x04 => "clrrrb",
                0x05 => "clrrrb.pr",
                0x08 => "rfi",
                0x0c => "bsw.0",
                0x0d => "bsw.1",
                0x10 => "epc",
                0x18 => "vmsw.0",
                0x19 => "vmsw.1",
                _ => return None,
            };
            if slot.predicate() != 0 {
                return None;
            }
            row.start(&[mnemonic]);
            return Some(());
        }
    };
    let whether = name(&WHETHER, slot.field(33, 2))?;
    row.start(&["br", mnemonic, whether, sequential(slot), clear(slot)]);
    row.b(slot.field(13, 3));
    Some(())
}

/// An instruction with the 41 bits of the L slot as a part of its immediate.
pub(super) fn long(row: &mut Row<'_>, extra: u64) -> Known {
    let slot = row.slot;
    match slot.opcode() {
        0x0 => {
            if slot.field(33, 3) != 0 {
                return None;
            }
            let mnemonic = match (slot.field(27, 6), slot.bit(26)) {
                (0x00, _) => "break.x",
                (0x01, false) => "nop.x",
                (0x01, true) => "hint.x",
                _ => return None,
            };
            plain(row, &[mnemonic], extra << 21 | slot.immediate21());
        }
        0x6 => {
            if slot.bit(20) {
                return None;
            }
            row.start(&["movl"]);
            row.r(slot.r1());
            row.from();
            row.hex(
                slot.field(36, 1) << 63
                    | extra << 22
                    | slot.field(21, 1) << 21
                    | slot.field(22, 5) << 16
                    | slot.field(27, 9) << 7
                    | slot.field(13, 7),
            );
        }
        opcode @ (0xc | 0xd) => {
            let distance = (slot.field(36, 1) << 59 | (extra >> 2) << 20 | slot.field(13, 20)) << 4;
            let kind = if opcode == 0xd {
                call(row, "brl.call");
                Kind::Call
            } else if slot.field(6, 3) == 0 {
                conditional(row, "brl")
            } else {
                return None;
            };
            row.branch(kind, distance as i64);
        }
        _ => return None,
    }
    Some(())
}
