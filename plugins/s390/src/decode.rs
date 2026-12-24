//! S/390 and z/Architecture instructions in the syntax of GNU objdump,
//! written from the z/Architecture Principles of Operation (SA22-7832).

use hiewbie_decoder_guest::{Code, Instruction, Kind, Role};

// The path also holds where another crate includes this file.
#[path = "table.rs"]
mod table;

/// The order of the `cpu=` lines of the manifest: the newest processor first,
/// and ESA/390 last.
const PROCESSORS: [Since; 11] = [
    Since::Z17,
    Since::Z16,
    Since::Z15,
    Since::Z14,
    Since::Z13,
    Since::ZEC12,
    Since::Z196,
    Since::Z10,
    Since::Z9,
    Since::Z990,
    Since::Z900,
];
const ESA: usize = PROCESSORS.len();

/// The first processor with an instruction.
#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub enum Since {
    Z900,
    Z990,
    Z9,
    Z10,
    Z196,
    ZEC12,
    Z13,
    Z14,
    Z15,
    Z16,
    Z17,
}

/// An element size of the vector instructions, by the value of its mask.
#[derive(Clone, Copy, Debug)]
pub enum Element {
    B,
    H,
    F,
    G,
    Q,
}

/// How masks change the mnemonic. A number is the position of a mask in the
/// instruction, in units of four bits. A mask that is part of the mnemonic
/// is not an operand.
#[derive(Clone, Copy, Debug)]
pub enum Rule {
    /// The masks are operands.
    Plain,
    /// A branch on a condition: the name for the condition that is never
    /// true, and the text in front of and behind the other conditions.
    Branch(&'static [&'static str; 3]),
    /// A condition: `locr`, `locrh`, `locrne`.
    Cond(u8),
    /// A condition of the instructions that compare: `crj`, `crjh`, `crjne`.
    Compare(u8),
    /// An element size between two limits: `vab`, `vah`.
    Size(u8, Element, Element),
    /// The same from bytes on, with `hw` for halfwords: `vmlhw`.
    SizeW(u8, Element),
    /// An element size, and `s` when the condition code is set.
    SizeSet(Element, Element),
    /// The element size of a string instruction and the letters for the low
    /// bits of its flags.
    Find(u8, Flags),
    /// A floating-point size, and `w` in place of `v` for one element.
    Float(u8),
    /// The same with the predicate and with `s`: `vfcesb`, `wfkhdbs`.
    FloatCompare,
    /// The same with the sign operation: `vflcsb`, `wflpdb`.
    FloatSign,
    /// A floating-point size of the instructions on one element: `wfcsb`.
    FloatScalar,
    /// The names for the sizes 2, 3 and 4, without the `v` or the `w`.
    Convert(&'static [&'static str; 3]),
    /// `vflls`, `wflls` and `wflld`.
    Lengthen,
    /// The names for the values of a mask from 0 on.
    Named(u8, &'static [&'static str; 7]),
    /// `a` for a rounding mode or an exception mask that is not zero. The
    /// number is the first of the two masks that counts.
    Rounded(u8),
    /// `vzero` and `vone` for the masks 0 and 65535 of `vgbm`.
    Fill,
    /// `t` for the high bit of the third operand of `rnsbg`, and `z` for the
    /// one of the fourth operand of `risbg`.
    Rotate(u8),
}

/// Which letters the flags of a string instruction give.
#[derive(Clone, Copy, Debug)]
pub enum Flags {
    /// `z` and `s`; other bits stay an operand.
    Both,
    /// `z` and `s`, for flags without other bits.
    Exact,
    S,
    Z,
}

/// The conditions of `brc`.
const CONDITIONS: [&str; 16] = [
    "", "o", "h", "nle", "l", "nhe", "lh", "ne", "e", "nlh", "he", "nl", "le", "nh", "no", "",
];
/// The conditions of the instructions that compare, by half of the mask.
const COMPARISONS: [&str; 8] = ["", "h", "l", "ne", "e", "nl", "nh", ""];
const SIZES: [&str; 5] = ["b", "h", "f", "g", "q"];
/// The floating-point formats, by the value of the mask.
const FORMATS: [&str; 5] = ["", "", "sb", "db", "xb"];

/// The masks after the mnemonic took some of them.
#[derive(Default)]
struct Masks {
    /// One bit for each mask that is not an operand.
    hidden: u32,
    /// The position of a mask and the rest of its value.
    rest: Option<(u8, u32)>,
}

