//! MIPS16e instructions: 16 bits, or 32 with an EXTEND prefix.

use super::{Known, bits, names, signed, wrap};
use hiewbie_decoder_guest::{Instruction, Kind, Role};

const JAL: u32 = 0x03;
const EXTEND: u32 = 0x1e;

/// Whether an instruction that starts with `half` has 32 bits.
pub fn is_long(half: u32) -> bool {
    matches!(half >> 11, JAL | EXTEND)
}

/// Whether `half` starts a 32-bit jump. The jumps have a delay slot, but not
/// the branches and the compact jumps.
pub fn is_long_jump(half: u32) -> bool {
    half >> 11 == JAL
}

/// Whether `half` is one of the 16-bit jumps with a delay slot.
pub fn is_short_jump(half: u32) -> bool {
    let link_register = half == 0xe820;
    let register = half & 0xf81f == 0xe800 && matches!(bits(half, 5, 3), 0 | 2);
    link_register || register
}

/// The general register behind a 3-bit field.
fn register(field: u32) -> u32 {
    if field < 2 { field + 16 } else { field }
}

struct Short<'a> {
    /// The instruction without its prefix.
    half: u32,
    /// The 11 bits of the EXTEND prefix.
    extend: Option<u32>,
    address: u64,
    /// What PC-relative operands count from.
    base: u64,
    wide: bool,
    out: &'a mut Instruction,
}

pub fn decode(
    half: u32,
    low: u32,
    address: u64,
    base: u64,
    wide: bool,
    out: &mut Instruction,
) -> Known {
    if half >> 11 == JAL {
        let index = bits(half, 0, 5) << 21 | bits(half, 5, 5) << 16 | low;
        let region = address.wrapping_add(4) >> 28 << 28;
        let target = wrap(region | u64::from(index) << 2, wide);
        // JALX goes to 32-bit instructions.
        let exchange = bits(half, 10, 1) != 0;
        out.start(4, if exchange { "jalx" } else { "jal" });
        out.separate();
        out.part(Role::Address, |text| text.push_hex(target));
        out.target(Kind::Call, target | u64::from(!exchange));
        return Some(());
    }
    let extended = half >> 11 == EXTEND;
    Short {
        half: if extended { low } else { half },
        extend: extended.then_some(half & 0x7ff),
        address,
        base,
        wide,
        out,
    }
    .decode()
}

