//! One record at a time: bytes, word, rule, operations.

use std::fmt::Write;
use std::ops::Range;

use crate::profile::{
    Addresses, Argument, Name, OperationRule, Padding, Profile, TargetKind, TargetRule,
};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Status {
    Decoded,
    /// No rule matches the word.
    Unknown,
    /// The bits above the word are not zero.
    Padding,
    /// The stream ends inside the record.
    Truncated,
}

/// A name, or the field and its value when the table has no entry for it.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum Symbol {
    Known(String),
    Unknown { field: String, value: u64 },
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum Operand {
    Symbol(Symbol),
    Number { value: u64, decimal: bool },
}

/// The one record to which an operation leads.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Target {
    pub kind: TargetKind,
    pub record: u64,
    pub address: u64,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Operation {
    pub name: Symbol,
    pub operands: Vec<Operand>,
    pub infix: bool,
    pub target: Option<Target>,
    /// The operand that selects the target.
    pub target_operand: Option<usize>,
}

/// One record. Its text is made from the fields and is not their source.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Record {
    /// Bytes of the record. Only a truncated one is shorter than the others.
    pub length: usize,
    /// The value of all its bytes. A truncated record has none.
    pub word: Option<u64>,
    pub status: Status,
    /// The logical address, when the profile gives the record exactly one.
    pub address: Option<u64>,
    pub operations: Vec<Operation>,
    pub flags: Vec<String>,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Role {
    Name,
    Symbol,
    Number,
    Target,
}

/// A piece of the text of a record. The rest are separators.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Part {
    pub range: Range<usize>,
    pub role: Role,
    pub target: Option<Target>,
}

impl Profile {
    /// Bytes from one record to the next.
    #[must_use]
    pub const fn stride(&self) -> usize {
        self.layout.bytes
    }

    /// The width of a logical address in hex digits, when the profile has
    /// addresses.
    #[must_use]
    pub fn address_digits(&self) -> Option<usize> {
        let bits = self.addresses.as_ref()?.bits;
        usize::try_from(bits.div_ceil(4)).ok()
    }

    /// Decode the record with this number at the start of `bytes`. `None`
    /// means that there are no bytes.
    #[must_use]
    pub fn decode(&self, number: u64, bytes: &[u8]) -> Option<Record> {
        if bytes.is_empty() {
            return None;
        }
        let address = self
            .addresses
            .as_ref()
            .and_then(|known| known.of_record(number));
        let mut record = Record {
            length: bytes.len().min(self.layout.bytes),
            word: None,
            status: Status::Truncated,
            address,
            operations: Vec::new(),
            flags: Vec::new(),
        };
        let Some(bytes) = bytes.get(..self.layout.bytes) else {
            return Some(record);
        };
        let shift = |word: u64, byte: &u8| word << 8 | u64::from(*byte);
        let stored = if self.layout.big_endian {
            bytes.iter().fold(0, shift)
        } else {
            bytes.iter().rev().fold(0, shift)
        };
        record.word = Some(stored);
        let word = match self.layout.bits {
            64 => stored,
            bits => stored & ((1 << bits) - 1),
        };
        if word != stored && self.layout.padding == Padding::Zero {
            record.status = Status::Padding;
            return Some(record);
        }
        let Some(rule) = self.rules.iter().find(|rule| rule.pattern.matches(word)) else {
            record.status = Status::Unknown;
            return Some(record);
        };
        record.status = Status::Decoded;
        for operation in &rule.operations {
            if operation
                .unless
                .is_none_or(|pattern| !pattern.matches(word))
            {
                record
                    .operations
                    .push(self.operation(operation, word, address));
            }
        }
        for (bit, name) in &rule.flags {
            if word >> bit & 1 != 0 {
                record.flags.push(name.clone());
            }
        }
        Some(record)
    }

    fn operation(&self, rule: &OperationRule, word: u64, address: Option<u64>) -> Operation {
        let target = rule.target.as_ref().and_then(|(kind, target)| {
            let known = self.addresses.as_ref()?;
            let address = self.destination(known, target, word, address)?;
            Some(Target {
                kind: *kind,
                record: known.record_at(address)?,
                address,
            })
        });
        let selector = target
            .and(rule.target.as_ref())
            .map(|(_, target)| target.field());
        Operation {
            name: self.symbol(&rule.name, word),
            operands: rule
                .arguments
                .iter()
                .map(|argument| match argument {
                    Argument::Name(name) => Operand::Symbol(self.symbol(name, word)),
                    Argument::Number { field, decimal } => Operand::Number {
                        value: self.fields[*field].read(word),
                        decimal: *decimal,
                    },
                })
                .collect(),
            infix: rule.infix,
            target,
            target_operand: selector.and_then(|field| {
                rule.arguments
                    .iter()
                    .position(|argument| argument.field() == Some(field))
            }),
        }
    }

