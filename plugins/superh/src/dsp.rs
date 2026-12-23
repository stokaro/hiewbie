//! The instructions of the DSP unit in the SH-DSP and the SH3-DSP.

use hiewbie_decoder_guest::{Instruction, Role};

/// The registers of single transfers and results; an empty name is reserved.
const DATA: [&str; 16] = [
    "", "", "", "", "", "a1", "", "a0", "x0", "x1", "y0", "y1", "m0", "a1g", "m1", "a0g",
];

fn register(name: &str, out: &mut Instruction) {
    out.part(Role::Register, |text| text.push(name));
}

fn name(names: &[&'static str], number: u16) -> &'static str {
    names.get(usize::from(number)).copied().unwrap_or_default()
}

/// `@base`, `@base+` or `@base+index`.
fn memory(base: &str, index: &str, mode: u16, out: &mut Instruction) {
    out.push("@");
    register(base, out);
    if mode > 1 {
        out.push("+");
    }
    if mode == 3 {
        register(index, out);
    }
}

/// One 16-bit transfer, or two of them side by side.
pub fn transfer(unit: u16, out: &mut Instruction) {
    match unit >> 10 & 3 {
        0 if unit == 0xf000 => {
            out.start(2, "nopx");
            out.push(" ");
            out.part(Role::Mnemonic, |text| text.push("nopy"));
        }
        0 if double_is_valid(unit) => {
            out.start(2, "");
            double(unit, out);
        }
        1 => single(unit, out),
        _ => out.unknown(2),
    }
}

/// `movs`: one register and any address.
fn single(unit: u16, out: &mut Instruction) {
    let data = name(&DATA, unit >> 4 & 15);
    if data.is_empty() {
        return out.unknown(2);
    }
    let base = name(&["r4", "r5", "r2", "r3"], unit >> 8 & 3);
    out.start(2, if unit & 2 == 0 { "movs.w" } else { "movs.l" });
    out.push(" ");
    let store = unit & 1 != 0;
    if store {
        register(data, out);
        out.push(",");
    }
    match unit >> 2 & 3 {
        0 => {
            out.push("@-");
            register(base, out);
        }
        mode => memory(base, "r8", mode, out),
    }
    if !store {
        out.push(",");
        register(data, out);
    }
}

/// Whether the ten bits of a double transfer are defined: the fields of an
/// idle side are zero.
fn double_is_valid(unit: u16) -> bool {
    (unit & 0x000c != 0 || unit & 0x02a0 == 0) && (unit & 0x0003 != 0 || unit & 0x0150 == 0)
}

/// The transfers of the X and the Y memory. An idle side has no text.
fn double(unit: u16, out: &mut Instruction) {
    let sides = [
        ("movx.w", ["r4", "r5"], "r8", ["x0", "x1"], 2),
        ("movy.w", ["r6", "r7"], "r9", ["y0", "y1"], 0),
    ];
    for (mnemonic, bases, index, data, low) in sides {
        let mode = unit >> low & 3;
        if mode == 0 {
            continue;
        }
        let field = |bit: u32| usize::from(unit >> (bit + low / 2) & 1);
        let base = bases.get(field(8)).copied().unwrap_or_default();
        let store = field(4) == 1;
        let data = if store { ["a0", "a1"] } else { data };
        let data = data.get(field(6)).copied().unwrap_or_default();
        if !out.text().is_empty() {
            out.push(" ");
        }
        out.part(Role::Mnemonic, |text| text.push(mnemonic));
        out.push(" ");
        if store {
            register(data, out);
            out.push(",");
        }
        memory(base, index, mode, out);
        if !store {
            out.push(",");
            register(data, out);
        }
    }
}

/// An operation of the DSP unit, and transfers at the same time.
pub fn parallel(transfers: u16, operation: u16, out: &mut Instruction) {
    if !double_is_valid(transfers) || operate(operation, out).is_none() {
        return out.unknown(4);
    }
    double(transfers, out);
}

const X: [&str; 4] = ["x0", "x1", "a0", "a1"];
const Y: [&str; 4] = ["y0", "y1", "m0", "m1"];

/// The second unit of a parallel instruction. `None` is a reserved encoding.
fn operate(unit: u16, out: &mut Instruction) -> Option<()> {
    let x = name(&X, unit >> 6 & 3);
    let y = name(&Y, unit >> 4 & 3);
    let result = name(&DATA, unit & 15);
    match unit >> 12 {
        0 | 1 => {
            if unit & 0x0800 != 0 || result.is_empty() {
                return None;
            }
            out.start(4, if unit >> 12 == 0 { "pshl" } else { "psha" });
            out.push(" ");
            let count = i64::from((unit << 5) as i16 >> 9);
            out.part(Role::Immediate, |text| {
                text.push("#");
                text.push_decimal(count);
            });
            out.push(",");
            register(result, out);
        }
        4 if unit & 0x00f3 == 0 => {
            out.start(4, "pmuls");
            product(unit, out);
        }
        high @ (6 | 7) => {
            out.start(4, if high == 6 { "psub" } else { "padd" });
            list(&[x, y, name(&["x0", "y0", "a0", "a1"], unit & 3)], out);
            out.push(" ");
            out.part(Role::Mnemonic, |text| text.push("pmuls"));
            product(unit, out);
        }
        8.. => return conditional(unit, x, y, result, out),
        _ => return None,
    }
    Some(())
}

/// The operands of `pmuls`.
fn product(unit: u16, out: &mut Instruction) {
    let first = name(&["x0", "x1", "y0", "a1"], unit >> 10 & 3);
    let second = name(&["y0", "y1", "x0", "a1"], unit >> 8 & 3);
    let result = name(&["m0", "m1", "a0", "a1"], unit >> 2 & 3);
    list(&[first, second, result], out);
}

/// Registers behind a mnemonic.
fn list(registers: &[&str], out: &mut Instruction) {
    for (at, name) in registers.iter().enumerate() {
        out.push(if at == 0 { " " } else { "," });
        register(name, out);
    }
}

/// The operations with a result in bits 0 to 3, most of them with a condition.
fn conditional(unit: u16, x: &str, y: &str, result: &str, out: &mut Instruction) -> Option<()> {
    let condition = unit >> 8 & 3;
    let operation = unit >> 10;
    if condition == 0 {
        // These have no conditional form.
        let mnemonic = match operation {
            0b10_0001 => "pcmp",
            0b10_0010 | 0b10_1010 => "pabs",
            0b10_0110 | 0b10_1110 => "prnd",
            0b10_1000 => "psubc",
            0b10_1100 => "paddc",
            0b10_1001 => "pwsb",
            0b10_1101 => "pwad",
            _ => return None,
        };
        let one = operation & 0b11 == 0b10;
        let from_y = operation & 0b1000 != 0;
        let used = match (one, from_y) {
            (false, _) => 0,
            (true, false) => 0x30,
            (true, true) => 0xc0,
        };
        let compares = operation == 0b10_0001;
        if unit & used != 0 || (compares && unit & 15 != 0) || (!compares && result.is_empty()) {
            return None;
        }
        out.start(4, mnemonic);
        match (compares, one, from_y) {
            (true, ..) => list(&[x, y], out),
            (_, false, _) => list(&[x, y, result], out),
            (_, true, false) => list(&[x, result], out),
            (_, true, true) => list(&[y, result], out),
        }
        return Some(());
    }
    if result.is_empty() {
        return None;
    }
    // The mnemonic and its sources: both, only X, only Y, or none.
    let (mnemonic, sources) = match operation {
        0b10_0000 => ("pshl", 3),
        0b10_0100 => ("psha", 3),
        0b10_1000 => ("psub", 3),
        0b10_1100 => ("padd", 3),
        0b10_0101 => ("pand", 3),
        0b10_1001 => ("pxor", 3),
        0b10_1101 => ("por", 3),
        0b10_0010 => ("pdec", 1),
        0b10_0110 => ("pinc", 1),
        0b10_1010 => ("pdec", 2),
        0b10_1110 => ("pinc", 2),
        0b10_0011 => ("pclr", 0),
        0b10_0111 => ("pdmsb", 1),
        0b10_1111 => ("pdmsb", 2),
        0b11_0010 => ("pneg", 1),
        0b11_0110 => ("pcopy", 1),
        0b11_1010 => ("pneg", 2),
        0b11_1110 => ("pcopy", 2),
        0b11_0011 | 0b11_0111 => ("psts", 0),
        0b11_1011 | 0b11_1111 => ("plds", 0),
        _ => return None,
    };
    let unused = [0xf0, 0x30, 0xc0, 0].get(sources).copied()?;
    if unit & unused != 0 {
        return None;
    }
    let prefix = name(&["", "", "dct ", "dcf "], condition);
    out.start_with(4, &[prefix, mnemonic]);
    let special = if operation & 0b100 == 0 {
        "mach"
    } else {
        "macl"
    };
    match (mnemonic, sources) {
        ("psts", _) => list(&[special, result], out),
        ("plds", _) => list(&[result, special], out),
        (_, 3) => list(&[x, y, result], out),
        (_, 1) => list(&[x, result], out),
        (_, 2) => list(&[y, result], out),
        _ => list(&[result], out),
    }
    Some(())
}
