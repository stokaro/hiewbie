//! DEC Alpha instructions in the syntax of GNU objdump, written from the
//! Alpha Architecture Reference Manual, fourth edition.

use hiewbie_decoder_guest::{Code, Instruction, Kind, Role};

// The path also holds where another crate includes this file.
#[path = "table.rs"]
mod table;

use table::{BASE, BWX, CIX, FIX, MVI};

/// The extensions of each processor, in the order of the `cpu=` lines.
const PROCESSORS: [u8; 5] = [BWX | FIX | CIX | MVI, BWX | FIX | MVI, BWX | MVI, BWX, BASE];

const GENERAL: [&str; 32] = [
    "v0", "t0", "t1", "t2", "t3", "t4", "t5", "t6", "t7", "s0", "s1", "s2", "s3", "s4", "s5", "fp",
    "a0", "a1", "a2", "a3", "a4", "a5", "t8", "t9", "t10", "t11", "ra", "t12", "at", "gp", "sp",
    "zero",
];
const FLOAT: [&str; 32] = [
    "$f0", "$f1", "$f2", "$f3", "$f4", "$f5", "$f6", "$f7", "$f8", "$f9", "$f10", "$f11", "$f12",
    "$f13", "$f14", "$f15", "$f16", "$f17", "$f18", "$f19", "$f20", "$f21", "$f22", "$f23", "$f24",
    "$f25", "$f26", "$f27", "$f28", "$f29", "$f30", "$f31",
];
/// The register that reads as zero.
const ZERO: u32 = 31;
const RETURN_ADDRESS: u32 = 26;

/// Each `machine=` line of the manifest names the newest processor, because a
/// header names none.
pub fn profile(_format: i32, _subtype: i32, _flags: u32, _layout: i32) -> i32 {
    -1
}

/// The fields of an instruction word.
struct Fields {
    opcode: u32,
    ra: u32,
    rb: u32,
    rc: u32,
    word: u32,
}

/// `None` is an encoding that the processor does not have.
type Known = Option<()>;

pub fn decode(code: &Code<'_>, out: &mut Instruction) {
    // Instructions are little-endian in every Alpha file.
    let code = Code {
        big_endian: false,
        ..*code
    };
    let Some(word) = code.word(0) else {
        return out.truncated(code.bytes.len());
    };
    let extensions = PROCESSORS
        .get(code.profile.unwrap_or(0))
        .copied()
        .unwrap_or(BASE);
    let fields = Fields {
        opcode: word >> 26,
        ra: bits(word, 21, 5),
        rb: bits(word, 16, 5),
        rc: bits(word, 0, 5),
        word,
    };
    if fields.instruction(&code, extensions, out).is_none() {
        out.unknown(4);
    }
}

/// The bits of `value` from `low`, `count` of them.
const fn bits(value: u32, low: u32, count: u32) -> u32 {
    value >> low & ((1 << count) - 1)
}

/// A sign-extended field: the low `count` bits of `value`.
fn signed(value: u32, count: u32) -> i64 {
    i64::from((value << (32 - count)) as i32 >> (32 - count))
}

fn general(number: u32) -> &'static str {
    GENERAL.get(number as usize).copied().unwrap_or_default()
}

fn float(number: u32) -> &'static str {
    FLOAT.get(number as usize).copied().unwrap_or_default()
}

/// `0` and `0x5`, the numbers of objdump.
fn number(value: u64, out: &mut Instruction) {
    if value == 0 {
        out.decimal(0);
    } else {
        out.hex(value);
    }
}

/// `(ra)`, an address without a distance.
fn address(register: u32, out: &mut Instruction) {
    out.separate();
    out.push("(");
    out.part(Role::Register, |text| text.push(general(register)));
    out.push(")");
}

impl Fields {
    fn instruction(&self, code: &Code<'_>, extensions: u8, out: &mut Instruction) -> Known {
        let row = (self.opcode & 15) as usize;
        match self.opcode {
            0x00 => self.palcode(out),
            0x08..=0x0f => {
                let &(name, extension) = table::LOW_MEMORY.get(row & 7)?;
                has(extensions, extension)?;
                self.memory(name, out);
            }
            0x10..=0x13 | 0x1c => return self.operate(extensions, out),
            0x14 => {
                has(extensions, FIX)?;
                return self.square_root_or_move(out);
            }
            0x15 => return self.vax(out),
            0x16 => return self.ieee(out),
            0x17 => return self.independent(out),
            0x18 => return self.miscellaneous(out),
            0x1a => self.jump(code, out),
            0x19 | 0x1b | 0x1d..=0x1f => {
                out.start(
                    4,
                    ["pal19", "pal1b", "pal1d", "pal1e", "pal1f"][match self.opcode {
                        0x19 => 0,
                        0x1b => 1,
                        opcode => opcode as usize - 0x1b,
                    }],
                );
                number(bits(self.word, 0, 26).into(), out);
            }
            0x20..=0x2f => self.memory(table::MEMORY.get(row)?, out),
            0x30..=0x3f => self.branch(table::BRANCHES.get(row)?, code, out),
            _ => return None,
        }
        Some(())
    }

