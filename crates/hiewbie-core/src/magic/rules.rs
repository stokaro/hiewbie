//! The rules of the `file(1)` magic database and their order.
//!
//! The syntax is that of `magic(5)`. Parsing, rule strength and the order of
//! rules with equal strength follow `file` 5.48, because the first matching
//! rule decides the answer.

use std::cmp::Reverse;
use std::collections::HashMap;
use std::ops::Range;
use std::sync::OnceLock;

use super::pattern::Pattern;
use super::text::looks_like_text;

/// Bytes of a string value, as in `file`.
pub(super) const VALUE_BYTES: usize = 128;

pub(super) const COMPACT_SPACE: u32 = 1 << 0;
pub(super) const OPTIONAL_SPACE: u32 = 1 << 1;
pub(super) const IGNORE_LOWER: u32 = 1 << 2;
pub(super) const IGNORE_UPPER: u32 = 1 << 3;
pub(super) const OFFSET_AT_START: u32 = 1 << 4;
pub(super) const TEXT_TEST: u32 = 1 << 5;
pub(super) const BINARY_TEST: u32 = 1 << 6;
const LENGTH_1: u32 = 1 << 7;
const LENGTH_2_BIG: u32 = 1 << 8;
const LENGTH_2_LITTLE: u32 = 1 << 9;
const LENGTH_4_BIG: u32 = 1 << 10;
const LENGTH_4_LITTLE: u32 = 1 << 11;
const LENGTH_MASK: u32 = LENGTH_1 | LENGTH_2_BIG | LENGTH_2_LITTLE | LENGTH_4_BIG | LENGTH_4_LITTLE;
/// The same letter counts lines in a `regex` rule.
pub(super) const LINE_COUNT: u32 = LENGTH_4_LITTLE;
const LENGTH_INCLUDES_ITSELF: u32 = 1 << 12;
pub(super) const TRIM: u32 = 1 << 13;
pub(super) const FULL_WORD: u32 = 1 << 14;
/// The only modifier of an `indirect` rule.
pub(super) const RELATIVE: u32 = 1 << 0;

/// Value types, numbered as in `file` because the number takes part in the
/// order of equally strong rules.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[repr(u8)]
pub(super) enum Kind {
    Byte = 1,
    Short = 2,
    Default = 3,
    Long = 4,
    String = 5,
    Date = 6,
    BeShort = 7,
    BeLong = 8,
    BeDate = 9,
    LeShort = 10,
    LeLong = 11,
    LeDate = 12,
    PascalString = 13,
    LocalDate = 14,
    BeLocalDate = 15,
    LeLocalDate = 16,
    Regex = 17,
    BeString16 = 18,
    LeString16 = 19,
    Search = 20,
    MeDate = 21,
    MeLocalDate = 22,
    MeLong = 23,
    Quad = 24,
    LeQuad = 25,
    BeQuad = 26,
    QuadDate = 27,
    LeQuadDate = 28,
    BeQuadDate = 29,
    QuadLocalDate = 30,
    LeQuadLocalDate = 31,
    BeQuadLocalDate = 32,
    Float = 33,
    BeFloat = 34,
    LeFloat = 35,
    Double = 36,
    BeDouble = 37,
    LeDouble = 38,
    BeId3 = 39,
    LeId3 = 40,
    Indirect = 41,
    WindowsDate = 42,
    LeWindowsDate = 43,
    BeWindowsDate = 44,
    Name = 45,
    Use = 46,
    Clear = 47,
    Der = 48,
    Guid = 49,
    LeGuid = 50,
    BeGuid = 51,
    Offset = 52,
    DosDate = 55,
    LeDosDate = 56,
    BeDosDate = 57,
    DosTime = 58,
    LeDosTime = 59,
    BeDosTime = 60,
    Octal = 61,
}

