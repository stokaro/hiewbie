//! PowerPC instructions in the syntax of GNU objdump, with its extended
//! mnemonics: 32-bit PowerPC, AltiVec, and the 64-bit processors up to Power
//! ISA 3.1 with its prefixed instructions.

use hiewbie_decoder_guest::{Code, Instruction, Kind, Role};

// The paths also hold where another crate includes this file.
#[path = "base.rs"]
mod base;
#[path = "float.rs"]
mod float;
#[path = "isa.rs"]
mod isa;
#[path = "names.rs"]
mod names;
#[path = "prefixed.rs"]
mod prefixed;
#[path = "vector.rs"]
mod vector;
#[path = "vsx.rs"]
mod vsx;

use isa::*;

/// The positions of the `cpu=` lines are the bits of isa.rs.
const DEFAULT: usize = 1;

/// The bits of `value` from `low`, `count` of them.
fn bits(value: u32, low: u32, count: u32) -> u32 {
    value >> low & ((1 << count) - 1)
}

/// A sign-extended field: the low `count` bits of `value`.
fn signed(value: u32, count: u32) -> i64 {
    i64::from((value << (32 - count)) as i32 >> (32 - count))
}

/// `None` is an encoding that the profile does not have. The text written
/// before it is dropped.
type Known = Option<()>;

struct Row<'a> {
    word: u32,
    /// The first word of a prefixed instruction, or 0.
    prefix: u32,
    address: u64,
    isa: u8,
    out: &'a mut Instruction,
}

pub fn ppc(code: &Code<'_>, out: &mut Instruction) {
    let isa = 1 << code.profile.unwrap_or(DEFAULT).min(5);
    let Some(word) = code.word(0) else {
        return out.truncated(code.bytes.len());
    };
    if word >> 26 == 1 && isa & P10 != 0 {
        // No prefixed instruction may cross a 64-byte boundary.
        if code.address % 64 == 60 {
            return out.undefined(4);
        }
        let Some(suffix) = code.word(4) else {
            return out.truncated(code.bytes.len());
        };
        let mut row = Row {
            word: suffix,
            prefix: word,
            address: code.address,
            isa,
            out,
        };
        if row.prefixed().is_none() {
            out.unknown(4);
        }
        return;
    }
    let mut row = Row {
        word,
        prefix: 0,
        address: code.address,
        isa,
        out,
    };
    if row.classic().is_none() {
        // An instruction of zeros is always illegal.
        if word == 0 {
            out.undefined(4);
        } else {
            out.unknown(4);
        }
    }
}

/// The profile for a file that a `machine=` line claims.
pub fn ppc_profile(format: i32, subtype: i32, _flags: u32, layout: i32) -> i32 {
    match format {
        // A 64-bit ELF file does not name its processor.
        ELF if layout & 1 != 0 => 5,
        ELF => 1,
        MACH_O if layout & 1 != 0 => 2,
        MACH_O => match subtype & 0xff_ffff {
            1..=9 => 0,
            100 => 2,
            _ => 1,
        },
        _ => 0,
    }
}

/// The values of `format`.
const ELF: i32 = 1;
const MACH_O: i32 = 3;