impl Masks {
    const fn hide(at: u8) -> Self {
        Self {
            hidden: 1 << at,
            rest: None,
        }
    }

    const fn and(self, at: u8) -> Self {
        Self {
            hidden: self.hidden | 1 << at,
            ..self
        }
    }

    const fn keep(self, at: u8, value: u32) -> Self {
        Self {
            rest: Some((at, value)),
            ..self
        }
    }
}

/// The profile for a file that a `machine=` line claims. A 32-bit file is
/// ESA/390 code, unless its flags ask for the 64-bit registers of
/// z/Architecture.
pub fn profile(format: i32, _subtype: i32, flags: u32, layout: i32) -> i32 {
    match format {
        1 if layout & 1 == 0 && flags & 1 == 0 => ESA as i32,
        1 => 0,
        _ => -1,
    }
}

pub fn decode(code: &Code<'_>, out: &mut Instruction) {
    let length = match code.bytes.first().map_or(0, |first| first >> 6) {
        0 => 2,
        3 => 6,
        _ => 4,
    };
    let Some(bytes) = code.bytes.get(..length) else {
        return out.truncated(code.bytes.len());
    };
    let mut value = 0;
    for (index, &byte) in bytes.iter().enumerate() {
        value |= u64::from(byte) << (56 - 8 * index);
    }
    let known = Fields {
        value,
        length,
        address: code.address,
        processor: match code.profile {
            None => Some(PROCESSORS[0]),
            Some(profile) => PROCESSORS.get(profile).copied(),
        },
        used: 0,
    }
    .decode(out);
    if known.is_none() {
        // Operation code 00 is kept for an intended operation exception.
        if bytes[0] == 0 {
            out.undefined(length);
        } else {
            out.unknown(length);
        }
    }
}

/// `None` is an encoding without an instruction.
type Known = Option<()>;

struct Fields {
    /// The instruction in the high bits.
    value: u64,
    length: usize,
    address: u64,
    /// `None` for ESA/390, which comes before the others.
    processor: Option<Since>,
    /// One bit for each nibble that the instruction uses, the first nibble
    /// in bit 0.
    used: u32,
}

impl Fields {
    fn decode(&mut self, out: &mut Instruction) -> Known {
        let key = self.key();
        let row = table::ROWS
            .binary_search_by_key(&key, |row| row.0)
            .ok()
            .and_then(|index| table::ROWS.get(index))?;
        let &(_, name, operands, rule, since, in_esa) = row;
        if self
            .processor
            .map_or(!in_esa, |processor| processor < since)
        {
            return None;
        }
        // Masks that a later processor added to an instruction.
        let (masks, added) = match rule {
            Rule::Rounded(at) => (at.into()..6, Since::Z196),
            Rule::Named(4, _) => (4..5, Since::Z9),
            _ => (0..0, Since::Z900),
        };
        if self.processor < Some(added) && masks.into_iter().any(|at| self.bits(at, 1) != 0) {
            return None;
        }
        let masks = self.name(name, rule, out).unwrap_or_else(|| {
            out.start(self.length, name);
            Masks::default()
        });
        // `nop` and `nopr` without a target have no operands.
        let operands = match rule {
            Rule::Branch(..) if self.length < 6 && self.value << 8 == 0 => "",
            _ => operands,
        };
        for token in operands.split(',').filter(|token| !token.is_empty()) {
            self.operand(token, &masks, out)?;
        }
        self.reserved_are_zero()
    }

    /// The operation code: the first byte and, by the first byte, the next
    /// byte, the low half of it, or the last byte of six.
    fn key(&mut self) -> u16 {
        let first = self.bits(0, 2) as u16;
        self.used |= 3;
        let second = match first {
            0x01 | 0xb2 | 0xb3 | 0xb9 | 0xe5 => {
                self.used |= 0xc;
                self.bits(2, 2)
            }
            0xa5 | 0xa7 | 0xc0 | 0xc2 | 0xc4 | 0xc6 | 0xc8 | 0xcc => {
                self.used |= 8;
                self.bits(3, 1)
            }
            0xe3 | 0xe6 | 0xe7 | 0xeb | 0xec | 0xed => {
                self.used |= 0xc00;
                self.bits(10, 2)
            }
            _ => 0,
        };
        first << 8 | second as u16
    }

    /// The number in `count` nibbles from nibble `at` on.
    fn bits(&self, at: u32, count: u32) -> u32 {
        (self.value << (4 * at) >> (64 - 4 * count)) as u32
    }

