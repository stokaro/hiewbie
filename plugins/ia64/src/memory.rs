//! The instructions of the M type.

use hiewbie_decoder_guest::Kind;

use super::integer::{application, arithmetic, check_distance, immediate8, plain};
use super::{Known, Row, Slot, name, signed};

/// Control registers with a name.
const fn control(number: u64) -> Option<&'static str> {
    Some(match number {
        0 => "dcr",
        1 => "itm",
        2 => "iva",
        8 => "pta",
        16 => "ipsr",
        17 => "isr",
        19 => "iip",
        20 => "ifa",
        21 => "itir",
        22 => "iipa",
        23 => "ifs",
        24 => "iim",
        25 => "iha",
        26 => "iib0",
        27 => "iib1",
        64 => "lid",
        65 => "ivr",
        66 => "tpr",
        67 => "eoi",
        68 => "irr0",
        69 => "irr1",
        70 => "irr2",
        71 => "irr3",
        72 => "itv",
        73 => "pmv",
        74 => "cmcv",
        80 => "lrr0",
        81 => "lrr1",
        _ => return None,
    })
}

pub(super) fn decode(row: &mut Row<'_>) -> Known {
    match row.slot.opcode() {
        0x0 => control_or_check(row),
        0x1 => system(row),
        0x4..=0x7 => access(row),
        _ => arithmetic(row),
    }
}

/// How the address register changes after an access.
#[derive(Clone, Copy, Eq, PartialEq)]
enum Update {
    No,
    Register,
    Immediate,
}

/// The locality of a load. A form without an update has one more bit.
fn load_hint(slot: Slot, update: Update) -> &'static str {
    hint(["", ".nt1", ".d2", ".nta"], slot, update, 19)
}

fn store_hint(slot: Slot, update: Update) -> &'static str {
    hint(["", ".d1", ".d2", ".nta"], slot, update, 12)
}