    fn destination(
        &self,
        known: &Addresses,
        target: &TargetRule,
        word: u64,
        address: Option<u64>,
    ) -> Option<u64> {
        match target {
            TargetRule::Low { field } => {
                let field = &self.fields[*field];
                // A field that is wider than an address cannot be a part of it.
                let low = 1_u64.checked_shl(field.width())?.checked_sub(1)?;
                (field.width() <= known.bits).then_some(address? & !low | field.read(word))
            }
            TargetRule::Table { field, table } => {
                known.selected(*table, self.fields[*field].read(word))
            }
        }
    }

    fn symbol(&self, name: &Name, word: u64) -> Symbol {
        match name {
            Name::Fixed(text) => Symbol::Known(text.clone()),
            Name::Table { field, table } => {
                let field = &self.fields[*field];
                let value = field.read(word);
                self.tables[*table].1.get(&value).map_or_else(
                    || Symbol::Unknown {
                        field: field.name.clone(),
                        value,
                    },
                    |text| Symbol::Known(text.clone()),
                )
            }
        }
    }
}

impl Record {
    /// The text of a decoded record and its parts, in order. Another record
    /// has a mark and what is known about it.
    #[must_use]
    pub fn text(&self) -> (String, Vec<Part>) {
        let mut text = Text::default();
        let word = self.word.unwrap_or(0);
        match self.status {
            Status::Decoded => {}
            Status::Unknown => {
                let _ = write!(text.text, "#UNK ; word 0x{word:X}");
            }
            Status::Padding => {
                let _ = write!(text.text, "#UNK ; padding is not zero, word 0x{word:X}");
            }
            Status::Truncated => text.text.push_str("#TRUNC"),
        }
        if self.status != Status::Decoded {
            return (text.text, text.parts);
        }
        if self.operations.is_empty() {
            text.text.push_str("(no operation)");
        }
        for (index, operation) in self.operations.iter().enumerate() {
            if index > 0 {
                text.text.push_str(" | ");
            }
            text.operation(operation);
        }
        for flag in &self.flags {
            let _ = write!(text.text, " [{flag}]");
        }
        (text.text, text.parts)
    }
}

#[derive(Default)]
struct Text {
    text: String,
    parts: Vec<Part>,
}

impl Text {
    fn part(&mut self, piece: &str, role: Role, target: Option<Target>) {
        let start = self.text.len();
        self.text.push_str(piece);
        self.parts.push(Part {
            range: start..self.text.len(),
            role,
            target,
        });
    }

    fn operation(&mut self, operation: &Operation) {
        // Without an operand for the target, the name leads there.
        let on_name = operation
            .target
            .filter(|_| operation.target_operand.is_none());
        let operand = |text: &mut Self, index: usize| {
            let target = operation
                .target
                .filter(|_| operation.target_operand == Some(index));
            let (piece, role) = match &operation.operands[index] {
                Operand::Symbol(symbol) => (symbol.to_string(), Role::Symbol),
                Operand::Number {
                    value,
                    decimal: true,
                } => (value.to_string(), Role::Number),
                Operand::Number { value, .. } => (format!("0x{value:X}"), Role::Number),
            };
            text.part(&piece, target.map_or(role, |_| Role::Target), target);
        };
        let name = operation.name.to_string();
        if operation.infix {
            operand(self, 0);
            self.text.push(' ');
            self.part(&name, Role::Name, on_name);
            self.text.push(' ');
            operand(self, 1);
            return;
        }
        self.part(&name, Role::Name, on_name);
        for index in 0..operation.operands.len() {
            self.text.push_str(if index == 0 { " " } else { ", " });
            operand(self, index);
        }
    }
}

impl std::fmt::Display for Symbol {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Known(text) => formatter.write_str(text),
            Self::Unknown { field, value } => write!(formatter, "{field}=0x{value:X}?"),
        }
    }
}