    /// A field that the instruction uses.
    fn field(&mut self, at: u32, count: u32) -> u32 {
        self.used |= ((1 << count) - 1) << at;
        self.bits(at, count)
    }

    fn signed(&mut self, at: u32, count: u32) -> i64 {
        let unused = 32 - 4 * count;
        i64::from((self.field(at, count) << unused) as i32 >> unused)
    }

    /// Whether every other field is zero.
    fn reserved_are_zero(&self) -> Known {
        (0..2 * self.length as u32)
            .filter(|at| self.used & 1 << at == 0)
            .all(|at| self.bits(at, 1) == 0)
            .then_some(())
    }

    /// Write a mnemonic with its masks. `None` leaves the masks as operands
    /// of the plain mnemonic.
    fn name(&mut self, name: &str, rule: Rule, out: &mut Instruction) -> Option<Masks> {
        let mask = |at: u8| self.bits(at.into(), 1);
        let format = |at: u8| {
            FORMATS
                .get(mask(at) as usize)
                .copied()
                .filter(|size| !size.is_empty())
        };
        // One element of the largest format fills a vector register.
        let vector = |size: u8, scalar: u8| match mask(scalar) & 8 {
            0 if mask(size) == 4 => None,
            0 => Some("v"),
            _ => Some("w"),
        };
        let some = |text: &'static str| (!text.is_empty()).then_some(text);
        let rest = |from| name.get(from..);
        let (parts, masks): ([&str; 4], _) = match rule {
            Rule::Plain => return None,
            Rule::Branch(&[never, before, after]) => {
                let masks = Masks::hide(2);
                match mask(2) {
                    0 => ([some(never)?, "", "", ""], masks),
                    condition => {
                        let condition = CONDITIONS[condition as usize & 15];
                        ([before, condition, after, ""], masks)
                    }
                }
            }
            Rule::Cond(at) => {
                let condition = some(CONDITIONS[mask(at) as usize & 15])?;
                ([name, condition, "", ""], Masks::hide(at))
            }
            Rule::Compare(at) if mask(at) & 1 == 0 => {
                let condition = some(COMPARISONS[mask(at) as usize >> 1 & 7])?;
                ([name, condition, "", ""], Masks::hide(at))
            }
            Rule::Compare(_) => return None,
            Rule::Size(at, low, high) => {
                let size = size(mask(at), low, high)?;
                ([name, size, "", ""], Masks::hide(at))
            }
            Rule::SizeW(at, high) => {
                let size = size(mask(at), Element::B, high)?;
                let word = if size == "h" { "w" } else { "" };
                ([name, size, word, ""], Masks::hide(at))
            }
            Rule::SizeSet(low, high) => {
                let size = size(mask(8), low, high)?;
                let set = *["", "s"].get(mask(6) as usize)?;
                ([name, size, set, ""], Masks::hide(8).and(6))
            }
            Rule::Find(at, flags) => {
                let size = size(mask(at), Element::B, Element::F)?;
                let value = mask(6);
                let taken = match flags {
                    Flags::Both => value & 3,
                    Flags::Exact if value < 4 => value,
                    Flags::S if value == 1 => value,
                    Flags::Z if value == 2 => value,
                    _ => 0,
                };
                let zero = if taken & 2 == 0 { "" } else { "z" };
                let set = if taken & 1 == 0 { "" } else { "s" };
                let masks = Masks::hide(at).keep(6, value - taken);
                ([name, zero, size, set], masks)
            }
            Rule::Float(at) if mask(7) & 7 == 0 => {
                let parts = [vector(at, 7)?, rest(1)?, format(at)?, ""];
                (parts, Masks::hide(at).and(7))
            }
            Rule::Float(_) => return None,
            Rule::FloatCompare if mask(7) & 3 == 0 => {
                let set = *["", "s"].get(mask(6) as usize)?;
                let first = match (vector(8, 7)?, mask(7) & 4) {
                    ("v", 0) => "vfc",
                    ("v", _) => "vfk",
                    (_, 0) => "wfc",
                    _ => "wfk",
                };
                let parts = [first, rest(3)?, format(8)?, set];
                (parts, Masks::hide(8).and(7).and(6))
            }
            Rule::FloatSign if mask(7) & 7 == 0 => {
                let (vector, format) = (vector(8, 7)?, format(8)?);
                let masks = Masks::hide(8).and(7);
                match ["flc", "fln", "flp"].get(mask(6) as usize) {
                    Some(sign) => ([vector, sign, format, ""], masks.and(6)),
                    None => ([vector, rest(1)?, format, ""], masks),
                }
            }
            Rule::FloatCompare | Rule::FloatSign => return None,
            Rule::FloatScalar if mask(7) == 0 => {
                ([name, format(8)?, "", ""], Masks::hide(8).and(7))
            }
            Rule::FloatScalar => return None,
            Rule::Convert(names) => {
                let size = mask(8).checked_sub(2)?;
                let name = some(names.get(size as usize)?)?;
                let masks = Masks::hide(8).keep(7, mask(7) & 7);
                ([vector(8, 7)?, name, "", ""], masks)
            }
            Rule::Lengthen => {
                let name = match (mask(8), mask(7)) {
                    (2, 0) => "vflls",
                    (2, 8) => "wflls",
                    (3, 8) => "wflld",
                    _ => return None,
                };
                ([name, "", "", ""], Masks::hide(8).and(7))
            }
            Rule::Named(at, names) => {
                let name = some(names.get(mask(at) as usize)?)?;
                ([name, "", "", ""], Masks::hide(at))
            }
            Rule::Rounded(at) => {
                if (at..6).all(|at| mask(at) == 0) {
                    let masks = Masks::hide(at).and(5);
                    ([name, "", "", ""], masks)
                } else {
                    ([name, "a", "", ""], Masks::default())
                }
            }
            Rule::Fill => {
                let name = match self.bits(4, 4) {
                    0 => "vzero",
                    0xffff => "vone",
                    _ => return None,
                };
                ([name, "", "", ""], Masks::hide(4))
            }
            Rule::Rotate(at) => {
                let bit = self.bits(at.into(), 2);
                if bit & 0x80 == 0 {
                    return None;
                }
                let letter = if at == 4 { "t" } else { "z" };
                let masks = Masks::default().keep(at, bit & 0x7f);
                ([name, letter, "", ""], masks)
            }
        };
        out.start_with(self.length, &parts);
        // A mask in the mnemonic is not a reserved field.
        self.used |= masks.hidden;
        Some(masks)
    }