fn hint(low: [&'static str; 4], slot: Slot, update: Update, high: u32) -> &'static str {
    let names = if update == Update::No && slot.bit(high) {
        [".d4", ".d5", ".d6", ".d7"]
    } else {
        low
    };
    name(&names, slot.field(28, 2)).unwrap_or_default()
}

/// Major opcodes 4 to 7: loads, stores, semaphores, prefetches and moves
/// between general and floating-point registers.
fn access(row: &mut Row<'_>) -> Known {
    let slot = row.slot;
    let float = slot.opcode() >= 6;
    let update = if slot.opcode() & 1 != 0 {
        Update::Immediate
    } else {
        match (slot.bit(36), slot.bit(27)) {
            (false, false) => Update::No,
            (true, false) => Update::Register,
            (false, true) if float => return pair_or_set(row),
            (false, true) => return semaphore(row),
            (true, true) if float => return pair(row, true),
            (true, true) => return None,
        }
    };
    let (kind, size) = (slot.field(32, 4), slot.field(30, 2));
    match kind {
        0xb if float => prefetch(row, update),
        0xc..=0xe => store(row, update, float),
        _ => load(row, update, float),
    }
    .filter(|()| kind != 0xe || size == 3)
}

/// The change of the address in a load or a prefetch.
fn step(row: &mut Row<'_>, update: Update) {
    let slot = row.slot;
    match update {
        Update::No => {}
        Update::Register => row.r(slot.r2()),
        Update::Immediate => row.decimal(signed(
            slot.field(36, 1) << 8 | slot.field(27, 1) << 7 | slot.field(13, 7),
            9,
        )),
    }
}

/// How a load takes part in speculation and ordering, by the upper bits of
/// `x6`.
const LOADS: [&str; 11] = [
    " ",
    ".s",
    ".a",
    ".sa",
    ".bias",
    ".acq",
    "",
    "",
    ".c.clr",
    ".c.nc",
    ".c.clr.acq",
];

/// The integer and floating-point sizes, by the lower bits of `x6`.
const SIZES: [&str; 4] = ["1", "2", "4", "8"];
const FLOATS: [&str; 4] = ["fe", "f8", "fs", "fd"];

fn load(row: &mut Row<'_>, update: Update, float: bool) -> Known {
    let slot = row.slot;
    let (kind, size) = (slot.field(32, 4), slot.field(30, 2));
    let hint = load_hint(slot, update);
    if kind == 6 {
        if size != 3 {
            return None;
        }
        row.start(&[if float { "ldf.fill" } else { "ld8.fill" }, hint]);
    } else {
        let mode = name(&LOADS, kind)?.trim_end();
        if float && matches!(kind, 4 | 5 | 0xa) {
            return None;
        }
        let size = name(if float { &FLOATS } else { &SIZES }, size)?;
        row.start(&["ld", size, mode, hint]);
    }
    if float {
        row.f(slot.r1());
    } else {
        row.r(slot.r1());
    }
    row.from();
    row.memory(slot.r3());
    step(row, update);
    Some(())
}

fn store(row: &mut Row<'_>, update: Update, float: bool) -> Known {
    let slot = row.slot;
    let kind = slot.field(32, 4);
    // There is no store with an update by a register.
    if update == Update::Register || float && kind == 0xd {
        return None;
    }
    let hint = store_hint(slot, update);
    if kind == 0xe {
        row.start(&[if float { "stf.spill" } else { "st8.spill" }, hint]);
    } else {
        let size = name(if float { &FLOATS } else { &SIZES }, slot.field(30, 2))?;
        row.start(&["st", size, if kind == 0xd { ".rel" } else { "" }, hint]);
    }
    row.memory(slot.r3());
    row.from();
    if float {
        row.f(slot.r2());
    } else {
        row.r(slot.r2());
    }
    if update == Update::Immediate {
        row.decimal(signed(
            slot.field(36, 1) << 8 | slot.field(27, 1) << 7 | slot.field(6, 7),
            9,
        ));
    }
    Some(())
}

fn prefetch(row: &mut Row<'_>, update: Update) -> Known {
    const KINDS: [&str; 4] = ["", ".excl", ".fault", ".fault.excl"];
    const LOCALITY: [&str; 8] = ["", ".nt1", ".nt2", ".nta", ".d4", ".d5", ".d6", ".d7"];
    let slot = row.slot;
    let kind = slot.field(30, 2);
    let locality = LOCALITY
        .get((slot.field(12, 1) << 2 | slot.field(28, 2)) as usize)
        .copied()?;
    // The Specification Update adds a prefetch of several lines.
    let counted = update == Update::No && kind == 0 && slot.bit(19);
    let mode = KINDS.get(kind as usize).copied()?;
    row.start(&["lfetch", if counted { ".count" } else { mode }, locality]);
    row.memory(slot.r3());
    if counted {
        row.decimal(slot.field(6, 6) as i64 + 1);
        row.decimal(signed(slot.field(13, 5), 5) << 6);
    } else {
        step(row, update);
    }
    Some(())
}

fn pair_or_set(row: &mut Row<'_>) -> Known {
    const PARTS: [&str; 4] = [".sig", ".exp", ".s", ".d"];
    let slot = row.slot;
    if slot.field(32, 4) != 7 {
        return pair(row, false);
    }
    row.start(&["setf", name(&PARTS, slot.field(30, 2))?]);
    row.f(slot.r1());
    row.from();
    row.r(slot.r2());
    Some(())
}

fn pair(row: &mut Row<'_>, update: bool) -> Known {
    let slot = row.slot;
    let (kind, size) = (slot.field(32, 4), slot.field(30, 2));
    if matches!(kind, 4 | 5 | 0xa) {
        return None;
    }
    let mode = name(&LOADS, kind)?.trim_end();
    let size_name = name(&["", "p8", "ps", "pd"], size)?;
    let hint = load_hint(slot, Update::Immediate);
    row.start(&["ldf", size_name, mode, hint]);
    row.f(slot.r1());
    row.f(slot.r2());
    row.from();
    row.memory(slot.r3());
    if update {
        row.decimal(if size == 2 { 8 } else { 16 });
    }
    Some(())
}

fn semaphore(row: &mut Row<'_>) -> Known {
    const PARTS: [&str; 4] = [".sig", ".exp", ".s", ".d"];
    let slot = row.slot;
    let kind = slot.field(30, 6);
    let size = name(&SIZES, kind & 3)?;
    let hint = load_hint(slot, Update::Immediate);
    let order = if kind & 4 == 0 { ".acq" } else { ".rel" };
    match kind {
        0x00..=0x07 | 0x20 | 0x24 => {
            let wide = kind >= 0x20;
            let (mnemonic, size) = if wide {
                ("cmp8xchg", "16")
            } else {
                ("cmpxchg", size)
            };
            row.start(&[mnemonic, size, order, hint]);
            row.r(slot.r1());
            row.from();
            row.memory(slot.r3());
            row.r(slot.r2());
            if wide {
                row.named("ar.csd");
            }
            row.named("ar.ccv");
        }
        0x08..=0x0b => {
            row.start(&["xchg", size, hint]);
            row.r(slot.r1());
            row.from();
            row.memory(slot.r3());
            row.r(slot.r2());
        }
        0x12 | 0x13 | 0x16 | 0x17 => {
            row.start(&["fetchadd", size, order, hint]);
            row.r(slot.r1());
            row.from();
            row.memory(slot.r3());
            let step = match slot.field(13, 2) {
                3 => 1,
                power => 1 << (4 - power),
            };
            row.decimal(if slot.bit(15) { -step } else { step });
        }
        0x1c..=0x1f => {
            row.start(&["getf", name(&PARTS, kind & 3)?]);
            row.r(slot.r1());
            row.from();
            row.f(slot.r2());
        }
        0x28 | 0x2c => {
            let order = if kind == 0x2c { ".acq" } else { "" };
            row.start(&["ld16", order, load_hint(slot, Update::No)]);
            row.r(slot.r1());
            row.named("ar.csd");
            row.from();
            row.memory(slot.r3());
        }
        0x30 | 0x34 => {
            let order = if kind == 0x34 { ".rel" } else { "" };
            row.start(&["st16", order, store_hint(slot, Update::No)]);
            row.memory(slot.r3());
            row.from();
            row.r(slot.r2());
            row.named("ar.csd");
        }
        _ => return None,
    }
    Some(())
}

/// Major opcode 0.
fn control_or_check(row: &mut Row<'_>) -> Known {
    let slot = row.slot;
    match slot.field(33, 3) {
        0 => {}
        group @ 4..=7 => {
            row.start(&["chk.a", if group & 1 == 0 { ".nc" } else { ".clr" }]);
            if group < 6 {
                row.r(slot.r1());
            } else {
                row.f(slot.r1());
            }
            row.branch(Kind::Branch, slot.distance());
            return Some(());
        }
        _ => return None,
    }
    match (slot.field(27, 4), slot.field(31, 2)) {
        (0x0, 0) => plain(row, &["break.m"], slot.immediate21()),
        (0x1, 0) if !slot.bit(26) => plain(row, &["nop.m"], slot.immediate21()),
        (0x1, 0) => match slot.field(10, 2) {
            0 => {
                let value = slot.field(36, 1) << 18 | slot.field(12, 14) << 4 | slot.field(6, 4);
                plain(row, &["hint.m"], value);
            }
            1 => {
                row.start(&["mov"]);
                row.register("dahr", slot.field(23, 3));
                row.from();
                let value = slot.field(36, 1) << 15 | slot.field(12, 11) << 4 | slot.field(6, 4);
                row.decimal(value as i64);
            }
            _ => return None,
        },
        (0x2 | 0x3, 1) => {
            row.start(&["invala.e"]);
            if slot.bit(27) {
                row.f(slot.r1());
            } else {
                row.r(slot.r1());
            }
        }
        (group @ 0x4..=0x7, high) => {
            const MASKS: [&str; 4] = ["sum", "rum", "ssm", "rsm"];
            let value = slot.field(36, 1) << 23 | high << 21 | slot.field(6, 21);
            plain(row, &[name(&MASKS, group - 4)?], value);
        }
        (0x8, 2) => {
            row.start(&["mov.m"]);
            row.special("ar", application(slot.r3()), slot.r3());
            row.from();
            row.decimal(immediate8(slot));
        }
        (group, high) => {
            let mnemonic = match (group, high) {
                (0x0, 1) => "invala",
                (0x0, 2) => "fwb",
                (0x0, 3) => "srlz.d",
                (0x1, 3) => "srlz.i",
                (0x2, 2) => "mf",
                (0x3, 2) => "mf.a",
                (0x3, 3) => "sync.i",
                (0xa, 0) if slot.predicate() == 0 => "loadrs",
                (0xc, 0) if slot.predicate() == 0 => "flushrs",
                _ => return None,
            };
            row.start(&[mnemonic]);
        }
    }
    Some(())
}

/// Major opcode 1.
fn system(row: &mut Row<'_>) -> Known {
    /// The arrays of registers, by the lower bits of `x6`.
    const ARRAYS: [&str; 8] = ["rr", "dbr", "ibr", "pkr", "pmc", "pmd", "", "cpuid"];
    let slot = row.slot;
    match slot.field(33, 3) {
        0 => {}
        group @ (1 | 3) => {
            row.start(&[if group == 1 { "chk.s.m" } else { "chk.s" }]);
            if group == 1 {
                row.r(slot.r2());
            } else {
                row.f(slot.r2());
            }
            row.branch(Kind::Branch, check_distance(slot));
            return Some(());
        }
        6 => {
            let (frame, locals, rotating) = (slot.r2(), slot.field(20, 7), slot.field(27, 4) << 3);
            if frame > 96 || locals > frame || rotating > frame {
                return None;
            }
            row.start(&["alloc"]);
            row.r(slot.r1());
            row.from();
            row.named("ar.pfs");
            row.decimal(frame as i64);
            row.decimal(locals as i64);
            row.decimal(rotating as i64);
            return Some(());
        }
        _ => return None,
    }
    let kind = slot.field(27, 6);
    let low = kind & 0xf;
    match kind {
        0x00..=0x05 => {
            row.start(&["mov"]);
            row.indirect(name(&ARRAYS, low)?, slot.r3());
            row.from();
            row.r(slot.r2());
        }
        0x0e | 0x0f => {
            let data = kind == 0x0e;
            row.start(&[if data { "itr.d" } else { "itr.i" }]);
            row.indirect(if data { "dtr" } else { "itr" }, slot.r3());
            row.from();
            row.r(slot.r2());
        }
        0x09..=0x0d => {
            row.start(&[name(
                &["ptc.l", "ptc.g", "ptc.ga", "ptr.d", "ptr.i"],
                kind - 9,
            )?]);
            row.r(slot.r3());
            row.r(slot.r2());
        }
        0x10..=0x17 | 0x20 => {
            let array = if kind == 0x20 {
                "dahr"
            } else {
                name(&ARRAYS, low)?
            };
            row.start(&["mov"]);
            row.r(slot.r1());
            row.from();
            row.indirect(array, slot.r3());
        }
        0x18 | 0x19 | 0x38 | 0x39 => {
            row.start(&[if low == 8 { "probe.r" } else { "probe.w" }]);
            row.r(slot.r1());
            row.from();
            row.r(slot.r3());
            if kind < 0x20 {
                row.decimal(slot.field(13, 2) as i64);
            } else {
                row.r(slot.r2());
            }
        }
        0x1a | 0x1b | 0x1e | 0x1f => {
            row.start(&[name(&["thash", "ttag", "", "", "tpa", "tak"], kind - 0x1a)?]);
            row.r(slot.r1());
            row.from();
            row.r(slot.r3());
        }
        0x21 | 0x25 => {
            row.start(&["mov"]);
            row.r(slot.r1());
            row.from();
            row.named(if kind == 0x21 { "psr.um" } else { "psr" });
        }
        0x29 | 0x2d => {
            row.start(&["mov"]);
            row.named(if kind == 0x29 { "psr.um" } else { "psr.l" });
            row.from();
            row.r(slot.r2());
        }
        0x22 => {
            row.start(&["mov.m"]);
            row.r(slot.r1());
            row.from();
            row.special("ar", application(slot.r3()), slot.r3());
        }
        0x2a => {
            row.start(&["mov.m"]);
            row.special("ar", application(slot.r3()), slot.r3());
            row.from();
            row.r(slot.r2());
        }
        0x24 => {
            row.start(&["mov"]);
            row.r(slot.r1());
            row.from();
            row.special("cr", control(slot.r3()), slot.r3());
        }
        0x2c => {
            row.start(&["mov"]);
            row.special("cr", control(slot.r3()), slot.r3());
            row.from();
            row.r(slot.r2());
        }
        0x2e | 0x2f => {
            row.start(&[if kind == 0x2e { "itc.d" } else { "itc.i" }]);
            row.r(slot.r2());
        }
        0x30 | 0x34 => {
            row.start(&[match (kind, slot.bit(36)) {
                (0x30, false) => "fc",
                (0x30, true) => "fc.i",
                _ => "ptc.e",
            }]);
            row.r(slot.r3());
        }
        0x31..=0x33 => {
            row.start(&[name(
                &["probe.rw.fault", "probe.r.fault", "probe.w.fault"],
                kind - 0x31,
            )?]);
            row.r(slot.r3());
            row.decimal(slot.field(13, 2) as i64);
        }
        _ => return None,
    }
    Some(())
}