impl Row<'_> {
    fn field(&self, low: u32) -> u32 {
        bits(self.word, low, 5)
    }

    fn classic(&mut self) -> Known {
        match (self.word >> 26, self.word >> 1 & 0x3ff) {
            (16, _) => return self.branch_conditional(),
            (18, _) => return self.branch(),
            (19, 16) => return self.branch_register("lr"),
            (19, 528) => return self.branch_register("ctr"),
            (19, 560) if self.isa & P8_ON != 0 => return self.branch_register("tar"),
            (31, 339) if self.word & 1 == 0 => return self.special(false),
            (31, 467) if self.word & 1 == 0 => return self.special(true),
            _ => {}
        }
        let (word, isa) = (self.word, self.isa);
        base::rows(word)
            .iter()
            .filter(|row| word & row.0 == row.1 && row.4 & isa != 0)
            .find_map(|row| self.write(4, row.2, row.3))
    }

    fn prefixed(&mut self) -> Known {
        let (prefix, word) = (self.prefix, self.word);
        prefixed::ROWS
            .iter()
            .filter(|row| prefix & row.0 == row.1 && word & row.2 == row.3)
            .find_map(|row| self.write(8, row.4, row.5))
    }

    fn write(&mut self, length: usize, name: &str, operands: &str) -> Known {
        let record = if matches!(self.word >> 26, 4 | 60) {
            0x400
        } else {
            1
        };
        // `[.]`, `[o]` and `[x]` at the end stand for the record bit.
        let (name, dot) = match name.split_once('[') {
            Some((name, end)) if self.word & record != 0 => (name, end.trim_end_matches(']')),
            Some((name, _)) => (name, ""),
            None => (name, ""),
        };
        match name.split_once('%') {
            None => self.out.start_with(length, &[name, dot]),
            Some((start, end)) => {
                let condition = match self.field(21) {
                    1 => "lgt",
                    2 => "llt",
                    4 => "eq",
                    5 => "lge",
                    6 => "lle",
                    8 => "gt",
                    12 => "ge",
                    16 => "lt",
                    20 => "le",
                    24 => "ne",
                    31 => "u",
                    _ => return None,
                };
                self.out.start_with(length, &[start, condition, end]);
            }
        }
        let mut rest = operands;
        while !rest.is_empty() {
            let (token, tail) = rest.split_once(',').unwrap_or((rest, ""));
            // `~` marks operands at the end that are left out when they and
            // all operands after them are zero.
            if token.ends_with('~') && rest.split(',').all(|token| self.is_zero(token)) {
                break;
            }
            self.operand(token.trim_end_matches('~'))?;
            rest = tail;
        }
        Some(())
    }

    fn is_zero(&self, token: &str) -> bool {
        match token.trim_end_matches('~') {
            "rt" => self.field(21) == 0,
            token => number(token).is_some_and(|(low, count)| bits(self.word, low, count) == 0),
        }
    }

    fn general(&mut self, number: u32) {
        self.out.register(names::general(number));
    }

    /// Register A, or 0 where the instruction does not read r0.
    fn base(&mut self) {
        match self.field(16) {
            0 => self.out.decimal(0),
            number => self.general(number),
        }
    }

    fn numbered(&mut self, prefix: &str, number: u32) {
        self.out.separate();
        self.out.part(Role::Register, |text| {
            text.push(prefix);
            text.push_decimal(number.into());
        });
    }

    /// A VSX register: five bits at `low` and the sixth in bit `high`.
    fn vsx(&mut self, low: u32, high: u32) {
        let number = self.field(low) | bits(self.word, high, 1) << 5;
        self.numbered("vs", number);
    }

    /// A bit of the condition register, as `4*cr1+eq`.
    fn condition_bit(&mut self, bit: u32) {
        self.out.separate();
        self.out.part(Role::Register, |text| {
            if bit >= 4 {
                text.push("4*cr");
                text.push_decimal((bit / 4).into());
                text.push("+");
            }
            text.push(["lt", "gt", "eq", "so"][bit as usize % 4]);
        });
    }

    fn memory(&mut self, offset: i64) {
        let base = match self.field(16) {
            0 => "0",
            number => names::general(number),
        };
        self.out.memory(offset, base);
    }

    fn decimal(&mut self, value: u32) {
        self.out.decimal(value.into());
    }

    fn require(&self, holds: bool) -> Known {
        holds.then_some(())
    }

    /// One operand of a row. `u16.5` is the unsigned and `s16.5` the signed
    /// number of 5 bits from bit 16 on, counted from the lowest bit; `p16.5` is
    /// a number in the prefix. A token that starts with `=` writes nothing and
    /// is a condition on the fields.
    fn operand(&mut self, token: &str) -> Known {
        let word = self.word;
        if let Some((low, count)) = number(token) {
            match token.as_bytes().first() {
                Some(b'u') => self.decimal(bits(word, low, count)),
                Some(b'p') => self.decimal(bits(self.prefix, low, count)),
                _ => self.out.decimal(signed(word >> low, count)),
            }
            return Some(());
        }
        let (amount, begin, end) = (self.field(11), self.field(6), self.field(1));
        // The 6-bit fields of the 64-bit rotates.
        let long = amount | bits(word, 1, 1) << 5;
        let mask = begin | bits(word, 5, 1) << 5;
        match token {
            "rt" => self.general(self.field(21)),
            "ra" => self.general(self.field(16)),
            "rb" => self.general(self.field(11)),
            "rc" => self.general(self.field(6)),
            "za" => self.base(),
            "ft" => self.numbered("f", self.field(21)),
            "fa" => self.numbered("f", self.field(16)),
            "fb" => self.numbered("f", self.field(11)),
            "fc" => self.numbered("f", self.field(6)),
            // The even register of a pair.
            "pt" | "pa" | "pb" => {
                let number = self.field(match token {
                    "pt" => 21,
                    "pa" => 16,
                    _ => 11,
                });
                self.require(token != "pt" || number.is_multiple_of(2))?;
                self.numbered("f", number & 30);
            }
            "vt" => self.numbered("v", self.field(21)),
            "va" => self.numbered("v", self.field(16)),
            "vb" => self.numbered("v", self.field(11)),
            "vc" => self.numbered("v", self.field(6)),
            "xt" => self.vsx(21, 0),
            "xa" => self.vsx(16, 2),
            "xb" => self.vsx(11, 1),
            "xc" => self.vsx(6, 3),
            "xq" => self.vsx(21, 3),
            // The prefixed loads and stores keep the sixth bit in the opcode.
            "x8" => self.vsx(21, 26),
            // The 8RR forms.
            "x6" => self.vsx(21, 16),
            // A pair of VSX registers.
            "xp" => self.numbered("vs", bits(word, 22, 4) << 1 | bits(word, 21, 1) << 5),
            "at" => self.numbered("a", bits(word, 23, 3)),
            "bf?" if bits(word, 23, 3) == 0 => {}
            "bf" | "bf?" => self.numbered("cr", bits(word, 23, 3)),
            "ca" => self.numbered("cr", bits(word, 18, 3)),
            "bt" => self.condition_bit(self.field(21)),
            "ba" | "bi" => self.condition_bit(self.field(16)),
            "bb" => self.condition_bit(self.field(11)),
            "bc" => self.condition_bit(self.field(6)),
            "d" => self.memory(signed(word, 16)),
            "ds" => self.memory(signed(word & !3, 16)),
            "dq" => self.memory(signed(word & !15, 16)),
            "hs" => {
                let index = self.field(21) | bits(word, 0, 1) << 5;
                self.memory(i64::from(index * 8) - 512);
            }
            "nb" => self.decimal(if amount == 0 { 32 } else { amount }),
            "sh" => self.decimal(long),
            "mb" => self.decimal(mask),
            "me" => self.decimal(31 - end),
            // `rotlwi`, `slwi` and the others name one of the fields and fix
            // the relation of the rest.
            "slw" => {
                self.require(amount + end == 31)?;
                self.decimal(amount);
            }
            "srw" => {
                self.require(end == 31 && amount != 0 && amount + begin == 32)?;
                self.decimal(begin);
            }
            "sld" => {
                self.require(long + mask == 63)?;
                self.decimal(long);
            }
            "srd" => {
                self.require(long != 0 && long + mask == 64)?;
                self.decimal(mask);
            }
            "clrd" => self.decimal(63 - mask),
            "dx" => self.out.decimal(signed(self.split_displacement(), 16)),
            "du" => self.decimal(self.split_displacement()),
            "dc" => self.decimal(bits(word, 6, 1) << 6 | bits(word, 2, 1) << 5 | self.field(16)),
            // Forms that the manual calls invalid: an update without a base
            // register or of the loaded register, and register pairs, lists
            // and accumulators that overlap.
            "=u" => self.require(self.field(16) != 0 && self.field(16) != self.field(21))?,
            "=w" => self.require(self.field(16) != 0)?,
            "=m" => self.require(self.field(16) < self.field(21))?,
            "=e" => self.require(self.field(21).is_multiple_of(2))?,
            "=q" => {
                self.require(self.field(21).is_multiple_of(2) && self.field(21) != self.field(16))?;
            }
            "=t" => self.require(self.field(21) != self.field(16))?,
            "=1" => self.require(bits(word, 12, 8).is_power_of_two())?,
            // What `pnop` must not cover: branches, system calls, returns
            // from interrupts and `attn`.
            "=n" => self.require(match word >> 26 {
                0 => word >> 1 & 0x3ff != 256,
                16..=18 => false,
                19 => !matches!(word >> 1 & 0x1f, 16 | 18),
                _ => true,
            })?,
            "=l" => {
                self.require(self.field(21) != self.field(16) && self.field(21) != self.field(11))?
            }
            "=g" => {
                let accumulator = bits(word, 23, 3);
                self.require(
                    (self.field(16) | bits(word, 2, 1) << 5) >> 2 != accumulator
                        && (self.field(11) | bits(word, 1, 1) << 5) >> 2 != accumulator,
                )?;
            }
            "=ab" => self.require(self.field(16) == self.field(11))?,
            "=tb" => self.require(self.field(21) == self.field(11))?,
            "=tab" => {
                self.require(self.field(16) == self.field(11) && self.field(21) == self.field(11))?
            }
            "=x" => self.require(
                self.field(16) == self.field(11) && bits(word, 2, 1) == bits(word, 1, 1),
            )?,
            _ => self.prefix_operand(token)?,
        }
        Some(())
    }

    fn prefix_operand(&mut self, token: &str) -> Known {
        let prefix = self.prefix;
        let low = i64::from(bits(self.word, 0, 16));
        let long = signed(prefix, 18) << 16 | low;
        // Bit 20 selects an address relative to the instruction.
        let relative = bits(prefix, 20, 1) != 0;
        match token {
            "i34" => self.out.decimal(long),
            "l34" | "s34" => {
                if !relative {
                    self.memory(long);
                } else {
                    self.require(self.field(16) == 0)?;
                    let kind = if token == "l34" {
                        Kind::Read
                    } else {
                        Kind::Write
                    };
                    let address = self.address.wrapping_add_signed(long);
                    self.out.branch(kind, address);
                }
            }
            // `pla` gives an address and reads nothing.
            "r34" => {
                let address = self.address.wrapping_add_signed(long);
                self.out.separate();
                self.out.part(Role::Address, |text| text.push_hex(address));
            }
            "i32" => self.decimal(bits(prefix, 0, 16) << 16 | bits(self.word, 0, 16)),
            _ => return None,
        }
        Some(())
    }

    /// The three parts of a 16-bit displacement.
    fn split_displacement(&self) -> u32 {
        bits(self.word, 6, 10) << 6 | self.field(16) << 1 | self.word & 1
    }

    /// The low 32 bits, or the whole address of a 64-bit profile.
    fn wrap(&self, address: u64) -> u64 {
        if self.isa & WIDE != 0 {
            address
        } else {
            address & 0xffff_ffff
        }
    }

    /// The target of a branch: relative, or absolute with the AA bit.
    fn go(&mut self, kind: Kind, distance: i64) {
        let base = if self.word & 2 != 0 { 0 } else { self.address };
        let address = self.wrap(base.wrapping_add_signed(distance));
        self.out.branch(kind, address);
    }

    fn branch(&mut self) -> Known {
        let name = ["b", "bl", "ba", "bla"][self.word as usize & 3];
        self.out.start(4, name);
        let kind = if self.word & 1 != 0 {
            Kind::Call
        } else {
            Kind::Jump
        };
        self.go(kind, signed(self.word & !3, 26));
        Some(())
    }

    fn branch_conditional(&mut self) -> Known {
        let distance = signed(self.word & !3, 16);
        let suffix = ["", "l", "a", "la"][self.word as usize & 3];
        self.condition(&["", suffix], true, distance < 0)?;
        let kind = match (self.word & 1 != 0, self.field(21) & 20 == 20) {
            (true, _) => Kind::Call,
            (false, true) => Kind::Jump,
            (false, false) => Kind::Branch,
        };
        self.go(kind, distance);
        Some(())
    }

    /// A branch to the link register, the count register or the target
    /// address register.
    fn branch_register(&mut self, register: &'static str) -> Known {
        let hint = bits(self.word, 11, 2);
        self.require(bits(self.word, 13, 3) == 0)?;
        let link = if self.word & 1 != 0 { "l" } else { "" };
        if self.field(21) == 20 && self.field(16) == 0 {
            self.out.start_with(4, &["b", register, link]);
        } else {
            self.condition(&[register, link], register != "ctr", false)?;
            // The hint must not look like the number of a condition field.
            if hint != 0 && self.field(21) & 20 == 4 && self.field(16) < 4 {
                self.numbered("cr", 0);
            }
        }
        if hint != 0 {
            self.decimal(hint);
        }
        Some(())
    }

    /// The mnemonic of a conditional branch and the operands in front of its
    /// address. `counts` allows the names of branches that count down.
    fn condition(&mut self, end: &[&str; 2], counts: bool, backward: bool) -> Known {
        let (options, bit) = (self.field(21), self.field(16));
        let always = options & 16 != 0;
        let uses_counter = options & 4 == 0;
        // Bits that the instruction ignores must be zero.
        self.require(!always || uses_counter || options == 20)?;
        // The `a` and `t` bits of a static prediction. The first processors
        // had one bit, which reverses their own prediction by the direction.
        let hint = match (always, uses_counter) {
            (true, false) | (false, true) => 0,
            (true, true) => options >> 2 & 2 | options & 1,
            (false, false) => options & 3,
        };
        let reversed = if !always && uses_counter {
            options & 1 != 0
        } else {
            hint == 1
        };
        let sign = match hint {
            2 => "-",
            3 => "+",
            _ if !reversed || self.isa & WIDE != 0 => "",
            _ if backward => "-",
            _ => "+",
        };
        let counter = match (uses_counter, options & 2 != 0) {
            (false, _) => "",
            (true, false) => "dnz",
            (true, true) => "dz",
        };
        if always && (!uses_counter || bit != 0) || uses_counter && !counts {
            let [register, link] = *end;
            self.out.start_with(4, &["bc", register, link, sign]);
            self.decimal(options);
            self.condition_bit(bit);
            return Some(());
        }
        let holds = options & 8 != 0;
        let test = match (always, uses_counter, holds) {
            (true, ..) => "",
            (_, true, true) => "t",
            (_, true, false) => "f",
            (_, false, true) => ["lt", "gt", "eq", "so"][bit as usize % 4],
            (_, false, false) => ["ge", "le", "ne", "ns"][bit as usize % 4],
        };
        self.out
            .start_with(4, &["b", counter, test, end[0], end[1], sign]);
        if !always && uses_counter {
            self.condition_bit(bit);
        } else if bit >= 4 {
            self.numbered("cr", bit / 4);
        }
        Some(())
    }

    /// `mfspr` and `mtspr`, whose usual registers have mnemonics.
    fn special(&mut self, write: bool) -> Known {
        let number = self.field(16) | self.field(11) << 5;
        let (start, other) = if write {
            ("mt", "mtspr")
        } else {
            ("mf", "mfspr")
        };
        let register = self.field(21);
        let named = names::special(number, write, self.isa);
        match named {
            Some((name, _)) => self.out.start_with(4, &[start, name]),
            None => self.out.start(4, other),
        }
        if !write {
            self.general(register);
        }
        match named {
            Some((_, Some(index))) => self.decimal(index),
            Some((_, None)) => {}
            None => self.decimal(number),
        }
        if write {
            self.general(register);
        }
        Some(())
    }
}

/// The low bit and the size of a token such as `u16.5`.
fn number(token: &str) -> Option<(u32, u32)> {
    let (low, count) = token.get(1..)?.split_once('.')?;
    Some((low.parse().ok()?, count.parse().ok()?))
}