    fn palcode(&self, out: &mut Instruction) {
        let function = bits(self.word, 0, 26);
        match table::PALCODE.iter().find(|row| row.0 == function) {
            Some(row) => out.start(4, row.1),
            None => {
                out.start(4, "call_pal");
                number(function.into(), out);
            }
        }
    }

    fn memory(&self, name: &str, out: &mut Instruction) {
        let distance = signed(self.word, 16);
        if self.opcode == 0x0b && self.ra == ZERO {
            return out.start(4, "unop");
        }
        out.start(4, name);
        out.register(if matches!(self.opcode, 0x20..=0x27) {
            float(self.ra)
        } else {
            general(self.ra)
        });
        if self.opcode < 0x0a && self.rb == ZERO {
            out.decimal(distance);
        } else {
            out.memory(distance, general(self.rb));
        }
    }

    fn operate(&self, extensions: u8, out: &mut Instruction) -> Known {
        let function = bits(self.word, 5, 7);
        let literal = self.word >> 12 & 1 == 1;
        let row = (self.opcode as u8, function as u8);
        if matches!(row, (0x1c, 0x70 | 0x78)) {
            // From a floating-point register. Bit 12 is a part of the function.
            has(extensions, FIX)?;
            (self.rb == ZERO && bits(self.word, 12, 4) == 0).then_some(())?;
            out.start(4, if row.1 == 0x70 { "ftoit" } else { "ftois" });
            out.register(float(self.ra));
            out.register(general(self.rc));
            return Some(());
        }
        let at = table::OPERATE.partition_point(|entry| (entry.0, entry.1) < row);
        let &(_, _, name, extension) = table::OPERATE
            .get(at)
            .filter(|entry| (entry.0, entry.1) == row)?;
        has(extensions, extension)?;
        // Bits 13 to 15 are zero next to a register.
        (literal || bits(self.word, 13, 3) == 0).then_some(())?;
        let second = |out: &mut Instruction| {
            if literal {
                number(bits(self.word, 13, 8).into(), out);
            } else {
                out.register(general(self.rb));
            }
        };
        let from_zero = self.ra == ZERO;
        // The short form and whether it keeps the second operand.
        let (name, first, last) = match row {
            // One operand, which can be a literal.
            (0x11, 0x61) => from_zero.then_some((name, false, true))?,
            (0x11, 0x6c) => {
                (from_zero && literal && bits(self.word, 13, 8) == 1).then_some(())?;
                (name, false, false)
            }
            // One operand in a register.
            (0x1c, 0x00 | 0x01 | 0x30 | 0x32..=0x37) => {
                (from_zero && !literal).then_some((name, false, true))?
            }
            // The other vector instructions take a literal.
            (0x1c, 0x31) if literal => return None,
            (0x10, 0x00) if from_zero => ("sextl", false, true),
            (0x10, 0x09) if from_zero => ("negl", false, true),
            (0x10, 0x29) if from_zero => ("negq", false, true),
            (0x10, 0x49) if from_zero => ("negl/v", false, true),
            (0x10, 0x69) if from_zero => ("negq/v", false, true),
            (0x11, 0x28) if from_zero => ("not", false, true),
            (0x11, 0x20) if from_zero && !literal && self.rb == ZERO => {
                if self.rc == ZERO {
                    out.start(4, "nop");
                    return Some(());
                }
                ("clr", false, false)
            }
            (0x11, 0x20) if from_zero || !literal && self.ra == self.rb => ("mov", false, true),
            _ => (name, true, true),
        };
        out.start(4, name);
        if first {
            out.register(general(self.ra));
        }
        if last {
            second(out);
        }
        out.register(general(self.rc));
        Some(())
    }

    /// Opcode 14h: square roots of both number formats, and moves from an
    /// integer register.
    fn square_root_or_move(&self, out: &mut Instruction) -> Known {
        let function = bits(self.word, 5, 11);
        let name = match function {
            0x004 => "itofs",
            0x014 => "itoff",
            0x024 => "itoft",
            _ => {
                (self.ra == ZERO).then_some(())?;
                let (name, vax) = match function & 0x3f {
                    0x0a => ("sqrtf", true),
                    0x0b => ("sqrts", false),
                    0x2a => ("sqrtg", true),
                    0x2b => ("sqrtt", false),
                    _ => return None,
                };
                let trap = if vax { vax_trap } else { ieee_trap };
                self.qualified(name, trap(function >> 8, "u")?, vax, out)?;
                self.float_operands(false, out);
                return Some(());
            }
        };
        (self.rb == ZERO).then_some(())?;
        out.start(4, name);
        out.register(general(self.ra));
        out.register(float(self.rc));
        Some(())
    }

