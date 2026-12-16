//! Revision-bound numeric edits for parsed executable header fields.

use std::sync::Arc;

use super::{Editor, IntegerWidth};
use crate::formats::{Endian, HeaderFieldValue};
use crate::{ByteSource, Error, FileOffset};

/// A parsed numeric field tied to its exact logical document revision.
///
/// The target deliberately carries the parser row as well as the byte span and
/// value. Applying it after any edit or interpretation change must fail instead
/// of writing bytes selected from stale metadata.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct HeaderFieldTarget {
    pub index: usize,
    pub offset: FileOffset,
    pub width: IntegerWidth,
    pub order: Endian,
    pub expected: u64,
    pub generation: u64,
}

impl<S: ByteSource> Editor<S> {
    /// Capture one numeric header field without changing cursor or edit state.
    pub fn header_field_target(&self, index: usize) -> Result<HeaderFieldTarget, Error> {
        let image = self.executable().ok_or_else(stale_selection)?;
        if image.nes.is_some() {
            return Err(Error::Unavailable(
                "Use the cartridge header review for supported NES fields or Hex for raw bytes",
            ));
        }
        let field = image.header_field(index).ok_or_else(stale_selection)?;
        let HeaderFieldValue::Number(expected) = field.value else {
            return Err(Error::Unavailable(
                "raw byte header fields must be edited in Hex",
            ));
        };
        let width = width(field.range.len)?;
        Ok(HeaderFieldTarget {
            index,
            offset: field.range.offset,
            width,
            order: image.endian,
            expected,
            generation: self.document.generation(),
        })
    }

    /// Apply one reviewed value as a single pending overwrite.
    ///
    /// Every fallible validation and source read precedes mutation. A successful
    /// changed value enters edit mode; a no-op leaves the previous transaction
    /// state intact.
    pub(super) fn write_header_field(
        &mut self,
        target: HeaderFieldTarget,
        value: u64,
    ) -> Result<(), Error> {
        if self.read_only {
            return Err(Error::ReadOnly);
        }
        if value > maximum(target.width) {
            return Err(Error::InvalidInteger(
                "value does not fit the selected header field",
            ));
        }
        if target.generation != self.document.generation() {
            return Err(stale_selection());
        }

        let current = self
            .executable()
            .filter(|image| image.nes.is_none())
            .and_then(|image| {
                let field = image.header_field(target.index)?;
                Some((image.endian, field.range, field.value))
            })
            .ok_or_else(stale_selection)?;
        if current.0 != target.order
            || current.1.offset != target.offset
            || current.1.len != target.width.bytes() as u64
            || current.2 != HeaderFieldValue::Number(target.expected)
        {
            return Err(stale_selection());
        }

        let mut stored = [0; 8];
        let width = target.width.bytes();
        if self.document.read_at(target.offset, &mut stored[..width])? != width {
            return Err(stale_selection());
        }
        let stored_value = match target.order {
            Endian::Little => u64::from_le_bytes(stored),
            Endian::Big => {
                stored.rotate_right(8 - width);
                u64::from_be_bytes(stored)
            }
        };
        if stored_value != target.expected {
            return Err(stale_selection());
        }

        let bytes = match target.order {
            Endian::Little => value.to_le_bytes(),
            Endian::Big => value.to_be_bytes(),
        };
        let start = if target.order == Endian::Little {
            0
        } else {
            8 - width
        };
        let before = self.document.generation();
        self.document
            .overwrite(target.offset, &bytes[start..start + width])?;
        if self.document.generation() != before {
            self.edit_session.get_or_insert_with(|| Arc::new(()));
            self.insert_mode = false;
        }
        Ok(())
    }
}

fn width(bytes: u64) -> Result<IntegerWidth, Error> {
    match bytes {
        1 => Ok(IntegerWidth::Byte),
        2 => Ok(IntegerWidth::Word),
        4 => Ok(IntegerWidth::Dword),
        8 => Ok(IntegerWidth::Qword),
        _ => Err(Error::Unavailable(
            "this header field width must be edited in Hex",
        )),
    }
}

const fn maximum(width: IntegerWidth) -> u64 {
    match width {
        IntegerWidth::Byte => u8::MAX as u64,
        IntegerWidth::Word => u16::MAX as u64,
        IntegerWidth::Dword => u32::MAX as u64,
        IntegerWidth::Qword => u64::MAX,
    }
}