    /// One operand of a row: a letter, the position of its field in units of
    /// four bits and, for a number, how many of them it has.
    ///
    /// - `r`, `f`, `a`, `c`, `v`: a general, floating-point, access, control
    ///   or vector register;
    /// - `m`: a mask;
    /// - `u`, `i`: an unsigned or a signed number;
    /// - `s`, `S`: an address with a base register, `S` with a long distance;
    /// - `x`, `X`: the same with an index register in the fourth digit;
    /// - `y`: the same with an index vector;
    /// - `l`, `k`: an address with the length in the third or fourth digit;
    /// - `L`: an address with a length in the second byte;
    /// - `g`: an address with a length in the register of the third digit;
    /// - `j`, `J`, `b`, `p`, `w`, `q`: a distance in halfwords to the target
    ///   of a branch, of a branch on the condition in the third digit or of a
    ///   call, to data that the instruction reads or writes, or to an address
    ///   that it only computes;
    /// - `_`: a reserved field that the processor ignores.
    ///
    /// An operand with `?` shows only when it is not zero.
    fn operand(&mut self, token: &str, masks: &Masks, out: &mut Instruction) -> Known {
        let kind = token.as_bytes().first().copied()?;
        let digit = |index| char::from(*token.as_bytes().get(index)?).to_digit(16);
        let at = digit(1)?;
        let count = digit(2).unwrap_or(1);
        let optional = token.ends_with('?');
        match kind {
            b'r' | b'f' | b'a' | b'c' | b'v' => {
                let number = self.register(kind, at);
                // The mask behind an optional register follows it.
                if self.bits(at, 2) != 0 || !optional {
                    out.separate();
                    register(out, kind, number);
                }
            }
            b'm' | b'u' => {
                let value = self.field(at, count);
                let value = match masks.rest {
                    Some((place, rest)) if u32::from(place) == at => rest,
                    _ => value,
                };
                if optional && value != 0 && self.processor.is_none() {
                    return None;
                }
                if masks.hidden & 1 << at == 0 && (value != 0 || !optional) {
                    out.decimal(value.into());
                }
            }
            b'i' => out.decimal(self.signed(at, count)),
            b's' => self.memory(at, Index::None, out),
            b'S' => self.long_memory(at, Index::None, out)?,
            b'x' | b'X' => {
                let index = match self.field(3, 1) {
                    0 => Index::None,
                    number => Index::Register(b'r', number),
                };
                if kind == b'x' {
                    self.memory(at, index, out);
                } else {
                    self.long_memory(at, index, out)?;
                }
            }
            b'y' => {
                let index = Index::Register(b'v', self.register(b'v', 3));
                self.memory(at, index, out);
            }
            b'l' => {
                let length = Index::Length(self.field(2, 1) + 1);
                self.memory(at, length, out);
            }
            b'k' => {
                let length = Index::Length(self.field(3, 1) + 1);
                self.memory(at, length, out);
            }
            b'L' => {
                let length = Index::Length(self.field(2, 2) + 1);
                self.memory(at, length, out);
            }
            b'g' => {
                let length = Index::Register(b'r', self.field(2, 1));
                self.memory(at, length, out);
            }
            b'_' => {
                self.field(at, count);
            }
            _ => {
                let distance = 2 * self.signed(at, count);
                let target = self.address.wrapping_add_signed(distance);
                // ESA/390 addresses have 31 bits.
                let target = match self.processor {
                    None => target & 0x7fff_ffff,
                    Some(_) => target,
                };
                let kind = match (kind, self.bits(2, 1)) {
                    (b'j', _) => Some(Kind::Branch),
                    (b'J', 15) => Some(Kind::Jump),
                    (b'J', 1..) => Some(Kind::Branch),
                    (b'b', _) => Some(Kind::Call),
                    (b'p', _) => Some(Kind::Read),
                    (b'w', _) => Some(Kind::Write),
                    _ => None,
                };
                out.separate();
                out.part(Role::Address, |text| text.push_hex(target));
                if let Some(kind) = kind {
                    out.target(kind, target);
                }
            }
        }
        Some(())
    }

