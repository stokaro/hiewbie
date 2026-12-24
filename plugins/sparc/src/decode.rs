//! SPARC V8 and V9 instructions in the syntax of GNU objdump with its
//! synthetic instructions, written from The SPARC Architecture Manual,
//! versions 8 and 9.

use hiewbie_decoder_guest::{Code, Instruction, Kind, Role, Slot};

// The paths also hold where another crate includes this file.
#[path = "names.rs"]
mod names;
#[path = "table.rs"]
mod table;

use names::*;
use table::{V8, V9};

/// The order of the `cpu=` lines of the manifest: V8, V8+ and V9. V8+ is V9
/// with 32-bit addresses.
const SPARC_V8: usize = 0;
const SPARC_V9: usize = 2;

/// Each `machine=` line of the manifest names its profile.
pub fn profile(_format: i32, _subtype: i32, _flags: u32, _layout: i32) -> i32 {
    -1
}

/// `None` is an encoding that the profile does not have. The text written
/// before it is dropped.
type Known = Option<()>;

pub fn decode(code: &Code<'_>, out: &mut Instruction) {
    // Instructions are big-endian in every SPARC file.
    let code = Code {
        big_endian: true,
        ..*code
    };
    let Some(word) = code.word(0) else {
        return out.truncated(code.bytes.len());
    };
    let profile = code.profile.unwrap_or(SPARC_V8);
    let isa = if profile == SPARC_V8 { V8 } else { V9 };
    let mut row = Row {
        word,
        address: code.address,
        isa,
        wide: profile == SPARC_V9,
        out,
    };
    if row.instruction().is_none() {
        out.unknown(4);
    }
    let previous = code
        .before
        .last_chunk()
        .map(|bytes| u32::from_be_bytes(*bytes));
    if let Some(slot) = previous.and_then(|word| delays(word, isa)) {
        out.in_slot(slot);
    }
}

/// The delay slot of the instruction `word`. With the annul bit a conditional
/// branch runs the slot only when it is taken, and a branch that is always or
/// never taken skips it.
fn delays(word: u32, isa: u8) -> Option<Slot> {
    let conditional = match word >> 30 {
        0 => match bits(word, 22, 3) {
            1 | 2 | 5 | 6 if isa != V8 => bits(word, 25, 3) != 0,
            2 | 6 | 7 if isa == V8 => bits(word, 25, 3) != 0,
            3 if isa != V8 && bits(word, 28, 1) == 0 && bits(word, 25, 2) != 0 => true,
            _ => return None,
        },
        1 => return Some(Slot::Always),
        2 if matches!(bits(word, 19, 6), 0x38 | 0x39) => return Some(Slot::Always),
        _ => return None,
    };
    match (bits(word, 29, 1) != 0, conditional) {
        (false, _) => Some(Slot::Always),
        (true, true) => Some(Slot::Conditional),
        (true, false) => None,
    }
}

/// The bits of `value` from `low`, `count` of them.
fn bits(value: u32, low: u32, count: u32) -> u32 {
    value >> low & ((1 << count) - 1)
}

/// A sign-extended field: the low `count` bits of `value`.
fn signed(value: u32, count: u32) -> i64 {
    i64::from((value << (32 - count)) as i32 >> (32 - count))
}