/// The order matters where one name starts with another.
const KINDS: &[(&str, Kind)] = &[
    ("byte", Kind::Byte),
    ("short", Kind::Short),
    ("default", Kind::Default),
    ("long", Kind::Long),
    ("string", Kind::String),
    ("date", Kind::Date),
    ("beshort", Kind::BeShort),
    ("belong", Kind::BeLong),
    ("bedate", Kind::BeDate),
    ("leshort", Kind::LeShort),
    ("lelong", Kind::LeLong),
    ("ledate", Kind::LeDate),
    ("pstring", Kind::PascalString),
    ("ldate", Kind::LocalDate),
    ("beldate", Kind::BeLocalDate),
    ("leldate", Kind::LeLocalDate),
    ("regex", Kind::Regex),
    ("bestring16", Kind::BeString16),
    ("lestring16", Kind::LeString16),
    ("search", Kind::Search),
    ("medate", Kind::MeDate),
    ("meldate", Kind::MeLocalDate),
    ("melong", Kind::MeLong),
    ("quad", Kind::Quad),
    ("lequad", Kind::LeQuad),
    ("bequad", Kind::BeQuad),
    ("qdate", Kind::QuadDate),
    ("leqdate", Kind::LeQuadDate),
    ("beqdate", Kind::BeQuadDate),
    ("qldate", Kind::QuadLocalDate),
    ("leqldate", Kind::LeQuadLocalDate),
    ("beqldate", Kind::BeQuadLocalDate),
    ("float", Kind::Float),
    ("befloat", Kind::BeFloat),
    ("lefloat", Kind::LeFloat),
    ("double", Kind::Double),
    ("bedouble", Kind::BeDouble),
    ("ledouble", Kind::LeDouble),
    ("leid3", Kind::LeId3),
    ("beid3", Kind::BeId3),
    ("indirect", Kind::Indirect),
    ("qwdate", Kind::WindowsDate),
    ("leqwdate", Kind::LeWindowsDate),
    ("beqwdate", Kind::BeWindowsDate),
    ("name", Kind::Name),
    ("use", Kind::Use),
    ("clear", Kind::Clear),
    ("der", Kind::Der),
    ("guid", Kind::Guid),
    ("leguid", Kind::LeGuid),
    ("beguid", Kind::BeGuid),
    ("offset", Kind::Offset),
    ("msdosdate", Kind::DosDate),
    ("lemsdosdate", Kind::LeDosDate),
    ("bemsdosdate", Kind::BeDosDate),
    ("msdostime", Kind::DosTime),
    ("lemsdostime", Kind::LeDosTime),
    ("bemsdostime", Kind::BeDosTime),
    ("octal", Kind::Octal),
];

impl Kind {
    /// The kind with the other byte order, for a `use ^name` call.
    pub(super) const fn flipped(self) -> Self {
        match self {
            Self::BeShort => Self::LeShort,
            Self::LeShort => Self::BeShort,
            Self::BeLong => Self::LeLong,
            Self::LeLong => Self::BeLong,
            Self::BeDate => Self::LeDate,
            Self::LeDate => Self::BeDate,
            Self::BeLocalDate => Self::LeLocalDate,
            Self::LeLocalDate => Self::BeLocalDate,
            Self::BeQuad => Self::LeQuad,
            Self::LeQuad => Self::BeQuad,
            Self::BeQuadDate => Self::LeQuadDate,
            Self::LeQuadDate => Self::BeQuadDate,
            Self::BeQuadLocalDate => Self::LeQuadLocalDate,
            Self::LeQuadLocalDate => Self::BeQuadLocalDate,
            Self::BeWindowsDate => Self::LeWindowsDate,
            Self::LeWindowsDate => Self::BeWindowsDate,
            Self::BeFloat => Self::LeFloat,
            Self::LeFloat => Self::BeFloat,
            Self::BeDouble => Self::LeDouble,
            Self::LeDouble => Self::BeDouble,
            Self::BeDosDate => Self::LeDosDate,
            Self::LeDosDate => Self::BeDosDate,
            Self::BeDosTime => Self::LeDosTime,
            Self::LeDosTime => Self::BeDosTime,
            other => other,
        }
    }

    /// The width of a fixed-size value.
    pub(super) const fn size(self) -> Option<usize> {
        Some(match self {
            Self::Byte => 1,
            Self::Short
            | Self::BeShort
            | Self::LeShort
            | Self::DosDate
            | Self::LeDosDate
            | Self::BeDosDate
            | Self::DosTime
            | Self::LeDosTime
            | Self::BeDosTime => 2,
            Self::Long
            | Self::BeLong
            | Self::LeLong
            | Self::MeLong
            | Self::Date
            | Self::BeDate
            | Self::LeDate
            | Self::MeDate
            | Self::LocalDate
            | Self::BeLocalDate
            | Self::LeLocalDate
            | Self::MeLocalDate
            | Self::Float
            | Self::BeFloat
            | Self::LeFloat
            | Self::BeId3
            | Self::LeId3 => 4,
            Self::Quad
            | Self::BeQuad
            | Self::LeQuad
            | Self::QuadDate
            | Self::BeQuadDate
            | Self::LeQuadDate
            | Self::QuadLocalDate
            | Self::BeQuadLocalDate
            | Self::LeQuadLocalDate
            | Self::WindowsDate
            | Self::BeWindowsDate
            | Self::LeWindowsDate
            | Self::Double
            | Self::BeDouble
            | Self::LeDouble
            | Self::Offset => 8,
            Self::Guid | Self::BeGuid | Self::LeGuid => 16,
            _ => return None,
        })
    }

    const fn is_float(self) -> bool {
        matches!(
            self,
            Self::Float
                | Self::BeFloat
                | Self::LeFloat
                | Self::Double
                | Self::BeDouble
                | Self::LeDouble
        )
    }

    /// Kinds whose modifiers are letters and a range instead of a mask.
    const fn has_string_modifiers(self) -> bool {
        matches!(
            self,
            Self::String
                | Self::PascalString
                | Self::Regex
                | Self::Search
                | Self::Indirect
                | Self::Name
                | Self::Use
                | Self::Octal
        )
    }

