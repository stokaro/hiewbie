//! MIPS instructions in the syntax of GNU objdump: the 32-bit encodings of
//! MIPS I to V, MIPS32 and MIPS64, MIPS16e, and microMIPS.

use hiewbie_decoder_guest::{Code, Instruction, Kind, Role, Slot};

// The paths also hold where another crate includes this file.
#[path = "classic.rs"]
mod classic;
#[path = "isa.rs"]
mod isa;
#[path = "micro.rs"]
mod micro;
#[path = "micro16.rs"]
mod micro16;
#[path = "mips16.rs"]
mod mips16;
#[path = "names.rs"]
mod names;

use isa::*;

/// The first `cpu=` lines of the `mips` decoder are the architectures in the
/// order of their bits in isa.rs.
const MIPS3: usize = 2;
const MIPS4: usize = 3;
const MIPS32R2: usize = 6;
/// The last two are MIPS III and IV in a file of a 32-bit ABI.
const MIPS3_O32: usize = 13;
const MIPS4_O32: usize = 14;
/// The first profile of the other two decoders.
const NARROW: usize = 0;

/// A sign-extended field: the low `bits` of `value`.
fn signed(value: u32, bits: u32) -> i64 {
    i64::from((value << (32 - bits)) as i32 >> (32 - bits))
}

/// The bits of `value` from `low`, `count` of them.
fn bits(value: u32, low: u32, count: u32) -> u32 {
    value >> low & ((1 << count) - 1)
}

/// `None` is an encoding that the profile does not have. The text written
/// before it is dropped.
type Known = Option<()>;

/// Where an instruction format keeps its register fields.
struct Fields {
    s: u32,
    t: u32,
    d: u32,
    fr: u32,
    fs: u32,
    ft: u32,
    fd: u32,
    /// The shift amount.
    amount: u32,
    /// The 10-bit code of the trap instructions and its width.
    trap: (u32, u32),
    /// The select field of coprocessor 0.
    select: u32,
    /// The condition code of a move.
    condition: u32,
    /// The distance unit of branches and jumps, as a shift.
    unit: u32,
    /// Bit 0 of a pointer to code of this format.
    state: u64,
}

const CLASSIC: Fields = Fields {
    s: 21,
    t: 16,
    d: 11,
    fr: 21,
    fs: 11,
    ft: 16,
    fd: 6,
    amount: 6,
    trap: (6, 10),
    select: 0,
    condition: 18,
    unit: 2,
    state: 0,
};

const MICRO: Fields = Fields {
    s: 16,
    t: 21,
    d: 11,
    fr: 6,
    fs: 16,
    ft: 21,
    fd: 11,
    amount: 11,
    trap: (12, 4),
    select: 11,
    condition: 13,
    unit: 1,
    state: 1,
};

/// The low 32 bits, or the whole address of a 64-bit profile.
fn wrap(address: u64, wide: bool) -> u64 {
    if wide { address } else { address & 0xffff_ffff }
}

struct Row<'a, 'b> {
    word: u32,
    address: u64,
    isa: u16,
    /// Addresses have 64 bits, and registers their names in the 64-bit ABIs.
    wide: bool,
    fields: &'a Fields,
    out: &'b mut Instruction,
}

