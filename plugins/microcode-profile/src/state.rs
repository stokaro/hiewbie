//! The bytes that the decoder keeps of a checked profile. The host gives them
//! to every decode call, and reading them takes a small part of the work that
//! the JSON takes.

use std::collections::BTreeMap;

use crate::profile::{
    Addresses, Argument, Field, Layout, Name, OperationRule, Padding, Pattern, Profile, Range,
    Rule, TargetKind, TargetRule,
};

/// A part of a profile in the state.
trait Stored: Sized {
    fn write(&self, out: &mut Vec<u8>);
    fn read(input: &mut &[u8]) -> Option<Self>;
}

/// The parts of a struct in their order.
macro_rules! parts {
    ($($type:ident { $($part:ident),* })*) => {
        $(impl Stored for $type {
            fn write(&self, out: &mut Vec<u8>) {
                $(self.$part.write(out);)*
            }
            fn read(input: &mut &[u8]) -> Option<Self> {
                Some(Self { $($part: Stored::read(input)?),* })
            }
        })*
    };
}

parts! {
    Profile { id, revision, name, layout, fields, tables, rules, addresses }
    Layout { bytes, bits, big_endian, padding }
    Pattern { mask, value }
    Field { name, bits }
    Rule { pattern, operations, flags }
    OperationRule { name, arguments, infix, unless, target }
    Range { record, count, address }
    Addresses { bits, map, tables }
}

impl Stored for u64 {
    /// Seven bits to a byte, the lowest first.
    fn write(&self, out: &mut Vec<u8>) {
        let mut left = *self;
        while left > 0x7f {
            out.push((left & 0x7f) as u8 | 0x80);
            left >>= 7;
        }
        out.push(left as u8);
    }

    fn read(input: &mut &[u8]) -> Option<Self> {
        let mut value = 0;
        for shift in (0..64).step_by(7) {
            let (byte, rest) = input.split_first()?;
            *input = rest;
            value |= Self::from(byte & 0x7f) << shift;
            if byte & 0x80 == 0 {
                return Some(value);
            }
        }
        None
    }
}

macro_rules! numbers {
    ($($type:ty)*) => {
        $(impl Stored for $type {
            fn write(&self, out: &mut Vec<u8>) {
                (*self as u64).write(out);
            }
            fn read(input: &mut &[u8]) -> Option<Self> {
                u64::read(input)?.try_into().ok()
            }
        })*
    };
}

numbers! { u32 usize }

/// A value of an enum without parts as its place in a list.
macro_rules! words {
    ($($type:ty: $($word:expr)*;)*) => {
        $(impl Stored for $type {
            fn write(&self, out: &mut Vec<u8>) {
                [$($word),*].iter().position(|word| word == self).unwrap_or(0).write(out);
            }
            fn read(input: &mut &[u8]) -> Option<Self> {
                [$($word),*].get(usize::read(input)?).copied()
            }
        })*
    };
}

words! {
    bool: false true;
    Padding: Padding::Zero Padding::Ignore;
    TargetKind: TargetKind::Jump TargetKind::Branch TargetKind::Call;
}

impl Stored for String {
    fn write(&self, out: &mut Vec<u8>) {
        self.len().write(out);
        out.extend_from_slice(self.as_bytes());
    }

    fn read(input: &mut &[u8]) -> Option<Self> {
        let length = usize::read(input)?;
        let (text, rest) = input.split_at_checked(length)?;
        *input = rest;
        Some(std::str::from_utf8(text).ok()?.to_owned())
    }
}

impl<A: Stored, B: Stored> Stored for (A, B) {
    fn write(&self, out: &mut Vec<u8>) {
        self.0.write(out);
        self.1.write(out);
    }

    fn read(input: &mut &[u8]) -> Option<Self> {
        Some((A::read(input)?, B::read(input)?))
    }
}

impl<T: Stored> Stored for Option<T> {
    fn write(&self, out: &mut Vec<u8>) {
        self.is_some().write(out);
        if let Some(value) = self {
            value.write(out);
        }
    }

    fn read(input: &mut &[u8]) -> Option<Self> {
        Some(if bool::read(input)? {
            Some(T::read(input)?)
        } else {
            None
        })
    }
}

impl<T: Stored> Stored for Vec<T> {
    fn write(&self, out: &mut Vec<u8>) {
        self.len().write(out);
        for item in self {
            item.write(out);
        }
    }

    fn read(input: &mut &[u8]) -> Option<Self> {
        let count = usize::read(input)?;
        // An item has at least one byte, so a wrong count stops at the end.
        (0..count).map(|_| T::read(input)).collect()
    }
}

impl<T: Stored> Stored for BTreeMap<u64, T> {
    fn write(&self, out: &mut Vec<u8>) {
        self.len().write(out);
        for (key, value) in self {
            key.write(out);
            value.write(out);
        }
    }

    fn read(input: &mut &[u8]) -> Option<Self> {
        Some(Vec::<(u64, T)>::read(input)?.into_iter().collect())
    }
}

impl Stored for Name {
    fn write(&self, out: &mut Vec<u8>) {
        match self {
            Self::Fixed(text) => (0_usize, text.clone()).write(out),
            Self::Table { field, table } => (1_usize, (*field, *table)).write(out),
        }
    }

    fn read(input: &mut &[u8]) -> Option<Self> {
        Some(match usize::read(input)? {
            0 => Self::Fixed(String::read(input)?),
            1 => Self::Table {
                field: usize::read(input)?,
                table: usize::read(input)?,
            },
            _ => return None,
        })
    }
}

impl Stored for Argument {
    fn write(&self, out: &mut Vec<u8>) {
        match self {
            Self::Name(name) => {
                false.write(out);
                name.write(out);
            }
            Self::Number { field, decimal } => (true, (*field, *decimal)).write(out),
        }
    }

    fn read(input: &mut &[u8]) -> Option<Self> {
        Some(if bool::read(input)? {
            Self::Number {
                field: usize::read(input)?,
                decimal: bool::read(input)?,
            }
        } else {
            Self::Name(Name::read(input)?)
        })
    }
}

impl Stored for TargetRule {
    fn write(&self, out: &mut Vec<u8>) {
        let (field, table) = match self {
            Self::Low { field } => (*field, None),
            Self::Table { field, table } => (*field, Some(*table)),
        };
        (field, table).write(out);
    }

    fn read(input: &mut &[u8]) -> Option<Self> {
        let field = usize::read(input)?;
        Some(match Option::read(input)? {
            None => Self::Low { field },
            Some(table) => Self::Table { field, table },
        })
    }
}

impl Profile {
    /// The profile as bytes for [`Self::from_state`].
    #[must_use]
    pub fn state(&self) -> Vec<u8> {
        let mut out = Vec::new();
        self.write(&mut out);
        out
    }

    /// Read what [`Self::state`] wrote.
    #[must_use]
    pub fn from_state(mut state: &[u8]) -> Option<Self> {
        let profile = Self::read(&mut state)?;
        state.is_empty().then_some(profile)
    }
}
