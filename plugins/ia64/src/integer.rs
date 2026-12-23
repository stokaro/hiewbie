//! The instructions of the A and I types.

use hiewbie_decoder_guest::Kind;

use super::{Known, Row, Slot, name, signed};

/// Application registers with a name.
pub(super) const fn application(number: u64) -> Option<&'static str> {
    Some(match number {
        0 => "k0",
        1 => "k1",
        2 => "k2",
        3 => "k3",
        4 => "k4",
        5 => "k5",
        6 => "k6",
        7 => "k7",
        16 => "rsc",
        17 => "bsp",
        18 => "bspstore",
        19 => "rnat",
        21 => "fcr",
        24 => "eflag",
        25 => "csd",
        26 => "ssd",
        27 => "cflg",
        28 => "fsr",
        29 => "fir",
        30 => "fdr",
        32 => "ccv",
        36 => "unat",
        40 => "fpsr",
        44 => "itc",
        45 => "ruc",
        64 => "pfs",
        65 => "lc",
        66 => "ec",
        _ => return None,
    })
}

/// `s` and `imm7b`.
pub(super) const fn immediate8(slot: Slot) -> i64 {
    signed(slot.field(36, 1) << 7 | slot.field(13, 7), 8)
}

/// Major opcodes 8 to E, which the M and I units share.
pub(super) fn arithmetic(row: &mut Row<'_>) -> Known {
    let slot = row.slot;
    match slot.opcode() {
        0x8 => match slot.field(34, 2) {
            1 => parallel(row),
            _ if slot.bit(33) => None,
            0 => logic(row),
            group => {
                let value = slot.field(36, 1) << 13 | slot.field(27, 6) << 7 | slot.field(13, 7);
                let value = signed(value, 14);
                if group == 2 && value == 0 {
                    row.start(&["mov"]);
                    row.r(slot.r1());
                    row.from();
                } else {
                    row.start(&[if group == 2 { "adds" } else { "addp4" }]);
                    row.r(slot.r1());
                    row.from();
                    row.decimal(value);
                }
                row.r(slot.r3());
                Some(())
            }
        },
        0x9 => {
            let value = slot.field(36, 1) << 21
                | slot.field(22, 5) << 16
                | slot.field(27, 9) << 7
                | slot.field(13, 7);
            let base = slot.field(20, 2);
            row.start(&[if base == 0 { "mov" } else { "addl" }]);
            row.r(slot.r1());
            row.from();
            row.decimal(signed(value, 22));
            if base != 0 {
                row.r(base);
            }
            Some(())
        }
        0xc..=0xe => compare(row),
        _ => None,
    }
}

fn logic(row: &mut Row<'_>) -> Known {
    const LOGIC: [&str; 4] = ["and", "andcm", "or", "xor"];
    let slot = row.slot;
    let low = slot.field(27, 2);
    let group = slot.field(29, 4);
    let (mnemonic, one) = match (group, low) {
        (0, 0) => ("add", false),
        (0, 1) => ("add", true),
        (1, 0) => ("sub", true),
        (1, 1) => ("sub", false),
        (2, 0) => ("addp4", false),
        (3, _) => (name(&LOGIC, low)?, false),
        (4 | 6, _) => (if group == 4 { "shladd" } else { "shladdp4" }, false),
        (9, 1) => ("sub", false),
        (0xb, _) => (name(&LOGIC, low)?, false),
        _ => return None,
    };
    row.start(&[mnemonic]);
    row.r(slot.r1());
    row.from();
    if group < 8 {
        row.r(slot.r2());
    } else {
        row.decimal(immediate8(slot));
    }
    if group == 4 || group == 6 {
        row.decimal(low as i64 + 1);
    }
    row.r(slot.r3());
    if one {
        row.decimal(1);
    }
    Some(())
}

/// The size of the elements: `za` in bit 36 and `zb` in bit 33.
const fn size(slot: Slot) -> u64 {
    slot.field(36, 1) << 1 | slot.field(33, 1)
}