/// The first row that has the encoding on an architecture of `isa`.
fn find(rows: &'static [classic::Row], word: u32, isa: u16) -> Option<&'static classic::Row> {
    rows.iter()
        .find(|row| word & row.0 == row.1 && row.4 & isa != 0)
}

pub fn mips(code: &Code<'_>, out: &mut Instruction) {
    let (isa, wide) = match code.profile {
        Some(MIPS3_O32) => (1 << MIPS3, false),
        Some(MIPS4_O32) => (1 << MIPS4, false),
        Some(at @ ..MIPS3_O32) => (1 << at, WIDE & 1 << at != 0),
        _ => (1 << MIPS32R2, false),
    };
    let Some(word) = code.word(0) else {
        return out.truncated(code.bytes.len());
    };
    let mut row = Row {
        word,
        address: code.address,
        isa,
        wide,
        fields: &CLASSIC,
        out,
    };
    if row.classic().is_none() {
        // A row without a name is an encoding that the manual reserves.
        if find(classic::rows(word), word, isa).is_some_and(|row| row.2.is_empty()) {
            out.undefined(4);
        } else {
            out.unknown(4);
        }
    }
    let previous = code.before.last_chunk::<4>().map(|bytes| {
        if code.big_endian {
            u32::from_be_bytes(*bytes)
        } else {
            u32::from_le_bytes(*bytes)
        }
    });
    if let Some(slot) = previous.and_then(|word| delays(classic::rows(word), word, isa)) {
        out.in_slot(slot);
    }
}

/// The delay slot of the instruction `word`.
fn delays(rows: &'static [classic::Row], word: u32, isa: u16) -> Option<Slot> {
    match find(rows, word, isa)?.2.as_bytes().first()? {
        b'!' => Some(Slot::Always),
        b'?' => Some(Slot::Conditional),
        _ => None,
    }
}

pub fn micromips(code: &Code<'_>, out: &mut Instruction) {
    let wide = code.profile.is_some_and(|profile| profile != NARROW);
    let isa = if wide { D5 } else { R5 };
    let Some(half) = code.half(0) else {
        return out.truncated(code.bytes.len());
    };
    let half = u32::from(half);
    if micro16::is_short(half) {
        if micro16::decode(half, code.address, wide, out).is_none() {
            out.unknown(2);
        }
    } else {
        let Some(low) = code.half(2) else {
            return out.truncated(code.bytes.len());
        };
        let mut row = Row {
            word: half << 16 | u32::from(low),
            address: code.address,
            isa,
            wide,
            fields: &MICRO,
            out,
        };
        if row.micro().is_none() {
            out.unknown(4);
        }
    }
    // Without a known length both readings count: a 16-bit jump is far more
    // frequent than a 32-bit instruction whose low half looks like one.
    let (first, second) = previous(code);
    let long = first.zip(second).is_some_and(|(high, low)| {
        let word = high << 16 | low;
        !micro16::is_short(high) && delays(micro::rows(word), word, isa).is_some()
    });
    let short = second.is_some_and(|half| micro16::is_short(half) && micro16::delays(half));
    let slot = match code.previous {
        Some(4) => long,
        Some(2) => short,
        _ => long || short,
    };
    // Neither microMIPS nor MIPS16e has branch-likely instructions.
    if slot {
        out.in_slot(Slot::Always);
    }
}

/// The two halfwords in front of an instruction.
fn previous(code: &Code<'_>) -> (Option<u32>, Option<u32>) {
    let half = |back: usize| {
        let at = code.before.len().checked_sub(back)?;
        let bytes = code.before.get(at..)?.first_chunk()?;
        Some(u32::from(if code.big_endian {
            u16::from_be_bytes(*bytes)
        } else {
            u16::from_le_bytes(*bytes)
        }))
    };
    (half(4), half(2))
}

pub fn mips16(code: &Code<'_>, out: &mut Instruction) {
    let wide = code.profile.is_some_and(|profile| profile != NARROW);
    let Some(half) = code.half(0) else {
        return out.truncated(code.bytes.len());
    };
    let half = u32::from(half);
    let long = mips16::is_long(half);
    let low = code.half(2).map(u32::from);
    if long && low.is_none() {
        return out.truncated(code.bytes.len());
    }
    let (first, second) = previous(code);
    let long_jump = first.is_some_and(mips16::is_long_jump) && code.previous != Some(2);
    let short_jump = second.is_some_and(mips16::is_short_jump) && code.previous != Some(4);
    let slot = long_jump || short_jump;
    // A PC-relative instruction in a delay slot counts from the jump.
    let base = code.address.wrapping_sub(match (long_jump, short_jump) {
        (true, _) => 4,
        (_, true) => 2,
        _ => 0,
    });
    let known = mips16::decode(half, low.unwrap_or(0), code.address, base, wide, out);
    if known.is_none() {
        out.unknown(if long { 4 } else { 2 });
    }
    if slot {
        out.in_slot(Slot::Always);
    }
}

/// The profile of the `mips` decoder for a file that a `machine=` line
/// claims. The ELF header names the architecture. It has no value for
/// Release 5, whose files say Release 2.
pub fn mips_profile(format: i32, _subtype: i32, flags: u32, layout: i32) -> i32 {
    if format != ELF {
        return -1;
    }
    let profile = match flags >> 28 {
        2 if !new_abi(flags, layout) => MIPS3_O32,
        3 if !new_abi(flags, layout) => MIPS4_O32,
        at @ 0..=5 => at as usize,
        6 => 9,
        7 => 6,
        8 => 10,
        9 => 8,
        10 => 12,
        _ => return -1,
    };
    profile as i32
}

/// The value of `format` for ELF files.
const ELF: i32 = 1;
const EF_MIPS_ABI2: u32 = 0x20;
const EF_MIPS_MICROMIPS: u32 = 0x0200_0000;
/// No code of this decoder is in the file.
const ABSENT: i32 = -2;

/// Whether a file has the n32 or the n64 ABI.
fn new_abi(flags: u32, layout: i32) -> bool {
    layout & 1 != 0 || flags & EF_MIPS_ABI2 != 0
}

/// The profile of the 16-bit decoders: 32 or 64-bit registers.
fn short_profile(flags: u32, layout: i32) -> i32 {
    match flags >> 28 {
        2..=4 => new_abi(flags, layout).into(),
        6 | 8 | 10 => 1,
        _ => 0,
    }
}

pub fn mips16_profile(format: i32, _subtype: i32, flags: u32, layout: i32) -> i32 {
    match format {
        ELF if flags & EF_MIPS_MICROMIPS != 0 => ABSENT,
        ELF => short_profile(flags, layout),
        _ => -1,
    }
}

pub fn micromips_profile(format: i32, _subtype: i32, flags: u32, layout: i32) -> i32 {
    match format {
        ELF if flags & EF_MIPS_MICROMIPS != 0 => short_profile(flags, layout),
        _ => ABSENT,
    }
}

impl Row<'_, '_> {
    fn field(&self, low: u32) -> u32 {
        bits(self.word, low, 5)
    }

    fn classic(&mut self) -> Known {
        if self.isa & R6 != 0 && self.compact().is_some() {
            return Some(());
        }
        if self.word >> 26 == 0x11
            && let Some(done) = self.compare()
        {
            return done;
        }
        let row = find(classic::rows(self.word), self.word, self.isa)?;
        self.write(row)
    }

    fn micro(&mut self) -> Known {
        if self.word >> 26 == 0x15 && bits(self.word, 0, 6) == 0x3c {
            let format = match bits(self.word, 10, 2) {
                0 => "s",
                1 => "d",
                2 => "ps",
                _ => return None,
            };
            if bits(self.word, 12, 1) != 0 {
                return None;
            }
            return self.condition(bits(self.word, 6, 4), format, bits(self.word, 13, 3));
        }
        let row = find(micro::rows(self.word), self.word, self.isa)?;
        self.write(row)
    }

    fn write(&mut self, row: &classic::Row) -> Known {
        let name = row.2.trim_start_matches(['!', '?']);
        if name.is_empty() {
            return None;
        }
        match name.split_once('{') {
            None => self.out.start(4, name),
            Some((name, formats)) => {
                let (letter, format) = match bits(self.word, 21, 5) {
                    16 => ('s', "s"),
                    17 => ('d', "d"),
                    20 => ('w', "w"),
                    22 if self.isa & PAIRED != 0 => ('p', "ps"),
                    _ => return None,
                };
                if !formats.contains(letter) {
                    return None;
                }
                self.out.start_with(4, &[name, format]);
            }
        }
        let mut rest = row.3.as_bytes();
        // An operand is a letter, or `index(base)`.
        while let [letter, tail @ ..] = rest {
            rest = tail;
            match (letter, tail) {
                (b',', _) => {}
                (b't', [b'(', b's', b')', tail @ ..]) => {
                    self.indexed(self.field(self.fields.t));
                    rest = tail;
                }
                (b'(', [b's', b')', tail @ ..]) => {
                    self.out.separate();
                    self.base();
                    rest = tail;
                }
                (letter, _) => self.operand(*letter)?,
            }
        }
        Some(())
    }

    fn general(&mut self, number: u32) {
        self.out.register(names::general(number, self.wide));
    }

    fn base(&mut self) {
        let base = names::general(self.field(self.fields.s), self.wide);
        self.out.push("(");
        self.out.part(Role::Register, |text| text.push(base));
        self.out.push(")");
    }

    fn indexed(&mut self, index: u32) {
        self.out.register(names::general(index, self.wide));
        self.base();
    }

    fn memory(&mut self, offset: i64) {
        let base = names::general(self.field(self.fields.s), self.wide);
        self.out.memory(offset, base);
    }

    /// The address of the instruction after this one, plus `distance`.
    fn relative(&self, distance: i64) -> u64 {
        wrap(
            self.address.wrapping_add(4).wrapping_add_signed(distance),
            self.wide,
        )
    }

    /// The operand of an instruction that goes to `address`.
    fn go(&mut self, kind: Kind, address: u64, state: u64) {
        self.out.separate();
        self.out.part(Role::Address, |text| text.push_hex(address));
        self.out.target(kind, address | state);
    }

    fn branch(&mut self, kind: Kind, bits: u32) {
        let distance = signed(self.word, bits) << self.fields.unit;
        self.go(kind, self.relative(distance), self.fields.state);
    }

    /// A jump inside the region of the instruction after it.
    fn region(&mut self, kind: Kind, unit: u32, state: u64) {
        let size = 26 + unit;
        let region = self.address.wrapping_add(4) >> size << size;
        let index = u64::from(bits(self.word, 0, 26)) << unit;
        self.go(kind, wrap(region | index, self.wide), state);
    }

    fn code(&mut self, low: u32, count: u32) {
        self.out.hex(bits(self.word, low, count).into());
    }

    fn operand(&mut self, letter: u8) -> Known {
        let fields = self.fields;
        let amount = bits(self.word, fields.amount, 5);
        match letter {
            b's' => self.general(self.field(fields.s)),
            b't' => self.general(self.field(fields.t)),
            b'd' => self.general(self.field(fields.d)),
            b'c' => self.general(self.field(6)),
            // The destination is in two fields, which must agree.
            b'U' if self.field(fields.d) == self.field(fields.t) => {
                self.general(self.field(fields.d));
            }
            b'0' => self.general(0),
            b'S' => self.out.register(names::float(self.field(fields.fs))),
            b'T' => self.out.register(names::float(self.field(fields.ft))),
            b'D' => self.out.register(names::float(self.field(fields.fd))),
            b'R' => self.out.register(names::float(self.field(fields.fr))),
            // Registers of the coprocessors.
            b'x' => self.out.register(names::number(self.field(fields.fs))),
            b'8' => self.out.register(names::number(self.field(fields.t))),
            b'y' => self
                .out
                .register(names::float_control(self.field(fields.fs), self.isa)),
            b'v' => self
                .out
                .register(names::hardware(self.field(fields.fs), self.isa)),
            b'z' => {
                let select = bits(self.word, fields.select, 3);
                let (name, select) = names::system(self.field(fields.fs), select, self.isa);
                self.out.register(name);
                if select != 0 {
                    self.out.decimal(select.into());
                }
            }
            b'g' => self.out.decimal(bits(self.word, 0, 3).into()),
            b'l' => {
                let select = bits(self.word, 6, 3);
                if select != 0 {
                    self.out.decimal(select.into());
                }
            }
            // Condition codes of the FPU and of coprocessor 2.
            b'n' => self.condition_code("$fcc", bits(self.word, self.condition_at(), 3)),
            b'N' => self.condition_code("$cc", bits(self.word, 18, 3)),
            b'i' => self.code(0, 16),
            b'j' => self.out.decimal(signed(self.word, 16)),
            b'k' => self.out.decimal(signed(self.word >> 6, 10)),
            b'h' => self.out.hex(amount.into()),
            b'H' => self.out.hex(u64::from(amount) + 32),
            b'r' => self.out.hex(self.field(6).into()),
            b'p' => self.out.hex(u64::from(self.field(6)) + 32),
            // The size of a bit field: of an extract, then of an insert.
            b'e' => self.out.hex(u64::from(self.field(fields.d)) + 1),
            b'E' => self.out.hex(u64::from(self.field(fields.d)) + 33),
            b'f' | b'F' | b'G' => {
                let low = i64::from(self.field(6)) + if letter == b'G' { 32 } else { 0 };
                let high = i64::from(self.field(fields.d)) + if letter == b'f' { 0 } else { 32 };
                let size = u64::try_from(high - low + 1)
                    .ok()
                    .filter(|size| *size > 0)?;
                self.out.hex(size);
            }
            b'1' => self.out.hex(u64::from(bits(self.word, 6, 2)) + 1),
            b'w' => self.out.decimal(bits(self.word, 6, 2).into()),
            b'W' => self.out.decimal(bits(self.word, 6, 3).into()),
            b'2' if fields.unit == 1 => self.code(16, 10),
            b'2' => self.code(6, 20),
            b'3' => self.code(16, 10),
            b'4' => self.code(6, 10),
            b'5' if fields.unit == 1 => self.code(16, 5),
            b'5' => self.code(6, 5),
            b'6' => self.code(fields.trap.0, fields.trap.1),
            b'7' => self.code(if fields.unit == 1 { 21 } else { 16 }, 5),
            b'9' => self.code(6, 19),
            b'u' => self.code(11, 5),
            b'a' if fields.unit == 1 => self.code(3, 23),
            b'a' => self.code(0, 25),
            b'o' => self.memory(signed(self.word, 16)),
            b'm' if fields.unit == 1 => self.memory(signed(self.word, 12)),
            b'm' => self.memory(signed(self.word >> 7, 9)),
            b'q' => {
                // The base is where the other formats keep `d`.
                let base = names::general(self.field(11), self.wide);
                self.out.memory(signed(self.word, 11), base);
            }
            b'b' => self.branch(Kind::Branch, 16),
            b'B' => self.branch(Kind::Jump, 16),
            b'C' => self.branch(Kind::Call, 16),
            b'J' => self.region(Kind::Jump, fields.unit, fields.state),
            b'L' => self.region(Kind::Call, fields.unit, fields.state),
            b'X' => self.region(Kind::Call, 2, fields.state ^ 1),
            b'P' | b'Q' => {
                let doubles = letter == b'Q';
                let (field, unit) = if doubles { (18, 3) } else { (19, 2) };
                let base = if doubles {
                    self.address & !7
                } else {
                    self.address
                };
                let distance = signed(self.word, field) << unit;
                let address = wrap(base.wrapping_add_signed(distance), self.wide);
                self.out.separate();
                self.out.part(Role::Address, |text| text.push_hex(address));
                // `lapc` gives the address and reads nothing.
                if doubles || bits(self.word, 19, 2) != 0 {
                    self.out.target(Kind::Read, address);
                }
            }
            b'A' => {
                // `addiupc`: a register of the 16-bit set and 23 bits.
                self.general(micro16::register(bits(self.word, 23, 3)));
                self.out.register("$pc");
                self.out.decimal(signed(self.word, 23) << 2);
            }
            b'M' => {
                let list = self.field(21);
                let saved = list & 15;
                if list == 0 || saved > 9 {
                    return None;
                }
                micro16::saved(self.out, saved, list & 16 != 0);
            }
            _ => return None,
        }
        Some(())
    }

    fn condition_at(&self) -> u32 {
        // The branches of microMIPS keep it where the classic ones do.
        if self.word >> 26 == 0x10 {
            18
        } else {
            self.fields.condition
        }
    }

    fn condition_code(&mut self, prefix: &str, number: u32) {
        self.out.separate();
        self.out.part(Role::Register, |text| {
            text.push(prefix);
            text.push_decimal(number.into());
        });
    }

    fn condition(&mut self, condition: u32, format: &str, code: u32) -> Known {
        const NAMES: [&str; 16] = [
            "f", "un", "eq", "ueq", "olt", "ult", "ole", "ule", "sf", "ngle", "seq", "ngl", "lt",
            "nge", "le", "ngt",
        ];
        let name = NAMES.get(condition as usize)?;
        self.out.start_with(4, &["c.", name, ".", format]);
        if code != 0 {
            self.condition_code("$fcc", code);
        }
        self.operand(b'S')?;
        self.operand(b'T')
    }

    /// The comparisons of the FPU, or `None` for other instructions.
    fn compare(&mut self) -> Option<Known> {
        let format = bits(self.word, 21, 5);
        if self.isa & R6 != 0 {
            const NAMES: [&str; 32] = [
                "af", "un", "eq", "ueq", "lt", "ult", "le", "ule", "saf", "sun", "seq", "sueq",
                "slt", "sult", "sle", "sule", "", "or", "une", "ne", "", "", "", "", "", "sor",
                "sune", "sne", "", "", "", "",
            ];
            let format = match format {
                20 => "s",
                21 => "d",
                _ => return None,
            };
            if bits(self.word, 5, 1) != 0 {
                return None;
            }
            let name = NAMES[bits(self.word, 0, 5) as usize];
            if name.is_empty() {
                return Some(None);
            }
            self.out.start_with(4, &["cmp.", name, ".", format]);
            self.operand(b'D');
            self.operand(b'S');
            return Some(self.operand(b'T'));
        }
        if bits(self.word, 4, 2) != 3 || bits(self.word, 6, 2) != 0 {
            return None;
        }
        let format = match format {
            16 => "s",
            17 => "d",
            22 if self.isa & PAIRED != 0 => "ps",
            _ => return None,
        };
        let code = bits(self.word, 8, 3);
        if code != 0 && self.isa & SINCE_4_OLD == 0 {
            return Some(None);
        }
        Some(self.condition(bits(self.word, 0, 4), format, code))
    }

    /// The compact branches of Release 6. They have no delay slot, and the
    /// two register fields select the condition.
    fn compact(&mut self) -> Known {
        let (s, t) = (self.field(21), self.field(16));
        let (name, operands) = match (self.word >> 26, s, t) {
            (0x32, ..) => ("bc", 0),
            (0x3a, ..) => ("balc", 1),
            (0x36, 0, _) => ("jrc", 5),
            (0x3e, 0, _) => ("jialc", 6),
            (0x36, ..) => ("beqzc", 4),
            (0x3e, ..) => ("bnezc", 4),
            (0x06 | 0x07 | 0x16 | 0x17, _, 0) => return None,
            (0x06, 0, _) => ("blezalc", 7),
            (0x06, ..) if s == t => ("bgezalc", 7),
            (0x06, ..) => ("bgeuc", 3),
            (0x07, 0, _) => ("bgtzalc", 7),
            (0x07, ..) if s == t => ("bltzalc", 7),
            (0x07, ..) => ("bltuc", 3),
            (0x16, 0, _) => ("blezc", 2),
            (0x16, ..) if s == t => ("bgezc", 2),
            (0x16, ..) => ("bgec", 3),
            (0x17, 0, _) => ("bgtzc", 2),
            (0x17, ..) if s == t => ("bltzc", 2),
            (0x17, ..) => ("bltc", 3),
            (0x08, ..) if s >= t => ("bovc", 3),
            (0x08, 0, _) => ("beqzalc", 7),
            (0x08, ..) => ("beqc", 3),
            (0x18, ..) if s >= t => ("bnvc", 3),
            (0x18, 0, _) => ("bnezalc", 7),
            (0x18, ..) => ("bnec", 3),
            _ => return None,
        };
        let offset = signed(self.word, 16);
        // `jrc` and `jalrc` are the forms without an offset.
        let name = match (operands, offset) {
            (5, distance) if distance != 0 => "jic",
            (6, 0) => "jalrc",
            _ => name,
        };
        self.out.start(4, name);
        match operands {
            0 => self.branch(Kind::Jump, 26),
            1 => self.branch(Kind::Call, 26),
            2 => {
                self.general(t);
                self.branch(Kind::Branch, 16);
            }
            3 => {
                self.general(s);
                self.general(t);
                self.branch(Kind::Branch, 16);
            }
            4 => {
                self.general(s);
                self.branch(Kind::Branch, 21);
            }
            5 | 6 if offset == 0 => self.general(t),
            7 => {
                self.general(t);
                self.branch(Kind::Call, 16);
            }
            _ => {
                self.general(t);
                self.out.decimal(offset);
            }
        }
        Some(())
    }
}