    /// The number of the register at `at`. The tenth digit of a vector
    /// instruction has the high bits of the vector registers.
    fn register(&mut self, kind: u8, at: u32) -> u32 {
        let number = self.field(at, 1);
        if kind != b'v' {
            return number;
        }
        let bit = match at {
            2 => 8,
            3 => 4,
            4 => 2,
            _ => 1,
        };
        self.used |= 1 << 9;
        number | u32::from(self.bits(9, 1) & bit != 0) << 4
    }

    /// An address: the base register at `at` and 12 bits of distance.
    fn memory(&mut self, at: u32, index: Index, out: &mut Instruction) {
        let (base, distance) = (self.field(at, 1), self.field(at + 1, 3));
        address(distance.into(), index, base, out);
    }

    /// An address with a signed distance of 20 bits, the high ones last. The
    /// z990 is the first processor that has the high bits.
    fn long_memory(&mut self, at: u32, index: Index, out: &mut Instruction) -> Known {
        let (base, low) = (self.field(at, 1), self.field(at + 1, 3));
        let high = self.signed(at + 4, 2);
        if high != 0 && self.processor < Some(Since::Z990) {
            return None;
        }
        address(high << 12 | i64::from(low), index, base, out);
        Some(())
    }
}

/// What stands in front of the base register of an address.
enum Index {
    None,
    Register(u8, u32),
    Length(u32),
}

fn register(out: &mut Instruction, kind: u8, number: u32) {
    out.part(Role::Register, |text| {
        text.push("%");
        text.push(match kind {
            b'r' => "r",
            b'f' => "f",
            b'a' => "a",
            b'c' => "c",
            _ => "v",
        });
        text.push_decimal(number.into());
    });
}

/// `distance(index,base)`. The number 0 is no register, and an address
/// without registers has no parentheses.
fn address(distance: i64, index: Index, base: u32, out: &mut Instruction) {
    out.decimal(distance);
    if base == 0 && matches!(index, Index::None) {
        return;
    }
    out.push("(");
    match index {
        Index::None => (),
        Index::Register(kind, number) => {
            register(out, kind, number);
            out.push(",");
        }
        Index::Length(length) => {
            out.part(Role::Immediate, |text| text.push_decimal(length.into()));
            out.push(",");
        }
    }
    match base {
        0 => out.push("0"),
        _ => register(out, b'r', base),
    }
    out.push(")");
}

/// The letter of an element size between two limits.
fn size(mask: u32, low: Element, high: Element) -> Option<&'static str> {
    (low as u32..=high as u32)
        .contains(&mask)
        .then(|| SIZES[mask as usize])
}