fn parallel(row: &mut Row<'_>) -> Known {
    const SIZES: [&str; 3] = ["1", "2", "4"];
    let slot = row.slot;
    let size = size(slot);
    let digit = name(&SIZES, size)?;
    let low = slot.field(27, 2);
    let group = slot.field(29, 4);
    if matches!(group, 4 | 6) {
        // A count of 4 is reserved.
        if size != 1 || low == 3 {
            return None;
        }
        row.start(&[if group == 4 { "pshladd2" } else { "pshradd2" }]);
        row.r(slot.r1());
        row.from();
        row.r(slot.r2());
        row.decimal(low as i64 + 1);
        row.r(slot.r3());
        return Some(());
    }
    let (operation, suffix) = match (group, low) {
        (0 | 1, _) => (
            if group == 0 { "padd" } else { "psub" },
            ["", ".sss", ".uuu", ".uus"]
                .get(low as usize)
                .copied()
                .filter(|_| size < 2 || low == 0)?,
        ),
        (2, 2) if size < 2 => ("pavg", ""),
        (2, 3) if size < 2 => ("pavg", ".raz"),
        (3, 2) if size < 2 => ("pavgsub", ""),
        (9, 0) => ("pcmp", ".eq"),
        (9, 1) => ("pcmp", ".gt"),
        _ => return None,
    };
    row.start(&[operation, digit, suffix]);
    three(row);
    Some(())
}

/// The operands `r1=r2,r3`.
fn three(row: &mut Row<'_>) {
    let slot = row.slot;
    row.r(slot.r1());
    row.from();
    row.r(slot.r2());
    row.r(slot.r3());
}

/// The two predicates that a compare or test sets.
fn predicates(row: &mut Row<'_>) {
    let slot = row.slot;
    row.p(slot.p1());
    row.p(slot.p2());
    row.from();
}

/// How the result goes to the predicates, by major opcode.
const TYPES: [&str; 3] = [".and", ".or", ".or.andcm"];

fn compare(row: &mut Row<'_>) -> Known {
    let slot = row.slot;
    let (group, high, ta, c) = (slot.field(34, 2), slot.bit(36), slot.bit(33), slot.bit(12));
    let immediate = group & 2 != 0;
    let kind = slot.opcode() - 0xc;
    let zero = high && !immediate;
    let (relation, suffix) = if zero {
        let relation = match (ta, c) {
            (false, false) => ".gt",
            (false, true) => ".le",
            (true, false) => ".ge",
            (true, true) => ".lt",
        };
        (relation, name(&TYPES, kind)?)
    } else if ta {
        (if c { ".ne" } else { ".eq" }, name(&TYPES, kind)?)
    } else {
        (
            name(&[".lt", ".ltu", ".eq"], kind)?,
            if c { ".unc" } else { "" },
        )
    };
    if zero && slot.r2() != 0 {
        return None;
    }
    let mnemonic = if group & 1 == 0 { "cmp" } else { "cmp4" };
    row.start(&[mnemonic, relation, suffix]);
    predicates(row);
    if immediate {
        row.decimal(immediate8(slot));
    } else {
        row.r(slot.r2());
    }
    row.r(slot.r3());
    Some(())
}

pub(super) fn decode(row: &mut Row<'_>) -> Known {
    match row.slot.opcode() {
        0x0 => miscellaneous(row),
        0x4 => {
            let slot = row.slot;
            row.start(&["dep"]);
            three(row);
            row.decimal(63 - slot.field(31, 6) as i64);
            row.decimal(slot.field(27, 4) as i64 + 1);
            Some(())
        }
        0x5 => shift(row),
        0x7 => multimedia(row),
        _ => arithmetic(row),
    }
}

fn shift(row: &mut Row<'_>) -> Known {
    let slot = row.slot;
    let length = slot.field(27, 6) as i64 + 1;
    match (slot.field(34, 2), slot.bit(33)) {
        (0, _) => test(row),
        (1, false) => {
            let place = slot.field(14, 6) as i64;
            let signed = slot.bit(13);
            // A field up to the last bit is a shift.
            let whole = place + length == 64;
            row.start(&[match (whole, signed) {
                (true, true) => "shr",
                (true, false) => "shr.u",
                (false, true) => "extr",
                (false, false) => "extr.u",
            }]);
            row.r(slot.r1());
            row.from();
            row.r(slot.r3());
            row.decimal(place);
            if !whole {
                row.decimal(length);
            }
            Some(())
        }
        (1, true) => {
            let place = 63 - slot.field(20, 6) as i64;
            let immediate = slot.bit(26);
            let whole = !immediate && place + length == 64;
            row.start(&[if whole { "shl" } else { "dep.z" }]);
            row.r(slot.r1());
            row.from();
            if immediate {
                row.decimal(immediate8(slot));
            } else {
                row.r(slot.r2());
            }
            row.decimal(place);
            if !whole {
                row.decimal(length);
            }
            Some(())
        }
        (3, false) => {
            row.start(&["shrp"]);
            three(row);
            row.decimal(length - 1);
            Some(())
        }
        (3, true) => {
            row.start(&["dep"]);
            row.r(slot.r1());
            row.from();
            row.decimal(if slot.bit(36) { -1 } else { 0 });
            row.r(slot.r3());
            row.decimal(63 - slot.field(14, 6) as i64);
            row.decimal(length);
            Some(())
        }
        _ => None,
    }
}