fn stale_selection() -> Error {
    Error::Analysis("header field selection is stale; reopen the parsed header".into())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Command, Document, Effect, MemorySource};

    fn mz() -> Vec<u8> {
        let mut bytes = vec![0; 0x80];
        bytes[..2].copy_from_slice(b"MZ");
        bytes[2..4].copy_from_slice(&0x80_u16.to_le_bytes());
        bytes[4..6].copy_from_slice(&1_u16.to_le_bytes());
        bytes[8..10].copy_from_slice(&2_u16.to_le_bytes());
        bytes[0x18..0x1a].copy_from_slice(&0x1c_u16.to_le_bytes());
        bytes
    }

    fn editor(read_only: bool) -> Editor<MemorySource> {
        let mut editor = Editor::new(Document::new(MemorySource::new(mz())), read_only);
        editor.refresh_analysis();
        editor
    }

    fn big_endian_macho() -> Editor<MemorySource> {
        let mut bytes = vec![0; 28];
        bytes[..4].copy_from_slice(&0xfeed_face_u32.to_be_bytes());
        bytes[4..8].copy_from_slice(&7_u32.to_be_bytes());
        bytes[8..12].copy_from_slice(&3_u32.to_be_bytes());
        bytes[12..16].copy_from_slice(&1_u32.to_be_bytes());
        let mut editor = Editor::new(Document::new(MemorySource::new(bytes)), false);
        editor.refresh_analysis();
        editor
    }

    fn bytes(editor: &mut Editor<MemorySource>) -> Vec<u8> {
        let mut bytes = vec![0; editor.document().len() as usize];
        editor
            .document_mut()
            .read_at(FileOffset::new(0), &mut bytes)
            .unwrap();
        bytes
    }

    #[test]
    fn reviewed_header_field_is_one_reversible_edit() {
        let mut editor = editor(false);
        let target = editor.header_field_target(1).unwrap();
        let cursor = editor.cursor();

        assert_eq!(
            editor
                .dispatch(Command::WriteHeaderField {
                    target,
                    value: 0x40,
                })
                .unwrap(),
            Effect::None
        );
        assert!(editor.is_editing());
        assert_eq!(editor.cursor(), cursor);
        assert_eq!(editor.document().generation(), target.generation + 1);
        let mut bytes = [0; 2];
        editor
            .document_mut()
            .read_at(target.offset, &mut bytes)
            .unwrap();
        assert_eq!(bytes, 0x40_u16.to_le_bytes());

        editor.dispatch(Command::Undo).unwrap();
        editor
            .document_mut()
            .read_at(target.offset, &mut bytes)
            .unwrap();
        assert_eq!(bytes, 0x80_u16.to_le_bytes());
        editor.dispatch(Command::Redo).unwrap();
        editor
            .document_mut()
            .read_at(target.offset, &mut bytes)
            .unwrap();
        assert_eq!(bytes, 0x40_u16.to_le_bytes());
    }

    #[test]
    fn unchanged_header_value_is_not_an_edit() {
        let mut editor = editor(false);
        let target = editor.header_field_target(1).unwrap();
        let generation = editor.document().generation();
        let cursor = editor.cursor();
        let history = editor.navigation_order();
        let snapshot = bytes(&mut editor);

        editor
            .dispatch(Command::WriteHeaderField {
                target,
                value: target.expected,
            })
            .unwrap();

        assert_eq!(bytes(&mut editor), snapshot);
        assert_eq!(editor.document().generation(), generation);
        assert_eq!(editor.cursor(), cursor);
        assert_eq!(editor.navigation_order(), history);
        assert!(!editor.document().is_dirty());
        assert!(!editor.is_editing());
    }

    #[test]
    fn stale_invalid_and_read_only_attempts_preserve_every_byte() {
        let mut stale = editor(false);
        let target = stale.header_field_target(1).unwrap();
        stale
            .document_mut()
            .overwrite(FileOffset::new(0x40), &[1])
            .unwrap();
        let snapshot = bytes(&mut stale);
        let error = stale
            .dispatch(Command::WriteHeaderField {
                target,
                value: 0x20,
            })
            .unwrap_err();
        assert!(error.to_string().contains("stale"));
        assert_eq!(bytes(&mut stale), snapshot);
        assert!(!stale.is_editing());

        let mut read_only = editor(true);
        let target = read_only.header_field_target(1).unwrap();
        let snapshot = bytes(&mut read_only);
        assert!(matches!(
            read_only.dispatch(Command::WriteHeaderField { target, value: 1 }),
            Err(Error::ReadOnly)
        ));
        assert_eq!(bytes(&mut read_only), snapshot);
        assert!(!read_only.is_editing());

        let mut invalid = editor(false);
        let target = invalid.header_field_target(1).unwrap();
        let snapshot = bytes(&mut invalid);
        assert!(matches!(
            invalid.dispatch(Command::WriteHeaderField {
                target,
                value: 0x1_0000,
            }),
            Err(Error::InvalidInteger(_))
        ));
        assert_eq!(bytes(&mut invalid), snapshot);
        assert!(!invalid.is_editing());

        let mut forged = editor(false);
        let mut target = forged.header_field_target(1).unwrap();
        target.expected ^= 1;
        let snapshot = bytes(&mut forged);
        let error = forged
            .dispatch(Command::WriteHeaderField {
                target,
                value: 0x20,
            })
            .unwrap_err();
        assert!(error.to_string().contains("stale"));
        assert_eq!(bytes(&mut forged), snapshot);
        assert!(!forged.is_editing());
    }

    #[test]
    fn big_endian_field_uses_its_stored_byte_order() {
        let mut editor = big_endian_macho();
        let target = editor.header_field_target(0).unwrap();
        assert_eq!(target.order, Endian::Big);
        assert_eq!(target.offset, FileOffset::new(4));
        assert_eq!(target.expected, 7);

        editor
            .dispatch(Command::WriteHeaderField { target, value: 12 })
            .unwrap();
        let stored = bytes(&mut editor);
        assert_eq!(&stored[4..8], &12_u32.to_be_bytes());
        assert!(editor.is_editing());
    }
}