fn name(names: &[&'static str], number: u32) -> Option<&'static str> {
    let name = names.get(number as usize).copied()?;
    (!name.is_empty()).then_some(name)
}

struct Row<'a> {
    word: u32,
    address: u64,
    isa: u8,
    wide: bool,
    out: &'a mut Instruction,
}

impl Row<'_> {
    fn bits(&self, low: u32, count: u32) -> u32 {
        bits(self.word, low, count)
    }

    fn rd(&self) -> u32 {
        self.bits(25, 5)
    }

    fn rs1(&self) -> u32 {
        self.bits(14, 5)
    }

    fn rs2(&self) -> u32 {
        self.bits(0, 5)
    }

    fn immediate(&self) -> bool {
        self.bits(13, 1) != 0
    }

    fn require(&self, condition: bool) -> Known {
        condition.then_some(())
    }

    fn start(&mut self, name: &[&str]) {
        self.out.start_with(4, name);
    }

    fn general(&mut self, number: u32) {
        self.out.register(GENERAL[number as usize & 31]);
    }

    /// objdump writes a number from 10 on in hexadecimal.
    fn number(&mut self, value: i64) {
        if value > 9 {
            self.out.hex(value as u64);
        } else {
            self.out.decimal(value);
        }
    }

    fn part(&mut self, value: i64) {
        self.out.part(Role::Immediate, |text| {
            if value > 9 {
                text.push_hex(value as u64);
            } else {
                text.push_decimal(value);
            }
        });
    }

    /// The second source of most instructions: a register or 13 bits.
    fn source(&mut self) -> Known {
        if self.immediate() {
            self.number(signed(self.word, 13));
            return Some(());
        }
        self.require(self.bits(5, 8) == 0)?;
        self.general(self.rs2());
        Some(())
    }

    /// Whether the second source is `%g0`.
    fn no_source(&self) -> bool {
        self.word & 0x3fff == 0
    }

    /// Whether the second source is `%g0` or 0.
    fn zero_source(&self) -> bool {
        self.word & 0x1fff == 0
    }

    /// `register + register` or `register + number`, without a zero part.
    fn address(&mut self) -> Known {
        let base = GENERAL[self.rs1() as usize];
        let register = |out: &mut Instruction, name| out.part(Role::Register, |out| out.push(name));
        if self.immediate() {
            let offset = signed(self.word, 13);
            if self.rs1() != 0 || offset == 0 {
                register(self.out, base);
            }
            if offset != 0 {
                if self.rs1() != 0 {
                    self.out.push(" + ");
                }
                self.part(offset);
            }
        } else {
            register(self.out, base);
            if self.rs2() != 0 {
                self.out.push(" + ");
                register(self.out, GENERAL[self.rs2() as usize]);
            }
        }
        Some(())
    }

    /// The operand of a load or store, with the address space of the
    /// instructions that have one.
    fn memory(&mut self, space: bool) -> Known {
        // V8 has no register for the number of an address space.
        self.require(if self.immediate() {
            !space || self.isa != V8
        } else {
            space || self.bits(5, 8) == 0
        })?;
        self.out.separate();
        self.out.push("[ ");
        self.address()?;
        self.out.push(" ]");
        if space {
            self.space();
        }
        Some(())
    }

    fn space(&mut self) {
        self.out.push(" ");
        if self.immediate() {
            self.out.part(Role::Register, |out| out.push("%asi"));
            return;
        }
        let space = self.bits(5, 8);
        let known = SPACES.iter().find(|known| known.0 == space);
        match known {
            Some((_, name)) if self.isa != V8 => self.out.push(name),
            _ => {
                self.out.push("(");
                self.out
                    .part(Role::Immediate, |out| out.push_decimal(space.into()));
                self.out.push(")");
            }
        }
    }

    fn float(&mut self, number: u32) {
        self.out.separate();
        self.out.part(Role::Register, |out| {
            out.push("%f");
            out.push_decimal(number.into());
        });
    }

    /// A register of 1, 2 or 4 words. The lowest bit of a longer one is its
    /// highest number bit in V9, and zero in V8.
    fn long_float(&mut self, number: u32, words: u32) -> Known {
        if words == 1 {
            self.float(number);
            return Some(());
        }
        let number = if self.isa == V8 {
            number
        } else {
            number & 30 | (number & 1) << 5
        };
        self.require(number.is_multiple_of(words))?;
        self.float(number);
        Some(())
    }

    fn target(&mut self, kind: Kind, distance: i64) {
        let mut target = self.address.wrapping_add_signed(distance * 4);
        if !self.wide {
            target &= 0xffff_ffff;
        }
        self.out.branch(kind, target);
    }

    fn instruction(&mut self) -> Known {
        match self.word >> 30 {
            0 => self.branch(),
            1 => {
                self.start(&["call"]);
                self.target(Kind::Call, signed(self.word, 30));
                Some(())
            }
            2 => self.arithmetic(),
            _ => self.load_or_store(),
        }
    }

    fn branch(&mut self) -> Known {
        let v8 = self.isa == V8;
        let condition = self.bits(25, 4);
        let annul = if self.bits(29, 1) != 0 { ",a" } else { "" };
        let prediction = if self.bits(19, 1) != 0 { "" } else { ",pn" };
        let kind = if condition == 8 {
            Kind::Jump
        } else {
            Kind::Branch
        };
        let operation = self.bits(22, 3);
        match operation {
            0 => {
                self.require(self.rd() == 0)?;
                self.start(&[if v8 { "unimp" } else { "illtrap" }]);
                self.out.hex(self.bits(0, 22).into());
            }
            4 if self.word == 0x0100_0000 => self.start(&["nop"]),
            4 => {
                self.start(&["sethi"]);
                self.out.separate();
                self.out.push("%hi(");
                let high = u64::from(self.bits(0, 22)) << 10;
                self.out.part(Role::Immediate, |out| out.push_hex(high));
                self.out.push(")");
                self.general(self.rd());
            }
            1 | 5 if !v8 => {
                let (start, names, codes) = if operation == 1 {
                    ("b", &INTEGER, 4)
                } else {
                    ("fb", &FLOAT, 0)
                };
                let codes = name(&CODES, codes + self.bits(20, 2))?;
                // A branch that is never taken fetches its target.
                if operation == 1 && self.bits(19, 11) == 0xd {
                    self.start(&["iprefetch"]);
                } else {
                    self.start(&[start, names[condition as usize], annul, prediction]);
                    self.out.register(codes);
                }
                self.target(kind, signed(self.word, 19));
            }
            3 if !v8 => {
                self.require(self.bits(28, 1) == 0)?;
                let condition = name(&REGISTER, self.bits(25, 3))?;
                self.start(&["br", condition, annul, prediction]);
                self.general(self.rs1());
                let distance = self.bits(20, 2) << 14 | self.bits(0, 14);
                self.target(Kind::Branch, signed(distance, 16));
            }
            2 | 6 => {
                let (start, names) = if operation == 2 {
                    ("b", &INTEGER)
                } else {
                    ("fb", &FLOAT)
                };
                self.start(&[start, names[condition as usize], annul]);
                self.target(kind, signed(self.word, 22));
            }
            7 if v8 => {
                self.start(&["cb", COPROCESSOR[condition as usize], annul]);
                self.target(kind, signed(self.word, 22));
            }
            _ => return None,
        }
        Some(())
    }

    fn arithmetic(&mut self) -> Known {
        let operation = self.bits(19, 6);
        match operation {
            0x25..=0x27 => return self.shift(),
            0x28..=0x2b => return self.read(operation),
            0x30..=0x33 => return self.write(operation),
            0x2c if self.isa != V8 => return self.move_conditional(),
            0x2f if self.isa != V8 => return self.move_register(),
            0x34 | 0x35 => return self.float_operation(operation == 0x35),
            0x38 => return self.jump(),
            0x3a => return self.trap(),
            _ => {}
        }
        let (_, name, _) = *table::ARITHMETIC
            .iter()
            .find(|row| row.0 == operation && row.2 & self.isa != 0)?;
        let (rd, rs1) = (self.rd(), self.rs1());
        match operation {
            // rett, return, flush
            0x39 | 0x3b => {
                self.require(rd == 0)?;
                self.require(self.immediate() || self.bits(5, 8) == 0)?;
                self.start(&[name]);
                if operation == 0x3b && self.isa != V8 {
                    return self.memory(false);
                }
                self.out.separate();
                return self.address();
            }
            0x36 | 0x37 if self.isa == V8 => {
                self.start(&[name]);
                self.out.separate();
                self.out.push("[ ");
                self.out
                    .part(Role::Register, |out| out.push(GENERAL[rs1 as usize]));
                self.out.push(" + ");
                let rs2 = self.rs2();
                self.out
                    .part(Role::Register, |out| out.push(GENERAL[rs2 as usize]));
                self.out.push(" ]");
                self.general(rd);
                return Some(());
            }
            // The fields of these are up to the processor.
            0x36 | 0x37 if !self.immediate() && self.bits(5, 8) != 0 => {
                self.start(&[name]);
                self.out.decimal(self.bits(5, 9).into());
                self.general(rs1);
                self.general(self.rs2());
                self.general(rd);
                return Some(());
            }
            // popc
            0x2e => {
                self.require(rs1 == 0)?;
                self.start(&[name]);
                self.source()?;
                self.general(rd);
                return Some(());
            }
            // save, restore
            0x3c | 0x3d
                if rd == 0
                    && rs1 == 0
                    && (self.no_source() || operation == 0x3d && self.zero_source()) =>
            {
                self.start(&[name]);
                return Some(());
            }
            // done, retry
            0x3e if self.isa != V8 => {
                self.require(self.word & 0x01ff_ffff == 0x01f0_0000)?;
                self.start(&[self::name(&["done", "retry"], rd)?]);
                return Some(());
            }
            _ => {}
        }
        if self.synthetic(operation)? {
            return Some(());
        }
        self.start(&[name]);
        self.general(rs1);
        self.source()?;
        self.general(rd);
        Some(())
    }

    /// The names that objdump gives to some forms of an instruction.
    fn synthetic(&mut self, operation: u32) -> Option<bool> {
        let (rd, rs1, immediate) = (self.rd(), self.rs1(), self.immediate());
        let one = immediate && bits(self.word, 0, 13) == 1 && rd == rs1;
        match operation {
            0x00 | 0x04 | 0x10 | 0x14 if one => {
                self.start(&[match operation {
                    0x00 => "inc",
                    0x04 => "dec",
                    0x10 => "inccc",
                    _ => "deccc",
                }]);
                self.general(rd);
            }
            0x02 if rs1 == 0 && (immediate || rd == 0) && self.zero_source() => {
                self.start(&["clr"]);
                self.general(rd);
            }
            0x02 if rs1 == 0 => {
                self.start(&["mov"]);
                self.source()?;
                self.general(rd);
            }
            0x02 if self.zero_source() => {
                self.start(&["mov"]);
                self.general(rs1);
                self.general(rd);
            }
            0x04 if rs1 == 0 && !immediate => {
                self.start(&["neg"]);
                self.source()?;
                if self.rs2() != rd {
                    self.general(rd);
                }
            }
            0x11 if rd == 0 => {
                self.start(&["btst"]);
                if !immediate {
                    self.general(rs1);
                }
                self.source()?;
                if immediate {
                    self.general(rs1);
                }
            }
            0x12 if rd == 0 && self.zero_source() => {
                self.start(&["tst"]);
                self.general(rs1);
            }
            0x12 if rd == 0 && rs1 == 0 && !immediate => {
                self.start(&["tst"]);
                self.source()?;
            }
            0x14 if rd == 0 => {
                self.start(&["cmp"]);
                self.general(rs1);
                self.source()?;
            }
            _ => return Some(false),
        }
        Some(true)
    }

    fn shift(&mut self) -> Known {
        let (rd, rs1) = (self.rd(), self.rs1());
        let long = self.bits(12, 1) != 0;
        self.require(!long || self.isa != V8)?;
        let name = match (self.bits(19, 6), long) {
            (0x25, false) => "sll",
            (0x26, false) => "srl",
            (0x27, false) => "sra",
            (0x25, true) => "sllx",
            (0x26, true) => "srlx",
            _ => "srax",
        };
        if self.isa != V8 && self.word & 0x3fff == 0 && name != "sll" {
            self.start(&[if name == "srl" { "clruw" } else { "signx" }]);
            self.general(rs1);
            if rs1 != rd {
                self.general(rd);
            }
            return Some(());
        }
        self.start(&[name]);
        self.general(rs1);
        if self.immediate() {
            let count = if long { 6 } else { 5 };
            self.require(self.bits(count, 12 - count) == 0)?;
            self.number(self.bits(0, count).into());
        } else {
            self.require(self.bits(5, 7) == 0)?;
            self.general(self.rs2());
        }
        self.general(rd);
        Some(())
    }

    /// An ancillary state register. The clock and the program counter have
    /// a name only where they are read.
    fn state(&mut self, number: u32, read: bool) {
        if let Some(name) = name(&STATE, number)
            && (number == 0 || self.isa != V8 && (read || !matches!(number, 4 | 5)))
        {
            return self.out.register(name);
        }
        self.out.separate();
        self.out.part(Role::Register, |out| {
            out.push("%asr");
            out.push_decimal(number.into());
        });
    }

    fn read(&mut self, operation: u32) -> Known {
        let (rd, rs1, v8) = (self.rd(), self.rs1(), self.isa == V8);
        match operation {
            0x28 if rs1 == 15 && rd == 0 && self.immediate() && !v8 => return self.barrier(),
            0x28 if rs1 == 15 && rd == 0 => {
                self.require(self.no_source())?;
                self.start(&["stbar"]);
                return Some(());
            }
            0x2b if !v8 => {
                self.require(self.word & 0x3e07_ffff == 0)?;
                self.start(&["flushw"]);
                return Some(());
            }
            _ => {}
        }
        self.require(self.no_source())?;
        match operation {
            0x28 => {
                self.start(&["rd"]);
                self.state(rs1, true);
            }
            0x2a if !v8 => {
                self.start(&["rdpr"]);
                self.out.register(name(&PRIVILEGED, rs1)?);
            }
            _ => {
                self.require(v8 && rs1 == 0)?;
                self.start(&["rd"]);
                self.out
                    .register(name(&["%psr", "%wim", "%tbr"], operation - 0x29)?);
            }
        }
        self.general(rd);
        Some(())
    }

    fn barrier(&mut self) -> Known {
        self.require(self.bits(7, 6) == 0)?;
        self.start(&["membar"]);
        let mask = self.bits(0, 7);
        self.out.separate();
        if mask == 0 {
            self.part(0);
        }
        let mut first = true;
        for (at, name) in BARRIERS.iter().enumerate() {
            if mask >> (6 - at) & 1 != 0 {
                if !first {
                    self.out.push("|");
                }
                self.out.push(name);
                first = false;
            }
        }
        Some(())
    }

    fn write(&mut self, operation: u32) -> Known {
        let (rd, rs1, v8) = (self.rd(), self.rs1(), self.isa == V8);
        let name = match operation {
            0x31 if !v8 => {
                self.require(self.word & 0x0007_ffff == 0)?;
                self.start(&[name(&["saved", "restored"], rd)?]);
                return Some(());
            }
            0x30 if rd == 15 && rs1 == 0 && self.immediate() && !v8 => {
                self.start(&["sir"]);
                self.number(signed(self.word, 13));
                return Some(());
            }
            0x32 if !v8 => {
                self.start(&["wrpr"]);
                name(&PRIVILEGED[..15], rd)?
            }
            0x30 => {
                self.start(&["wr"]);
                ""
            }
            _ => {
                // The LEON processors write a part of the register.
                let part = rd == 1 && operation == 0x31;
                self.require(v8 && (rd == 0 || part))?;
                self.start(&[if part { "pwr" } else { "wr" }]);
                name(&["%psr", "%wim", "%tbr"], operation - 0x31)?
            }
        };
        // objdump leaves out a zero source of the registers of V8 only.
        let (first, second) = if v8 || operation == 0x30 && !matches!(rd, 2 | 3 | 6) {
            (rs1 != 0 || self.zero_source(), !self.zero_source())
        } else if operation == 0x32 {
            (rs1 != 0 || !self.immediate(), !self.no_source())
        } else {
            (true, true)
        };
        if first {
            self.general(rs1);
        }
        if second {
            self.source()?;
        }
        if name.is_empty() {
            self.state(rd, false);
        } else {
            self.out.register(name);
        }
        Some(())
    }

    /// The condition of a move: its name and its condition codes.
    fn condition(&self, codes: u32) -> Option<(&'static str, &'static str)> {
        let condition = self.bits(14, 4) as usize;
        let names = if codes & 4 != 0 { &INTEGER } else { &FLOAT };
        let condition = if condition == 8 {
            "a"
        } else {
            names[condition]
        };
        Some((condition, name(&CODES, codes)?))
    }

    fn move_conditional(&mut self) -> Known {
        let codes = self.bits(18, 1) << 2 | self.bits(11, 2);
        let (condition, codes) = self.condition(codes)?;
        self.start(&["mov", condition]);
        self.out.register(codes);
        if self.immediate() {
            self.number(signed(self.word, 11));
        } else {
            self.require(self.bits(5, 6) == 0)?;
            self.general(self.rs2());
        }
        self.general(self.rd());
        Some(())
    }

    /// The comparison with zero of a move. The branches write `z` and `nz`.
    fn zero_condition(&self) -> Option<&'static str> {
        Some(match name(&REGISTER, self.bits(10, 3))? {
            "z" => "e",
            "nz" => "ne",
            name => name,
        })
    }

    fn move_register(&mut self) -> Known {
        let condition = self.zero_condition()?;
        self.start(&["movr", condition]);
        self.general(self.rs1());
        if self.immediate() {
            self.number(signed(self.word, 10));
        } else {
            self.require(self.bits(5, 5) == 0)?;
            self.general(self.rs2());
        }
        self.general(self.rd());
        Some(())
    }

    fn float_operation(&mut self, compare: bool) -> Known {
        let operation = self.bits(5, 9);
        let (rd, rs1, rs2) = (self.rd(), self.rs1(), self.rs2());
        if !compare {
            let row = table::FLOAT
                .iter()
                .find(|row| row.0 == operation && row.5 & self.isa != 0)?;
            let (_, name, first, second, result, _) = *row;
            self.start(&[name]);
            if first == 0 {
                self.require(rs1 == 0)?;
            } else {
                self.long_float(rs1, first)?;
            }
            self.long_float(rs2, second)?;
            return self.long_float(rd, result);
        }
        let size = |operation: u32| match operation & 3 {
            1 => Some(("s", 1)),
            2 => Some(("d", 2)),
            3 => Some(("q", 4)),
            _ => None,
        };
        if operation >> 4 == 5 && operation & 8 == 0 {
            let (name, words) = size(operation)?;
            self.require(rd < if self.isa == V8 { 1 } else { 4 })?;
            let all = if operation & 4 != 0 { "e" } else { "" };
            self.start(&["fcmp", all, name]);
            if rd != 0 {
                self.out.register(CODES[rd as usize]);
            }
            self.long_float(rs1, words)?;
            return self.long_float(rs2, words);
        }
        self.require(self.isa != V8)?;
        if self.bits(5, 4) & 12 == 4 && self.bits(9, 1) == 0 && self.bits(13, 1) == 0 {
            let (size, words) = size(operation)?;
            let condition = self.zero_condition()?;
            self.start(&["fmovr", size, condition]);
            self.general(rs1);
            self.long_float(rs2, words)?;
            return self.long_float(rd, words);
        }
        self.require(self.bits(18, 1) == 0 && self.bits(7, 4) == 0)?;
        let (size, words) = size(operation)?;
        let (condition, codes) = self.condition(self.bits(11, 3))?;
        self.start(&["fmov", size, condition]);
        self.out.register(codes);
        self.long_float(rs2, words)?;
        self.long_float(rd, words)
    }

    fn jump(&mut self) -> Known {
        self.require(self.immediate() || self.bits(5, 8) == 0)?;
        let rd = self.rd();
        match self.word {
            0x81c7_e008 => self.start(&["ret"]),
            0x81c3_e008 => self.start(&["retl"]),
            _ => {
                self.start(&[match rd {
                    0 => "jmp",
                    15 => "call",
                    _ => "jmpl",
                }]);
                self.out.separate();
                self.address()?;
                if !matches!(rd, 0 | 15) {
                    self.general(rd);
                }
            }
        }
        Some(())
    }

    fn trap(&mut self) -> Known {
        self.require(self.bits(29, 1) == 0)?;
        let (rs1, immediate) = (self.rs1(), self.immediate());
        let condition = self.bits(25, 4) as usize;
        let condition = if condition == 8 {
            "a"
        } else {
            INTEGER[condition]
        };
        self.start(&["t", condition]);
        // V8 has no field for the condition codes.
        let codes = self.bits(11, 2);
        self.require(codes == 0 || codes == 2 && self.isa != V8)?;
        self.require(if immediate {
            self.bits(7, 4) == 0
        } else {
            self.bits(5, 6) == 0
        })?;
        if codes != 0 {
            self.out.register("%xcc");
        }
        self.out.separate();
        if !immediate {
            return self.address();
        }
        if rs1 != 0 {
            self.out
                .part(Role::Register, |out| out.push(GENERAL[rs1 as usize]));
            self.out.push(" + ");
        }
        self.part(self.bits(0, 7).into());
        Some(())
    }

    fn load_or_store(&mut self) -> Known {
        let operation = self.bits(19, 6);
        let rd = self.rd();
        let row = table::MEMORY
            .iter()
            .find(|row| row.0 == operation && row.3 & self.isa != 0)?;
        let (_, name, operands, _) = *row;
        let space =
            operation & 0x10 != 0 && (self.isa != V8 || operation < 0x20 || operation == 0x3c);
        let clear = match operation {
            0x04 => "clr",
            0x05 => "clrb",
            0x06 => "clrh",
            0x0e => "clrx",
            _ => "",
        };
        if rd == 0 && !clear.is_empty() {
            self.start(&[clear]);
            return self.memory(false);
        }
        self.start(&[name]);
        for token in operands.split(',') {
            match token {
                "m" => self.memory(space)?,
                // The compare and swap instructions have no second address.
                "a" => {
                    let normal = (!self.immediate() && self.isa != V8)
                        .then(|| self.bits(5, 8))
                        .and_then(|space| match (operation, space) {
                            (0x3c, 0x80) => Some("cas"),
                            (0x3c, 0x88) => Some("casl"),
                            (_, 0x80) => Some("casx"),
                            (_, 0x88) => Some("casxl"),
                            _ => None,
                        });
                    if let Some(name) = normal {
                        self.start(&[name]);
                    }
                    self.out.separate();
                    self.out.push("[ ");
                    let base = GENERAL[self.rs1() as usize];
                    self.out.part(Role::Register, |out| out.push(base));
                    self.out.push(" ]");
                    if normal.is_none() {
                        self.space();
                    }
                    self.general(self.rs2());
                }
                "d" => self.general(rd),
                "f" => self.float(rd),
                "D" => self.long_float(rd, 2)?,
                "Q" => self.long_float(rd, 4)?,
                "c" => {
                    self.out.separate();
                    self.out.part(Role::Register, |out| {
                        out.push("%c");
                        out.push_decimal(rd.into());
                    });
                }
                "p" => match self::name(&PREFETCH, rd) {
                    Some(function) => self.out.word(function),
                    None => self.out.decimal(rd.into()),
                },
                // The state register: rd 0 is the 32-bit and 1 the 64-bit
                // access of V9.
                "S" if rd != 0 => {
                    self.require(rd == 1 && self.isa != V8)?;
                    let load = operation == 0x21;
                    self.start(&[if load { "ldx" } else { "stx" }]);
                    if load {
                        self.memory(false)?;
                    }
                    self.out.register("%fsr");
                    if !load {
                        self.memory(false)?;
                    }
                    return Some(());
                }
                "S" => self.out.register("%fsr"),
                register => self.out.register(register),
            }
        }
        Some(())
    }
}