/// Test bit, test NaT and test feature.
fn test(row: &mut Row<'_>) -> Known {
    let slot = row.slot;
    let (tb, ta, c) = (slot.bit(36), slot.bit(33), slot.bit(12));
    let (relation, suffix) = match (tb, ta) {
        (false, false) => (".z", if c { ".unc" } else { "" }),
        _ => (
            if c { ".nz" } else { ".z" },
            match (ta, tb) {
                (false, _) => ".and",
                (true, false) => ".or",
                (true, true) => ".or.andcm",
            },
        ),
    };
    let (mnemonic, feature) = match (slot.bit(13), slot.bit(19)) {
        (false, _) => ("tbit", false),
        (true, false) => ("tnat", false),
        (true, true) if slot.r3() == 0 => ("tf", true),
        _ => return None,
    };
    row.start(&[mnemonic, relation, suffix]);
    predicates(row);
    if feature {
        row.decimal(slot.field(14, 5) as i64 + 32);
    } else {
        row.r(slot.r3());
        if !slot.bit(13) {
            row.decimal(slot.field(14, 6) as i64);
        }
    }
    Some(())
}

fn multimedia(row: &mut Row<'_>) -> Known {
    const SIZES: [&str; 4] = ["1", "2", "4", ""];
    let slot = row.slot;
    if slot.bit(32) {
        return None;
    }
    let size = size(slot);
    let digit = SIZES.get(size as usize).copied()?;
    let (group, b, c) = (slot.field(34, 2), slot.field(28, 2), slot.field(30, 2));
    let shift = if size == 3 { "sh" } else { "psh" };
    match (group, c, b) {
        (0, _, 1 | 3) if size == 1 => {
            row.start(&["pmpyshr2", if b == 1 { ".u" } else { "" }]);
            three(row);
            row.decimal(match c {
                0 => 0,
                1 => 7,
                2 => 15,
                _ => 16,
            });
        }
        (0, 3, 1 | 3) if size == 2 => {
            row.start(&[if b == 1 { "mpy4" } else { "mpyshl4" }]);
            three(row);
        }
        (0, 0, 0 | 2) if size != 0 => {
            row.start(&[shift, "r", digit, if b == 0 { ".u" } else { "" }]);
            row.r(slot.r1());
            row.from();
            row.r(slot.r3());
            row.r(slot.r2());
        }
        (0, 1, 0) if size != 0 => {
            row.start(&[shift, "l", digit]);
            three(row);
        }
        (1, 0, 1 | 3) if matches!(size, 1 | 2) => {
            row.start(&["pshr", digit, if b == 1 { ".u" } else { "" }]);
            row.r(slot.r1());
            row.from();
            row.r(slot.r3());
            row.decimal(slot.field(14, 5) as i64);
        }
        (1, 2 | 3, 1) if size == 1 => {
            if slot.r2() != 0 {
                return None;
            }
            row.start(&[if c == 2 { "popcnt" } else { "clz" }]);
            row.r(slot.r1());
            row.from();
            row.r(slot.r3());
        }
        (3, 1, 1) if matches!(size, 1 | 2) => {
            row.start(&["pshl", digit]);
            row.r(slot.r1());
            row.from();
            row.r(slot.r2());
            row.decimal(31 - slot.field(20, 5) as i64);
        }
        (3, 2, 2) if size < 2 => {
            let kind = slot.field(20, if size == 0 { 4 } else { 8 });
            let word = match kind {
                _ if size == 1 => None,
                0x0 => Some("@brcst"),
                0x8 => Some("@mix"),
                0x9 => Some("@shuf"),
                0xa => Some("@alt"),
                0xb => Some("@rev"),
                _ => return None,
            };
            row.start(&["mux", digit]);
            row.r(slot.r1());
            row.from();
            row.r(slot.r2());
            match word {
                Some(word) => row.word(word),
                None => row.hex(kind),
            }
        }
        (2, _, _) => {
            let parts: [&str; 3] = match (c, b, size) {
                (0, 0, 1) => ["pack", digit, ".uss"],
                (0, 2, 1 | 2) => ["pack", digit, ".sss"],
                (1, 0, 0..=2) => ["unpack", digit, ".h"],
                (1, 2, 0..=2) => ["unpack", digit, ".l"],
                (2, 0, 0..=2) => ["mix", digit, ".r"],
                (2, 2, 0..=2) => ["mix", digit, ".l"],
                (0, 1, 0) => ["pmin1", ".u", ""],
                (1, 1, 0) => ["pmax1", ".u", ""],
                (2, 3, 0) => ["psad1", "", ""],
                (0, 3, 1) => ["pmin2", "", ""],
                (1, 3, 1) => ["pmax2", "", ""],
                (3, 1, 1) => ["pmpy2", ".r", ""],
                (3, 3, 1) => ["pmpy2", ".l", ""],
                _ => return None,
            };
            row.start(&parts);
            three(row);
        }
        _ => return None,
    }
    Some(())
}