    /// The mnemonic with the letters of its trap and rounding modes.
    fn qualified(&self, name: &str, trap: [&str; 2], vax: bool, out: &mut Instruction) -> Known {
        let rounding = match bits(self.word, 11, 2) {
            0 => "c",
            1 if !vax => "m",
            2 => "",
            3 if !vax => "d",
            _ => return None,
        };
        let plain = trap[0].is_empty() && trap[1].is_empty() && rounding.is_empty();
        let slash = if plain { "" } else { "/" };
        // `/sui` and `/svi` have the letter of the kind in the middle.
        let (software, kind) = (trap[0], trap[1]);
        let (before, after) = match software {
            "si" => ("s", "i"),
            _ => (software, ""),
        };
        out.start_with(4, &[name, slash, before, kind, after, rounding]);
        Some(())
    }

    fn float_operands(&self, first: bool, out: &mut Instruction) {
        if first {
            out.register(float(self.ra));
        }
        out.register(float(self.rb));
        out.register(float(self.rc));
    }

    fn vax(&self, out: &mut Instruction) -> Known {
        let function = bits(self.word, 5, 11);
        let (trap, plain_rounding) = (function >> 8, function >> 6 & 3 == 2);
        let from_zero = self.ra == ZERO;
        let (name, kind, first) = match function & 0x3f {
            0x00 => ("addf", "u", true),
            0x01 if from_zero && plain_rounding && trap & 3 == 0 => ("negf", "u", false),
            0x01 => ("subf", "u", true),
            0x02 => ("mulf", "u", true),
            0x03 => ("divf", "u", true),
            0x20 => ("addg", "u", true),
            0x21 if from_zero && plain_rounding && trap & 3 == 0 => ("negg", "u", false),
            0x21 => ("subg", "u", true),
            0x22 => ("mulg", "u", true),
            0x23 => ("divg", "u", true),
            low @ 0x25..=0x27 => {
                (plain_rounding && trap & 3 == 0).then_some(())?;
                (
                    ["cmpgeq", "cmpglt", "cmpgle"][low as usize - 0x25],
                    "",
                    true,
                )
            }
            0x1e => ("cvtdg", "u", false),
            0x2c => ("cvtgf", "u", false),
            0x2d => ("cvtgd", "u", false),
            0x2f => ("cvtgq", "v", false),
            low @ (0x3c | 0x3e) => {
                (trap == 0).then_some(())?;
                (if low == 0x3c { "cvtqf" } else { "cvtqg" }, "", false)
            }
            _ => return None,
        };
        (first || from_zero).then_some(())?;
        self.qualified(name, vax_trap(trap, kind)?, true, out)?;
        self.float_operands(first, out);
        Some(())
    }

    fn ieee(&self, out: &mut Instruction) -> Known {
        let function = bits(self.word, 5, 11);
        let (trap, plain_rounding) = (function >> 8, function >> 6 & 3 == 2);
        let from_zero = self.ra == ZERO;
        // A negation has every trap mode but `/u`.
        let negation = from_zero && plain_rounding && trap != 1;
        let (name, kind, first) = match function & 0x3f {
            _ if matches!(function, 0x2ac | 0x6ac) => {
                from_zero.then_some(())?;
                out.start(4, if trap == 2 { "cvtst" } else { "cvtst/s" });
                self.float_operands(false, out);
                return Some(());
            }
            0x00 => ("adds", "u", true),
            0x01 if negation => ("negs", "u", false),
            0x01 => ("subs", "u", true),
            0x02 => ("muls", "u", true),
            0x03 => ("divs", "u", true),
            0x20 => ("addt", "u", true),
            0x21 if negation => ("negt", "u", false),
            0x21 => ("subt", "u", true),
            0x22 => ("mult", "u", true),
            0x23 => ("divt", "u", true),
            low @ 0x24..=0x27 => {
                (plain_rounding && matches!(trap, 0 | 5)).then_some(())?;
                let names = ["cmptun", "cmpteq", "cmptlt", "cmptle"];
                (names[low as usize - 0x24], "u", true)
            }
            0x2c => ("cvtts", "u", false),
            0x2f => ("cvttq", "v", false),
            low @ (0x3c | 0x3e) => {
                matches!(trap, 0 | 7).then_some(())?;
                (if low == 0x3c { "cvtqs" } else { "cvtqt" }, "u", false)
            }
            _ => return None,
        };
        (first || from_zero).then_some(())?;
        self.qualified(name, ieee_trap(trap, kind)?, false, out)?;
        self.float_operands(first, out);
        Some(())
    }