    const fn has_string_value(self) -> bool {
        matches!(
            self,
            Self::BeString16
                | Self::LeString16
                | Self::String
                | Self::PascalString
                | Self::Regex
                | Self::Search
                | Self::Name
                | Self::Use
                | Self::Der
                | Self::Octal
        )
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[repr(u8)]
pub(super) enum Operator {
    And = 0,
    Or = 1,
    Xor = 2,
    Add = 3,
    Subtract = 4,
    Multiply = 5,
    Divide = 6,
    Modulo = 7,
}

impl Operator {
    const fn parse(byte: u8) -> Option<Self> {
        Some(match byte {
            b'&' => Self::And,
            b'|' => Self::Or,
            b'^' => Self::Xor,
            b'+' => Self::Add,
            b'-' => Self::Subtract,
            b'*' => Self::Multiply,
            b'/' => Self::Divide,
            b'%' => Self::Modulo,
            _ => return None,
        })
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum Relation {
    Any,
    Equal,
    NotEqual,
    Greater,
    Less,
    AllBits,
    NotAllBits,
}

impl Relation {
    const fn symbol(self) -> u8 {
        match self {
            Self::Any => b'x',
            Self::Equal => b'=',
            Self::NotEqual => b'!',
            Self::Greater => b'>',
            Self::Less => b'<',
            Self::AllBits => b'&',
            Self::NotAllBits => b'^',
        }
    }
}

/// How a rule reads its offset from the file: `(4.l+8)`.
#[derive(Clone, Copy, Debug)]
pub(super) struct Pointer {
    pub(super) kind: Kind,
    pub(super) signed: bool,
    pub(super) inverse: bool,
    pub(super) operator: Operator,
    pub(super) operand: i32,
    /// The operand is itself an offset to read from.
    pub(super) operand_indirect: bool,
    /// The result is relative to the parent rule: `&(...)`.
    pub(super) relative: bool,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum Origin {
    /// The start of the file, or of the part that a `use` rule selected.
    Start,
    /// The start of the file even below a rule that counts from the end.
    ExplicitStart,
    End,
}

#[derive(Clone, Copy, Debug)]
pub(super) struct Mask {
    /// `None` without an operand.
    pub(super) operation: Option<(Operator, u64)>,
    pub(super) inverse: bool,
}

#[derive(Debug)]
pub(super) struct Rule {
    pub(super) level: usize,
    pub(super) origin: Origin,
    pub(super) offset: i64,
    /// The offset counts from the end of the parent's match.
    pub(super) relative: bool,
    pub(super) pointer: Option<Pointer>,
    pub(super) kind: Kind,
    pub(super) unsigned: bool,
    pub(super) mask: Mask,
    pub(super) modifiers: u32,
    pub(super) range: usize,
    pub(super) relation: Relation,
    pub(super) number: u64,
    pub(super) float: f64,
    pub(super) string: Box<[u8]>,
    pub(super) guid: [u8; 16],
    pub(super) no_space: bool,
    pub(super) description: &'static str,
    /// Set for the first rule of an entry: which pass runs it.
    pub(super) for_binary: bool,
    pub(super) for_text: bool,
    pattern: OnceLock<Option<Pattern>>,
}

impl Rule {
    /// The compiled regular expression, or `None` when it is not valid.
    pub(super) fn pattern(&self) -> Option<&Pattern> {
        self.pattern
            .get_or_init(|| Pattern::new(&self.string, self.modifiers & IGNORE_LOWER != 0))
            .as_ref()
    }

    /// Bytes of the length field of a Pascal string.
    pub(super) const fn length_size(&self) -> usize {
        match self.modifiers & LENGTH_MASK {
            LENGTH_1 => 1,
            LENGTH_2_BIG | LENGTH_2_LITTLE => 2,
            _ => 4,
        }
    }

    pub(super) fn pascal_length(&self, value: &[u8; VALUE_BYTES]) -> usize {
        let length = match self.modifiers & LENGTH_MASK {
            LENGTH_1 => u32::from(value[0]),
            LENGTH_2_BIG => u32::from(u16::from_be_bytes([value[0], value[1]])),
            LENGTH_2_LITTLE => u32::from(u16::from_le_bytes([value[0], value[1]])),
            LENGTH_4_BIG => u32::from_be_bytes([value[0], value[1], value[2], value[3]]),
            _ => u32::from_le_bytes([value[0], value[1], value[2], value[3]]),
        } as usize;
        if self.modifiers & LENGTH_INCLUDES_ITSELF == 0 {
            length
        } else {
            // `file` lets a length below its own size wrap to a huge one.
            length.wrapping_sub(self.length_size())
        }
    }

    /// The length of the string value, with the length field of a Pascal
    /// string.
    pub(super) fn value_length(&self) -> usize {
        self.string.len()
            + if self.kind == Kind::PascalString && self.relation != Relation::Any {
                self.length_size()
            } else {
                0
            }
    }

    /// The first bytes of the value, with a zero after it.
    pub(super) fn value_byte(&self, index: usize) -> u8 {
        self.string.get(index).copied().unwrap_or(0)
    }
}

/// A rule at level zero with the rules below it.
#[derive(Debug)]
struct Entry {
    rules: Range<usize>,
    strength: i64,
    factor: Option<(u8, u8)>,
    source: &'static str,
}

#[derive(Debug)]
pub(super) struct Database {
    rules: Vec<Rule>,
    /// Entries in the order in which they are tried.
    order: Vec<Range<usize>>,
    names: HashMap<Box<[u8]>, Range<usize>>,
}

impl Database {
    /// Parses the text form of the database. The second value holds the lines
    /// that are not valid rules; the bundled database has none.
    pub(super) fn parse(text: &'static str) -> (Self, Vec<&'static str>) {
        let mut rules: Vec<Rule> = Vec::new();
        let mut entries: Vec<Entry> = Vec::new();
        let mut rejected = Vec::new();
        let mut source = "";
        // Rules below a rejected first rule have no parent.
        let mut skipping = true;
        for line in text.lines() {
            if let Some(name) = line.strip_prefix("#: ") {
                source = name;
                continue;
            }
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            if let Some(strength) = line.strip_prefix("!:strength") {
                match (parse_strength(strength), entries.last_mut()) {
                    (Some(factor), Some(entry)) if !skipping => entry.factor = Some(factor),
                    _ => rejected.push(line),
                }
                continue;
            }
            match parse_rule(line) {
                Some(rule) if rule.level == 0 => {
                    skipping = false;
                    entries.push(Entry {
                        rules: rules.len()..rules.len() + 1,
                        strength: 0,
                        factor: None,
                        source,
                    });
                    rules.push(rule);
                }
                Some(rule) if !skipping => {
                    rules.push(rule);
                    if let Some(entry) = entries.last_mut() {
                        entry.rules.end = rules.len();
                    }
                }
                other => {
                    if other.is_none() {
                        rejected.push(line);
                        skipping |= !line.starts_with('>');
                    }
                }
            }
        }
        for entry in &mut entries {
            let (for_binary, for_text) = passes(&rules[entry.rules.start]);
            let first = &mut rules[entry.rules.start];
            first.for_binary = for_binary;
            first.for_text = for_text;
            entry.strength = strength(first, entry.factor);
        }
        entries.sort_by_cached_key(|entry| {
            Reverse((
                entry.strength,
                order_key(&rules[entry.rules.start], entry.factor, entry.source),
            ))
        });
        let mut order = Vec::with_capacity(entries.len());
        let mut names = HashMap::new();
        for entry in entries {
            let first = &rules[entry.rules.start];
            if first.kind == Kind::Name {
                names.entry(first.string.clone()).or_insert(entry.rules);
            } else {
                order.push(entry.rules);
            }
        }
        (
            Self {
                rules,
                order,
                names,
            },
            rejected,
        )
    }

    pub(super) fn entries(&self) -> impl Iterator<Item = &[Rule]> {
        self.order.iter().map(|range| &self.rules[range.clone()])
    }

    pub(super) fn named(&self, name: &[u8]) -> Option<&[Rule]> {
        self.names.get(name).map(|range| &self.rules[range.clone()])
    }

    #[cfg(test)]
    pub(super) fn rules(&self) -> &[Rule] {
        &self.rules
    }
}

/// Reads one line from left to right.
struct Cursor {
    line: &'static str,
    at: usize,
}

impl Cursor {
    fn peek(&self) -> u8 {
        self.line.as_bytes().get(self.at).copied().unwrap_or(0)
    }

    fn next(&mut self) -> u8 {
        let byte = self.peek();
        self.at = (self.at + 1).min(self.line.len());
        byte
    }

    fn take(&mut self, byte: u8) -> bool {
        let found = self.peek() == byte;
        if found {
            self.next();
        }
        found
    }

    fn rest(&self) -> &'static [u8] {
        &self.line.as_bytes()[self.at..]
    }

    fn at_end(&self) -> bool {
        self.at == self.line.len()
    }

    fn skip_space(&mut self) {
        while is_space(self.peek()) {
            self.next();
        }
    }

    /// An integer in C notation: decimal, `0x` or a leading zero for octal.
    /// The sign wraps the value, as `strtoull` does.
    fn integer(&mut self) -> Option<u64> {
        self.skip_space();
        let negative = self.take(b'-');
        if !negative {
            self.take(b'+');
        }
        let rest = self.rest();
        let (radix, prefix) = match rest {
            [b'0', b'x' | b'X', digit, ..] if digit.is_ascii_hexdigit() => (16, 2),
            [b'0', ..] => (8, 0),
            _ => (10, 0),
        };
        let digits = rest[prefix..]
            .iter()
            .take_while(|byte| char::from(**byte).is_digit(radix))
            .count();
        let text = self
            .line
            .get(self.at + prefix..self.at + prefix + digits)
            .filter(|text| !text.is_empty())?;
        let value = u64::from_str_radix(text, radix).ok()?;
        self.at += prefix + digits;
        Some(if negative {
            value.wrapping_neg()
        } else {
            value
        })
    }

    /// The C size suffix that a number may carry, which has no meaning here.
    fn skip_size(&mut self) {
        if matches!(self.peek(), b'u' | b'U') {
            self.next();
        }
        if matches!(
            self.peek().to_ascii_lowercase(),
            b'l' | b's' | b'h' | b'b' | b'c'
        ) {
            self.next();
        }
    }

    fn float(&mut self) -> Option<f64> {
        self.skip_space();
        let length = self
            .rest()
            .iter()
            .take_while(|byte| matches!(byte, b'0'..=b'9' | b'.' | b'-' | b'+' | b'e' | b'E'))
            .count();
        let value = self.line.get(self.at..self.at + length)?.parse().ok()?;
        self.at += length;
        Some(value)
    }

    fn guid(&mut self) -> Option<[u8; 16]> {
        let text = self.line.get(self.at..self.at + 36)?;
        let mut fields = text.split('-');
        let mut field = |digits: usize| {
            fields
                .next()
                .filter(|field| field.len() == digits)
                .and_then(|field| u64::from_str_radix(field, 16).ok())
        };
        let mut guid = [0; 16];
        guid[..4].copy_from_slice(&field(8)?.to_le_bytes()[..4]);
        guid[4..6].copy_from_slice(&field(4)?.to_le_bytes()[..2]);
        guid[6..8].copy_from_slice(&field(4)?.to_le_bytes()[..2]);
        guid[8..10].copy_from_slice(&field(4)?.to_be_bytes()[6..]);
        guid[10..].copy_from_slice(&field(12)?.to_be_bytes()[2..]);
        self.at += 36;
        Some(guid)
    }

    /// A string value up to white space, with the escapes of `magic(5)`.
    fn string(&mut self) -> Option<Box<[u8]>> {
        let mut value = Vec::new();
        while !self.at_end() && !is_space(self.peek()) {
            let byte = self.next();
            if byte != b'\\' {
                value.push(byte);
                continue;
            }
            if self.at_end() {
                break;
            }
            value.push(match self.next() {
                b'a' => 7,
                b'b' => 8,
                b'f' => 12,
                b'n' => b'\n',
                b'r' => b'\r',
                b't' => b'\t',
                b'v' => 11,
                digit @ b'0'..=b'7' => {
                    let mut octal = u32::from(digit - b'0');
                    for _ in 0..2 {
                        if !matches!(self.peek(), b'0'..=b'7') {
                            break;
                        }
                        octal = octal << 3 | u32::from(self.next() - b'0');
                    }
                    octal.to_le_bytes()[0]
                }
                b'x' => {
                    let digits = self
                        .rest()
                        .iter()
                        .take(2)
                        .take_while(|byte| byte.is_ascii_hexdigit())
                        .count();
                    let text = self.line.get(self.at..self.at + digits)?;
                    self.at += digits;
                    u8::from_str_radix(text, 16).unwrap_or(b'x')
                }
                other => other,
            });
        }
        (value.len() < VALUE_BYTES).then(|| value.into())
    }

    fn keyword(&mut self, skip: usize) -> Option<Kind> {
        let rest = self.rest().get(skip..)?;
        let (name, kind) = KINDS
            .iter()
            .find(|(name, _)| rest.starts_with(name.as_bytes()))?;
        self.at += skip + name.len();
        Some(*kind)
    }

    /// The Single UNIX Specification names: `d4`, `uC`, `d`.
    fn standard_integer(&mut self) -> Option<Kind> {
        let (kind, length) = match self.rest() {
            [_, b'C', ..] => (Kind::Byte, 2),
            [_, b'S', ..] => (Kind::Short, 2),
            [_, b'I' | b'L', ..] => (Kind::Long, 2),
            [_, b'Q', ..] => (Kind::Quad, 2),
            [_, first, second, ..] if first.is_ascii_digit() && second.is_ascii_digit() => {
                return None;
            }
            [_, b'1', ..] => (Kind::Byte, 2),
            [_, b'2', ..] => (Kind::Short, 2),
            [_, b'4', ..] => (Kind::Long, 2),
            [_, b'8', ..] => (Kind::Quad, 2),
            [_, next, ..] if !next.is_ascii_alphanumeric() => (Kind::Long, 1),
            _ => return None,
        };
        self.at += length;
        Some(kind)
    }

    /// The value type and whether it is unsigned.
    fn kind(&mut self) -> Option<(Kind, bool)> {
        if self.peek() == b'u' {
            if let Some(kind) = self.keyword(1).or_else(|| self.standard_integer()) {
                return Some((kind, true));
            }
        } else if let Some(kind) = self.keyword(0) {
            return Some((kind, false));
        } else if self.peek() == b'd' {
            return self.standard_integer().map(|kind| (kind, false));
        } else if self.peek() == b's' {
            self.next();
            return (!self.peek().is_ascii_alphabetic()).then_some((Kind::String, false));
        }
        self.keyword(0).map(|kind| (kind, false))
    }

    /// The part of an indirect offset after its first number, up to `)`.
    fn pointer(&mut self, relative: bool) -> Option<Pointer> {
        let mut pointer = Pointer {
            kind: Kind::Long,
            signed: false,
            inverse: false,
            operator: Operator::And,
            operand: 0,
            operand_indirect: false,
            relative,
        };
        if matches!(self.peek(), b'.' | b',') {
            pointer.signed = self.next() == b',';
            pointer.kind = match self.next() {
                b'l' => Kind::LeLong,
                b'L' => Kind::BeLong,
                b'm' => Kind::MeLong,
                b'h' | b's' => Kind::LeShort,
                b'H' | b'S' => Kind::BeShort,
                b'c' | b'b' | b'C' | b'B' => Kind::Byte,
                b'e' | b'f' | b'g' => Kind::LeDouble,
                b'E' | b'F' | b'G' => Kind::BeDouble,
                b'i' => Kind::LeId3,
                b'I' => Kind::BeId3,
                b'o' => Kind::Octal,
                b'q' => Kind::LeQuad,
                b'Q' => Kind::BeQuad,
                _ => return None,
            };
        }
        pointer.inverse = self.take(b'~');
        if let Some(operator) = Operator::parse(self.peek()) {
            pointer.operator = operator;
            self.next();
        }
        pointer.operand_indirect = self.take(b'(');
        if self.peek().is_ascii_digit() || self.peek() == b'-' {
            pointer.operand = to_i32(self.integer()?)?;
        }
        (self.take(b')') && (!pointer.operand_indirect || self.take(b')'))).then_some(pointer)
    }

    /// The letters and the range after a string type: `string/16cW`.
    fn modifiers(&mut self, kind: Kind) -> Option<(u32, usize)> {
        let mut modifiers = 0;
        let mut length = if kind == Kind::PascalString {
            LENGTH_1
        } else {
            0
        };
        let mut range = 0;
        while !self.at_end() && !is_space(self.peek()) {
            if self.peek().is_ascii_digit() {
                range = usize::try_from(self.integer()?).ok()?;
                continue;
            }
            let letter = self.next();
            if kind == Kind::Indirect {
                modifiers |= match letter {
                    b'r' => RELATIVE,
                    b'/' => 0,
                    _ => return None,
                };
                continue;
            }
            match letter {
                b'/' => {}
                b'W' => modifiers |= COMPACT_SPACE,
                b'w' => modifiers |= OPTIONAL_SPACE,
                b'c' => modifiers |= IGNORE_LOWER,
                b'C' => modifiers |= IGNORE_UPPER,
                b's' => modifiers |= OFFSET_AT_START,
                b'b' => modifiers |= BINARY_TEST,
                b't' => modifiers |= TEXT_TEST,
                b'T' => modifiers |= TRIM,
                b'f' => modifiers |= FULL_WORD,
                b'l' if kind == Kind::Regex => modifiers |= LINE_COUNT,
                b'B' if kind == Kind::PascalString => length = LENGTH_1,
                b'H' if kind == Kind::PascalString => length = LENGTH_2_BIG,
                b'h' if kind == Kind::PascalString => length = LENGTH_2_LITTLE,
                b'L' if kind == Kind::PascalString => length = LENGTH_4_BIG,
                b'l' if kind == Kind::PascalString => length = LENGTH_4_LITTLE,
                b'J' if kind == Kind::PascalString => modifiers |= LENGTH_INCLUDES_ITSELF,
                _ => return None,
            }
        }
        Some((modifiers | length, range))
    }

    fn relation(&mut self) -> Relation {
        let relation = match self.peek() {
            b'>' => Relation::Greater,
            b'<' => Relation::Less,
            b'&' => Relation::AllBits,
            b'^' => Relation::NotAllBits,
            b'=' => Relation::Equal,
            b'!' => Relation::NotEqual,
            b'x' if self.rest().get(1).is_none_or(|next| is_space(*next)) => Relation::Any,
            _ => return Relation::Equal,
        };
        self.next();
        if !matches!(relation, Relation::NotEqual | Relation::Any) {
            self.take(b'=');
        }
        relation
    }
}

pub(super) const fn is_space(byte: u8) -> bool {
    matches!(byte, b' ' | b'\t' | b'\n' | b'\r' | 11 | 12)
}

fn to_i32(value: u64) -> Option<i32> {
    i32::try_from(value.cast_signed()).ok()
}

/// Extends the sign of a value of `size` bytes unless it is unsigned.
pub(super) const fn extend(value: u64, size: usize, unsigned: bool) -> u64 {
    if unsigned || size >= 8 {
        return value;
    }
    let shift = 64 - 8 * size;
    ((value << shift).cast_signed() >> shift).cast_unsigned()
}

fn parse_strength(text: &'static str) -> Option<(u8, u8)> {
    let mut cursor = Cursor { line: text, at: 0 };
    cursor.skip_space();
    let operator = cursor.next();
    let factor = u8::try_from(cursor.integer()?).ok()?;
    (matches!(operator, b'+' | b'-' | b'*' | b'/') && !(operator == b'/' && factor == 0))
        .then_some((operator, factor))
}

fn parse_rule(line: &'static str) -> Option<Rule> {
    let mut cursor = Cursor { line, at: 0 };
    let mut level = 0;
    while cursor.take(b'>') {
        level += 1;
    }
    let mut relative = cursor.take(b'&');
    let indirect = cursor.take(b'(');
    let mut pointer_relative = false;
    if indirect {
        pointer_relative = relative;
        relative = cursor.take(b'&');
    }
    if level == 0 && (relative || pointer_relative) {
        return None;
    }
    let origin = if cursor.take(b'-') {
        Origin::End
    } else if cursor.take(b'+') {
        Origin::ExplicitStart
    } else {
        Origin::Start
    };
    let offset = i64::from(to_i32(cursor.integer()?)?);
    let pointer = if indirect {
        Some(cursor.pointer(pointer_relative)?)
    } else {
        None
    };
    cursor.skip_space();

    let (kind, unsigned) = cursor.kind()?;
    if kind == Kind::Name && level != 0 {
        return None;
    }
    let size = kind.size().unwrap_or(8);
    let mut mask = Mask {
        operation: None,
        inverse: cursor.take(b'~') && !kind.has_string_modifiers(),
    };
    let mut modifiers = if kind == Kind::PascalString {
        LENGTH_1
    } else {
        0
    };
    let mut range = 0;
    if let Some(operator) = Operator::parse(cursor.peek()) {
        cursor.next();
        if kind.has_string_modifiers() {
            if operator != Operator::Divide {
                return None;
            }
            (modifiers, range) = cursor.modifiers(kind)?;
        } else {
            let operand = extend(cursor.integer().unwrap_or(0), size, unsigned);
            mask.operation = Some((operator, operand));
            cursor.skip_size();
        }
    }
    cursor.skip_space();

    let relation = cursor.relation();
    let (mut number, mut float, mut string, mut guid) = (0, 0.0, Box::default(), [0; 16]);
    if relation != Relation::Any {
        if cursor.at_end() {
            return None;
        }
        if kind.has_string_value() {
            string = cursor.string()?;
        } else if kind.is_float() {
            float = cursor.float()?;
        } else if kind.size() == Some(16) {
            guid = cursor.guid()?;
        } else {
            kind.size()?;
            number = extend(cursor.integer()?, size, unsigned);
            cursor.skip_size();
        }
    }
    cursor.skip_space();
    let no_space = cursor.rest().starts_with(b"\\b") || cursor.peek() == 8;
    if no_space {
        cursor.at += if cursor.peek() == 8 { 1 } else { 2 };
    }
    Some(Rule {
        level,
        origin,
        offset,
        relative,
        pointer,
        kind,
        unsigned,
        mask,
        modifiers,
        range,
        relation,
        number,
        float,
        string,
        guid,
        no_space,
        description: line.get(cursor.at..)?,
        for_binary: false,
        for_text: false,
        pattern: OnceLock::new(),
    })
}

/// Whether an entry runs in the binary pass and in the text pass. Only its
/// first rule decides.
fn passes(first: &Rule) -> (bool, bool) {
    match first.kind {
        Kind::String
        | Kind::PascalString
        | Kind::BeString16
        | Kind::LeString16
        | Kind::Regex
        | Kind::Search => {
            let binary = first.modifiers & BINARY_TEST != 0;
            let text = first.modifiers & TEXT_TEST != 0;
            if binary || text {
                return (binary, text);
            }
            let searched = matches!(first.kind, Kind::Regex | Kind::Search);
            let text = searched && looks_like_text(&first.string);
            (!text, text)
        }
        Kind::Default
        | Kind::Name
        | Kind::Use
        | Kind::Clear
        | Kind::Indirect
        | Kind::BeId3
        | Kind::LeId3 => (false, false),
        _ => (true, false),
    }
}

/// The strength decides the order of the entries: longer and more exact tests
/// come first.
fn strength(rule: &Rule, factor: Option<(u8, u8)>) -> i64 {
    const UNIT: i64 = 10;
    let count = |length: usize| i64::try_from(length).unwrap_or(i64::MAX / 100);
    let length = count(rule.value_length());
    let mut value = 2 * UNIT;
    match rule.kind {
        Kind::String | Kind::PascalString | Kind::Octal => value += length * UNIT,
        Kind::BeString16 | Kind::LeString16 => value += length * UNIT / 2,
        Kind::Search if length > 0 => value += length * (UNIT / length).max(1),
        Kind::Regex => {
            let length = count(literal_length(&rule.string));
            value += length * (UNIT / length).max(1);
        }
        Kind::Der => value += UNIT,
        kind => value += kind.size().map_or(0, |size| count(size) * UNIT),
    }
    match rule.relation {
        _ if rule.kind == Kind::Default => value = 0,
        Relation::Any | Relation::NotEqual => value = 0,
        Relation::Equal => value += UNIT,
        Relation::Greater | Relation::Less => value -= 2 * UNIT,
        Relation::AllBits | Relation::NotAllBits => value -= UNIT,
    }
    if let Some((operator, factor)) = factor {
        let factor = i64::from(factor);
        match operator {
            b'+' => value += factor,
            b'-' => value -= factor,
            b'*' => value *= factor,
            _ => value /= factor,
        }
    }
    // An entry without its own text depends on the rules below it and gets a
    // small bonus.
    value.max(1) + i64::from(rule.description.is_empty())
}

/// The characters of a regular expression that stand for themselves.
fn literal_length(pattern: &[u8]) -> usize {
    let mut length = 0;
    let mut bytes = pattern.iter().copied();
    while let Some(byte) = bytes.next() {
        match byte {
            b'\\' => {
                bytes.next();
                length += 1;
            }
            b'?' | b'*' | b'.' | b'+' | b'^' | b'$' => {}
            b'[' => {
                // The closing bracket counts as one character.
                if bytes.any(|byte| byte == b']') {
                    length += 1;
                }
            }
            b'{' => {
                bytes.any(|byte| byte == b'}');
            }
            _ => length += 1,
        }
    }
    length.max(1)
}

/// `file` compares its rule structures byte by byte when two entries have the
/// same strength. The key holds the same bytes in the same order.
fn order_key(rule: &Rule, factor: Option<(u8, u8)>, source: &str) -> Vec<u8> {
    let pointer = rule.pointer;
    let flags = u16::from(pointer.is_some())
        | u16::from(rule.relative) << 1
        | u16::from(pointer.is_some_and(|pointer| pointer.relative)) << 2
        | u16::from(rule.unsigned) << 3
        | u16::from(rule.no_space) << 4
        | u16::from(rule.for_binary) << 5
        | u16::from(rule.for_text) << 6
        | u16::from(rule.origin == Origin::End) << 7
        | u16::from(rule.origin == Origin::ExplicitStart) << 8;
    let (factor_operator, factor) = factor.unwrap_or((0, 0));
    let mut key = Vec::with_capacity(256);
    key.extend(flags.to_le_bytes());
    key.extend([0, factor, rule.relation.symbol()]);
    key.push(u8::try_from(rule.value_length()).unwrap_or(u8::MAX));
    key.push(rule.kind as u8);
    key.push(pointer.map_or(0, |pointer| pointer.kind as u8));
    key.push(pointer.map_or(0, |pointer| {
        pointer.operator as u8
            | u8::from(pointer.signed) << 5
            | u8::from(pointer.inverse) << 6
            | u8::from(pointer.operand_indirect) << 7
    }));
    key.push(
        rule.mask
            .operation
            .map_or(0, |(operator, _)| operator as u8)
            | u8::from(rule.mask.inverse) << 6,
    );
    key.extend([0, factor_operator]);
    key.extend(&rule.offset.to_le_bytes()[..4]);
    key.extend(pointer.map_or(0, |pointer| pointer.operand).to_le_bytes());
    if rule.kind.has_string_modifiers() {
        key.extend(&(rule.range as u64).to_le_bytes()[..4]);
        key.extend(rule.modifiers.to_le_bytes());
    } else {
        key.extend(
            rule.mask
                .operation
                .map_or(0, |(_, operand)| operand)
                .to_le_bytes(),
        );
    }
    let value = key.len();
    match rule.kind {
        Kind::Float | Kind::BeFloat | Kind::LeFloat => {
            key.extend((rule.float as f32).to_le_bytes());
        }
        Kind::Double | Kind::BeDouble | Kind::LeDouble => key.extend(rule.float.to_le_bytes()),
        Kind::Guid | Kind::BeGuid | Kind::LeGuid => key.extend(rule.guid),
        kind if kind.has_string_value() => key.extend(&*rule.string),
        _ => key.extend(rule.number.to_le_bytes()),
    }
    key.resize(value + VALUE_BYTES, 0);
    if rule.description.is_empty() {
        // An empty description carries the name of its source file.
        key.push(0);
        key.extend(source.bytes());
    } else {
        key.extend(rule.description.bytes().take(63));
    }
    key.resize(value + VALUE_BYTES + 64, 0);
    key
}