/// The immediate of a break, nop or hint.
pub(super) fn plain(row: &mut Row<'_>, mnemonic: &[&str], value: u64) {
    row.start(mnemonic);
    row.hex(value);
}

fn miscellaneous(row: &mut Row<'_>) -> Known {
    let slot = row.slot;
    match slot.field(33, 3) {
        0 => {}
        1 => {
            row.start(&["chk.s.i"]);
            row.r(slot.r2());
            row.branch(Kind::Branch, check_distance(slot));
            return Some(());
        }
        2 => {
            row.start(&["mov"]);
            row.named("pr.rot");
            row.from();
            let value = slot.field(36, 1) << 43 | slot.field(6, 27) << 16;
            row.hex(signed(value, 44) as u64);
            return Some(());
        }
        3 => {
            row.start(&["mov"]);
            row.named("pr");
            row.from();
            row.r(slot.r2());
            let value = slot.field(36, 1) << 16 | slot.field(24, 8) << 8 | slot.field(6, 7) << 1;
            row.hex(signed(value, 17) as u64);
            return Some(());
        }
        7 => return move_to_branch(row),
        _ => return None,
    }
    let kind = slot.field(27, 6);
    match kind {
        0x00 => plain(row, &["break.i"], slot.immediate21()),
        0x01 => plain(
            row,
            &[if slot.bit(26) { "hint.i" } else { "nop.i" }],
            slot.immediate21(),
        ),
        0x0a | 0x2a => {
            row.start(&["mov.i"]);
            row.special("ar", application(slot.r3()), slot.r3());
            row.from();
            if kind == 0x0a {
                row.decimal(immediate8(slot));
            } else {
                row.r(slot.r2());
            }
        }
        0x10..=0x1d => {
            const EXTEND: [&str; 14] = [
                "zxt1", "zxt2", "zxt4", "", "sxt1", "sxt2", "sxt4", "", "czx1.l", "czx2.l", "", "",
                "czx1.r", "czx2.r",
            ];
            row.start(&[name(&EXTEND, kind - 0x10)?]);
            row.r(slot.r1());
            row.from();
            row.r(slot.r3());
        }
        0x30 | 0x33 => {
            row.start(&["mov"]);
            row.r(slot.r1());
            row.from();
            row.named(if kind == 0x30 { "ip" } else { "pr" });
        }
        0x31 => {
            row.start(&["mov"]);
            row.r(slot.r1());
            row.from();
            row.b(slot.field(13, 3));
        }
        0x32 => {
            row.start(&["mov.i"]);
            row.r(slot.r1());
            row.from();
            row.special("ar", application(slot.r3()), slot.r3());
        }
        _ => return None,
    }
    Some(())
}

/// `s`, `imm13c` and `imm7a`, the distance of the checks.
pub(super) const fn check_distance(slot: Slot) -> i64 {
    signed(
        slot.field(36, 1) << 20 | slot.field(20, 13) << 7 | slot.field(6, 7),
        21,
    ) << 4
}

/// The branch trace of a prediction, from the Specification Update.
pub(super) const TRACE: [&str; 8] = [
    "", ".dc.nt", ".tk.dc", ".tk.tk", ".tk.nt", ".nt.dc", ".nt.tk", ".nt.nt",
];

fn move_to_branch(row: &mut Row<'_>) -> Known {
    let slot = row.slot;
    let whether = match slot.field(20, 2) {
        0 => ".sptk",
        1 => "",
        2 => ".dptk",
        _ => return None,
    };
    let mark = |bit: u32, text: &'static str| if slot.bit(bit) { text } else { "" };
    let trace = TRACE.get(slot.field(9, 3) as usize).copied()?;
    let distance = signed(slot.field(24, 9), 9) << 4;
    let hints = [
        mark(22, ".ret"),
        whether,
        mark(12, ".many"),
        trace,
        mark(23, ".imp"),
    ];
    let [ret, whether, many, trace, important] = hints;
    row.start(&["mov", ret, whether, many, trace, important]);
    row.b(slot.field(6, 3));
    row.from();
    row.r(slot.r2());
    // Without a hint the place of the branch says nothing.
    if distance != 0 || hints != [""; 5] {
        row.address(distance);
    }
    Some(())
}