impl Short<'_> {
    fn name(&mut self, name: &str) {
        let length = if self.extend.is_some() { 4 } else { 2 };
        self.out.start(length, name);
    }

    fn general(&mut self, number: u32) {
        self.out.register(names::general(number, self.wide));
    }

    fn small(&mut self, field: u32) {
        self.general(register(field));
    }

    /// The 16-bit immediate of an extended instruction.
    fn long(&self) -> Option<u32> {
        let extend = self.extend?;
        Some(bits(extend, 0, 5) << 11 | bits(extend, 5, 6) << 5 | bits(self.half, 0, 5))
    }

    /// An extended immediate, or the short one of `count` bits in units.
    fn signed(&self, count: u32, unit: u32) -> i64 {
        match self.long() {
            Some(value) => signed(value, 16),
            None => signed(self.half, count) << unit,
        }
    }

    fn unsigned(&self, count: u32, unit: u32) -> i64 {
        match self.long() {
            Some(value) => signed(value, 16),
            None => i64::from(bits(self.half, 0, count)) << unit,
        }
    }

    fn branch(&mut self, kind: Kind, bits: u32) -> Known {
        let (distance, length) = match self.long() {
            Some(value) => (signed(value, 16), 4),
            None => (signed(self.half, bits), 2),
        };
        let next = self.address.wrapping_add(length);
        let address = wrap(next.wrapping_add_signed(distance << 1), self.wide);
        self.out.separate();
        self.out.part(Role::Address, |text| text.push_hex(address));
        self.out.target(kind, address | 1);
        Some(())
    }

    /// A PC-relative address in units of `1 << unit`.
    fn relative(&mut self, count: u32, unit: u32, reads: bool) -> Known {
        let base = self.base >> unit << unit;
        let distance = self.unsigned(count, unit);
        let address = wrap(base.wrapping_add_signed(distance), self.wide);
        self.out.separate();
        self.out.part(Role::Address, |text| text.push_hex(address));
        if reads {
            self.out.target(Kind::Read, address);
        }
        Some(())
    }

    /// A transfer relative to the register in bits 8 to 10.
    fn transfer(&mut self, name: &str, unit: u32) -> Known {
        self.name(name);
        self.small(bits(self.half, 5, 3));
        let base = names::general(register(bits(self.half, 8, 3)), self.wide);
        let offset = self.unsigned(5, unit);
        self.out.memory(offset, base);
        Some(())
    }

    /// A transfer relative to sp.
    fn stack(&mut self, name: &str, register: u32, count: u32, unit: u32) -> Known {
        self.name(name);
        self.general(register);
        let base = names::general(29, self.wide);
        let offset = self.unsigned(count, unit);
        self.out.memory(offset, base);
        Some(())
    }

    fn add(&mut self, name: &str, registers: &[u32], value: i64) -> Known {
        self.name(name);
        for &number in registers {
            self.general(number);
        }
        self.out.decimal(value);
        Some(())
    }

    fn decode(&mut self) -> Known {
        let half = self.half;
        let x = register(bits(half, 8, 3));
        let y = register(bits(half, 5, 3));
        // Bits 5 to 7 must be zero in the extended forms of an 8-bit field.
        let plain = self.extend.is_none() || bits(half, 5, 3) == 0;
        let wide = self.wide;
        match half >> 11 {
            0x00 if plain => self.add("addiu", &[x, 29], self.unsigned(8, 2)),
            0x01 if plain => {
                self.name("la");
                self.general(x);
                self.relative(8, 2, false)
            }
            0x02 if self.extend.is_none() || bits(half, 5, 6) == 0 => {
                self.name("b");
                self.branch(Kind::Jump, 11)
            }
            at @ (0x04 | 0x05) if plain => {
                self.name(if at == 4 { "beqz" } else { "bnez" });
                self.general(x);
                self.branch(Kind::Branch, 8)
            }
            0x06 => self.shift(x, y),
            0x07 if wide => self.transfer("ld", 3),
            0x08 => {
                let value = match self.extend {
                    Some(extend) => signed(
                        bits(extend, 0, 4) << 11 | bits(extend, 4, 7) << 4 | bits(half, 0, 4),
                        15,
                    ),
                    None => signed(half, 4),
                };
                match bits(half, 4, 1) {
                    0 => self.add("addiu", &[y, x], value),
                    _ if wide => self.add("daddiu", &[y, x], value),
                    _ => None,
                }
            }
            0x09 if plain => self.add("addiu", &[x], self.signed(8, 0)),
            0x0a if plain => self.add("slti", &[x], self.unsigned(8, 0)),
            0x0b if plain => self.add("sltiu", &[x], self.unsigned(8, 0)),
            0x0c => self.special(),
            at @ (0x0d | 0x0e) if plain => {
                let value = self.long().unwrap_or(bits(half, 0, 8));
                self.add(if at == 0x0d { "li" } else { "cmpi" }, &[x], value.into())
            }
            0x0f if wide => self.transfer("sd", 3),
            0x10 => self.transfer("lb", 0),
            0x11 => self.transfer("lh", 1),
            0x12 if plain => self.stack("lw", x, 8, 2),
            0x13 => self.transfer("lw", 2),
            0x14 => self.transfer("lbu", 0),
            0x15 => self.transfer("lhu", 1),
            0x16 if plain => {
                self.name("lw");
                self.general(x);
                self.relative(8, 2, true)
            }
            0x17 if wide => self.transfer("lwu", 2),
            0x18 => self.transfer("sb", 0),
            0x19 => self.transfer("sh", 1),
            0x1a if plain => self.stack("sw", x, 8, 2),
            0x1b => self.transfer("sw", 2),
            0x1c => match self.extend {
                Some(extend) => {
                    self.name("asmacro");
                    for value in [
                        bits(extend, 8, 3),
                        bits(half, 0, 5),
                        bits(half, 5, 3),
                        bits(half, 8, 3),
                        bits(extend, 0, 5),
                        bits(extend, 5, 3),
                    ] {
                        self.out.hex(value.into());
                    }
                    Some(())
                }
                None => {
                    let name = match bits(half, 0, 2) {
                        0 if wide => "daddu",
                        1 => "addu",
                        2 if wide => "dsubu",
                        3 => "subu",
                        _ => return None,
                    };
                    let z = register(bits(half, 2, 3));
                    self.name(name);
                    self.general(z);
                    if z != x {
                        self.general(x);
                    }
                    self.general(y);
                    Some(())
                }
            },
            0x1d => self.registers(x, y),
            0x1f if wide => self.doubles(y),
            _ => None,
        }
    }

    fn shift(&mut self, x: u32, y: u32) -> Known {
        let function = bits(self.half, 0, 2);
        let name = match function {
            0 => "sll",
            1 if self.wide => "dsll",
            2 => "srl",
            3 => "sra",
            _ => return None,
        };
        let short = bits(self.half, 2, 3);
        let amount = match self.extend {
            None if short == 0 => 8,
            None => short,
            Some(extend) => {
                let high = bits(extend, 5, 1) << 5;
                // Only a doubleword shift has the sixth bit.
                if short != 0 || bits(extend, 0, 5) != 0 || (function != 1 && high != 0) {
                    return None;
                }
                bits(extend, 6, 5) | high
            }
        };
        // The destination stands once when it is the source too.
        let registers = [x, y];
        let count = if x == y { 1 } else { 2 };
        self.add(name, registers.get(..count)?, amount.into())
    }

    /// The instructions on sp, ra and the upper registers.
    fn special(&mut self) -> Known {
        let half = self.half;
        let plain = self.extend.is_none() || bits(half, 5, 3) == 0;
        match bits(half, 8, 3) {
            at @ (0 | 1) if plain => {
                self.name(if at == 0 { "bteqz" } else { "btnez" });
                self.branch(Kind::Branch, 8)
            }
            2 if plain => self.stack("sw", 31, 8, 2),
            3 if plain => self.add("addiu", &[29], self.signed(8, 3)),
            4 => self.save(),
            5 if self.extend.is_none() => {
                let upper = bits(half, 3, 2) << 3 | bits(half, 5, 3);
                let lower = register(bits(half, 0, 3));
                if half & 0xff == 0 {
                    self.name("nop");
                } else {
                    self.name("move");
                    self.general(upper);
                    self.general(lower);
                }
                Some(())
            }
            7 if self.extend.is_none() => {
                self.name("move");
                self.small(bits(half, 5, 3));
                self.general(bits(half, 0, 5));
                Some(())
            }
            _ => None,
        }
    }

    /// `save` and `restore`: arguments, the frame size, ra, the saved
    /// registers, and the argument registers that are saved as statics.
    fn save(&mut self) -> Known {
        let half = self.half;
        let extend = self.extend.unwrap_or(0);
        let arguments = bits(extend, 0, 4);
        let mut frame = bits(half, 0, 4) | bits(extend, 4, 4) << 4;
        if frame == 0 && self.extend.is_none() {
            frame = 16;
        }
        // The number of argument and of static registers in the 4-bit code.
        let (passed, statics) = match arguments {
            11 => (0, 4),
            14 => (4, 0),
            15 => return None,
            code => (code >> 2, code & 3),
        };
        self.name(if bits(half, 7, 1) == 0 {
            "restore"
        } else {
            "save"
        });
        if passed > 0 {
            self.range(4, 3 + passed);
        }
        self.out.decimal(i64::from(frame) << 3);
        if bits(half, 6, 1) != 0 {
            self.general(31);
        }
        // s0 and s1 have a bit each; the prefix counts s2 to s8.
        let mut saved = bits(half, 5, 1) | bits(half, 4, 1) << 1;
        saved |= ((1 << bits(extend, 8, 3)) - 1) << 2;
        let mut at = 0;
        while at < 9 {
            if saved >> at & 1 == 0 {
                at += 1;
                continue;
            }
            let first = at;
            while saved >> at & 1 != 0 {
                at += 1;
            }
            let number = |at: u32| if at == 8 { 30 } else { 16 + at };
            self.range(number(first), number(at - 1));
        }
        if statics > 0 {
            self.range(8 - statics, 7);
        }
        Some(())
    }

    fn range(&mut self, first: u32, last: u32) {
        self.general(first);
        if last != first {
            let last = names::general(last, self.wide);
            self.out.push("-");
            self.out.part(Role::Register, |text| text.push(last));
        }
    }

    fn registers(&mut self, x: u32, y: u32) -> Known {
        let half = self.half;
        let function = bits(half, 0, 5);
        if let Some(extend) = self.extend {
            // Only the doubleword shifts have an extended form.
            let name = match function {
                0x08 => "dsrl",
                0x13 => "dsra",
                _ => return None,
            };
            if !self.wide || bits(half, 8, 3) != 0 || bits(extend, 0, 5) != 0 {
                return None;
            }
            let amount = bits(extend, 6, 5) | bits(extend, 5, 1) << 5;
            return self.add(name, &[y], amount.into());
        }
        let name = match function {
            0x00 => {
                let (name, link) = match bits(half, 5, 3) {
                    0 => ("jr", false),
                    1 => ("jr", true),
                    2 => ("jalr", false),
                    4 => ("jrc", false),
                    5 => ("jrc", true),
                    6 => ("jalrc", false),
                    _ => return None,
                };
                if link && bits(half, 8, 3) != 0 {
                    return None;
                }
                self.name(name);
                self.general(if link { 31 } else { x });
                return Some(());
            }
            0x01 | 0x05 => {
                self.name(if function == 1 { "sdbbp" } else { "break" });
                let code = bits(half, 5, 6);
                if code != 0 {
                    self.out.hex(code.into());
                }
                return Some(());
            }
            0x08 | 0x13 if self.wide => {
                let amount = match bits(half, 8, 3) {
                    0 => 8,
                    amount => amount,
                };
                let name = if function == 8 { "dsrl" } else { "dsra" };
                return self.add(name, &[y], amount.into());
            }
            0x10 | 0x12 if bits(half, 5, 3) == 0 => {
                self.name(if function == 0x10 { "mfhi" } else { "mflo" });
                self.general(x);
                return Some(());
            }
            0x11 => {
                let name = match bits(half, 5, 3) {
                    0 => "zeb",
                    1 => "zeh",
                    2 if self.wide => "zew",
                    4 => "seb",
                    5 => "seh",
                    6 if self.wide => "sew",
                    _ => return None,
                };
                self.name(name);
                self.general(x);
                return Some(());
            }
            // The shift amount is in x, so it comes last.
            0x04 | 0x06 | 0x07 | 0x14 | 0x16 | 0x17 => {
                let name = match function {
                    0x04 => "sllv",
                    0x06 => "srlv",
                    0x07 => "srav",
                    _ if !self.wide => return None,
                    0x14 => "dsllv",
                    0x16 => "dsrlv",
                    _ => "dsrav",
                };
                self.name(name);
                self.general(y);
                self.general(x);
                return Some(());
            }
            0x02 => "slt",
            0x03 => "sltu",
            0x0a => "cmp",
            0x0b => "neg",
            0x0c => "and",
            0x0d => "or",
            0x0e => "xor",
            0x0f => "not",
            0x18 => "mult",
            0x19 => "multu",
            0x1a => "div",
            0x1b => "divu",
            0x1c if self.wide => "dmult",
            0x1d if self.wide => "dmultu",
            0x1e if self.wide => "ddiv",
            0x1f if self.wide => "ddivu",
            _ => return None,
        };
        self.name(name);
        if matches!(function, 0x1a | 0x1b | 0x1e | 0x1f) {
            self.general(0);
        }
        self.general(x);
        if x != y || !matches!(function, 0x0b | 0x0f) {
            self.general(y);
        }
        Some(())
    }

    /// The doubleword instructions on sp, ra and the PC.
    fn doubles(&mut self, y: u32) -> Known {
        let plain = self.extend.is_none() || bits(self.half, 5, 3) == 0;
        match bits(self.half, 8, 3) {
            0 => self.stack("ld", y, 5, 3),
            1 => self.stack("sd", y, 5, 3),
            2 if plain => self.stack("sd", 31, 8, 3),
            3 if plain => self.add("daddiu", &[29], self.signed(8, 3)),
            4 => {
                self.name("ld");
                self.general(y);
                self.relative(5, 3, true)
            }
            5 => self.add("daddiu", &[y], self.signed(5, 0)),
            6 => {
                self.name("dla");
                self.general(y);
                self.relative(5, 2, false)
            }
            7 => self.add("daddiu", &[y, 29], self.unsigned(5, 2)),
            _ => None,
        }
    }
}
