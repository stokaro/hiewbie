//! Tolerant header inspection for F8 (UX register HDR-05, #1037).
//!
//! Strict parsing gives an executable its addresses, mappings, entry and
//! tables, and refuses the whole image when one part fails. When strict
//! parsing refuses a file whose signature it recognized, this reads the fixed
//! header fields that the file stores, marks the bytes it does not store, and
//! checks each stored value on its own. Nothing here maps an address; a
//! missing byte is never read as zero.

use super::{Endian, FileRange};
use crate::FileOffset;

/// How much of one header field is stored, and whether it passes its check.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum FieldState {
    /// Every byte is stored and the value passes its check.
    Available,
    /// Some of its bytes are past the end of the file.
    Incomplete,
    /// None of its bytes are stored.
    Unavailable,
    /// Every byte is stored, but the value fails a check.
    Invalid(&'static str),
}

/// One fixed header field as the file stores it.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct InspectedField {
    /// The name the strict parser gives the field, such as `TE.Machine`.
    pub name: String,
    /// Where the field is, or would be, in the file.
    pub range: FileRange,
    /// The bytes in file order; `None` for a byte past the end of the file.
    pub bytes: Vec<Option<u8>>,
    pub endian: Endian,
    pub state: FieldState,
}

impl InspectedField {
    pub(super) fn new(name: String, offset: u64, bytes: Vec<Option<u8>>, endian: Endian) -> Self {
        let stored = bytes.iter().filter(|byte| byte.is_some()).count();
        let state = match stored {
            0 => FieldState::Unavailable,
            count if count < bytes.len() => FieldState::Incomplete,
            _ => FieldState::Available,
        };
        Self {
            name,
            range: FileRange {
                offset: FileOffset::new(offset),
                len: bytes.len() as u64,
            },
            bytes,
            endian,
            state,
        }
    }

    /// The value, when every byte is stored.
    #[must_use]
    pub fn value(&self) -> Option<u64> {
        if self.bytes.len() > 8 {
            return None;
        }
        let mut value = 0_u64;
        let mut push = |byte: Option<u8>| -> Option<()> {
            value = (value << 8) | u64::from(byte?);
            Some(())
        };
        match self.endian {
            Endian::Little => self.bytes.iter().rev().try_for_each(|byte| push(*byte))?,
            Endian::Big => self.bytes.iter().try_for_each(|byte| push(*byte))?,
        }
        Some(value)
    }

    /// Hex digits, most significant byte first, with `??` for each byte
    /// past the end of the file.
    #[must_use]
    pub fn hex(&self) -> String {
        let digits = |byte: &Option<u8>| byte.map_or_else(|| "??".into(), |b| format!("{b:02X}"));
        match self.endian {
            Endian::Little => self.bytes.iter().rev().map(digits).collect(),
            Endian::Big => self.bytes.iter().map(digits).collect(),
        }
    }

    /// Whether the value is stored completely, valid or not.
    #[must_use]
    pub fn is_stored(&self) -> bool {
        matches!(self.state, FieldState::Available | FieldState::Invalid(_))
    }

    /// Mark a stored value that fails a check. A field with missing bytes
    /// keeps its state: its value is not known.
    pub(super) fn reject(&mut self, reason: &'static str) {
        if self.state == FieldState::Available {
            self.state = FieldState::Invalid(reason);
        }
    }
}

/// What tolerant inspection read from a recognized header that strict
/// parsing refused.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct HeaderInspection {
    /// Why strict parsing refused the image.
    pub problem: String,
    /// The fixed fields in file order, with section headers after the
    /// header.
    pub fields: Vec<InspectedField>,
    /// The file offset of the entry point, when the header fields that
    /// locate it are valid and it falls inside the file.
    pub entry: Option<FileOffset>,
    /// Why there is no entry offset.
    pub entry_problem: Option<&'static str>,
}

impl HeaderInspection {
    #[must_use]
    pub fn field(&self, name: &str) -> Option<&InspectedField> {
        self.fields.iter().find(|field| field.name == name)
    }

    pub(super) fn field_mut(&mut self, name: &str) -> Option<&mut InspectedField> {
        self.fields.iter_mut().find(|field| field.name == name)
    }

    /// The value of a field that is stored and passes its check.
    #[must_use]
    pub fn valid(&self, name: &str) -> Option<u64> {
        self.field(name)
            .filter(|field| field.state == FieldState::Available)
            .and_then(InspectedField::value)
    }

    /// The first stored value that fails its check, with the reason.
    #[must_use]
    pub fn first_invalid(&self) -> Option<(&str, &'static str)> {
        self.fields.iter().find_map(|field| match field.state {
            FieldState::Invalid(reason) => Some((field.name.as_str(), reason)),
            _ => None,
        })
    }
}