    fn independent(&self, out: &mut Instruction) -> Known {
        let function = bits(self.word, 5, 11);
        let same = self.ra == self.rb;
        let from_zero = self.ra == ZERO;
        let conversion = match function {
            0x010 => Some("cvtlq"),
            0x030 => Some("cvtql"),
            0x130 => Some("cvtql/v"),
            0x530 => Some("cvtql/sv"),
            _ => None,
        };
        if let Some(name) = conversion {
            from_zero.then_some(())?;
            out.start(4, name);
            self.float_operands(false, out);
            return Some(());
        }
        let row = function.checked_sub(0x20)? as usize;
        let name = *table::INDEPENDENT
            .get(row)
            .filter(|name| !name.is_empty())?;
        match function {
            0x20 if same && from_zero => {
                if self.rc == ZERO {
                    out.start(4, "fnop");
                } else {
                    out.start(4, "fclr");
                    out.register(float(self.rc));
                }
            }
            0x20 | 0x21 if same => {
                out.start(4, if function == 0x20 { "fmov" } else { "fneg" });
                self.float_operands(false, out);
            }
            0x20 if from_zero => {
                out.start(4, "fabs");
                self.float_operands(false, out);
            }
            0x24 | 0x25 => {
                (same && self.rb == self.rc).then_some(())?;
                out.start(4, name);
                out.register(float(self.ra));
            }
            _ => {
                out.start(4, name);
                self.float_operands(true, out);
            }
        }
        Some(())
    }

    fn miscellaneous(&self, out: &mut Instruction) -> Known {
        let function = bits(self.word, 0, 16);
        let hint = match function {
            0x8000 => "fetch",
            0xa000 => "fetch_m",
            0xe800 => "ecb",
            0xf800 => "wh64",
            0xfc00 => "wh64en",
            _ => "",
        };
        if !hint.is_empty() {
            (self.ra == ZERO).then_some(())?;
            out.start(4, hint);
            address(self.rb, out);
            return Some(());
        }
        let name = match function {
            0x0000 => "trapb",
            0x0400 => "excb",
            0x4000 => "mb",
            0x4400 => "wmb",
            0xc000 => "rpcc",
            0xe000 => "rc",
            0xf000 => "rs",
            _ => return None,
        };
        out.start(4, name);
        if function >= 0xc000 {
            out.register(general(self.ra));
        }
        if function == 0xc000 && self.rb != ZERO {
            out.register(general(self.rb));
        }
        Some(())
    }

    /// Jumps to an address in a register. The low bits predict the target of
    /// `jmp` and `jsr` and mark the kind of return.
    fn jump(&self, code: &Code<'_>, out: &mut Instruction) {
        let (kind, hint) = (bits(self.word, 14, 2), bits(self.word, 0, 14));
        match (kind, self.ra, self.rb, hint) {
            (0, ZERO, _, 0) => {
                out.start(4, "jmp");
                return address(self.rb, out);
            }
            (2, ZERO, RETURN_ADDRESS, 1) => return out.start(4, "ret"),
            _ => {}
        }
        out.start(4, ["jmp", "jsr", "ret", "jcr"][kind as usize]);
        out.register(general(self.ra));
        address(self.rb, out);
        if kind < 2 {
            let distance = signed(hint, 14) * 4 + 4;
            number(code.address.wrapping_add_signed(distance), out);
        } else {
            number(hint.into(), out);
        }
    }

    fn branch(&self, name: &str, code: &Code<'_>, out: &mut Instruction) {
        let distance = signed(self.word, 21) * 4 + 4;
        let kind = match self.opcode {
            0x30 => Kind::Jump,
            0x34 => Kind::Call,
            _ => Kind::Branch,
        };
        out.start(4, name);
        if matches!(self.opcode, 0x31..=0x33 | 0x35..=0x37) {
            out.register(float(self.ra));
        } else if self.opcode != 0x30 || self.ra != ZERO {
            out.register(general(self.ra));
        }
        out.branch(kind, code.address.wrapping_add_signed(distance));
    }
}

fn has(extensions: u8, extension: u8) -> Known {
    (extensions & extension == extension).then_some(())
}

/// The letters of a trap mode around the one of its kind, `u` or `v`.
fn vax_trap(trap: u32, kind: &'static str) -> Option<[&'static str; 2]> {
    match trap {
        0 => Some(["", ""]),
        1 => Some(["", kind]),
        4 => Some(["s", ""]),
        5 => Some(["s", kind]),
        _ => None,
    }
}

fn ieee_trap(trap: u32, kind: &'static str) -> Option<[&'static str; 2]> {
    match trap {
        0 => Some(["", ""]),
        1 => Some(["", kind]),
        5 => Some(["s", kind]),
        7 => Some(["si", kind]),
        _ => None,
    }
}
