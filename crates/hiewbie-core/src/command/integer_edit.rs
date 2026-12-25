//! Fixed-width integer edits over the logical Hex document.

use std::num::IntErrorKind;

use super::{Editor, ViewMode};
use crate::{ByteSource, Error, FileOffset, formats::Endian};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum IntegerWidth {
    Byte,
    Word,
    Dword,
    Qword,
}

impl IntegerWidth {
    #[must_use]
    pub const fn bytes(self) -> usize {
        match self {
            Self::Byte => 1,
            Self::Word => 2,
            Self::Dword => 4,
            Self::Qword => 8,
        }
    }

    #[must_use]
    pub const fn bits(self) -> usize {
        self.bytes() * 8
    }

    const fn maximum(self) -> u64 {
        u64::MAX >> (64 - self.bits())
    }

    /// Parse hexadecimal by default, `0x`-prefixed hex, or `t`-suffixed decimal.
    /// An explicit minus sign selects the signed range and yields its bit pattern.
    pub fn parse(self, input: &str) -> Result<u64, Error> {
        let input = input.trim();
        let negative = input.starts_with('-');
        let digits = input.strip_prefix(['-', '+']).unwrap_or(input);
        let (digits, radix) = if let Some(digits) = digits
            .strip_prefix("0x")
            .or_else(|| digits.strip_prefix("0X"))
        {
            (digits, 16)
        } else if let Some(digits) = digits.strip_suffix(['t', 'T']) {
            (digits, 10)
        } else {
            (digits, 16)
        };
        if digits.is_empty() || digits.starts_with(['+', '-']) {
            return Err(Error::InvalidInteger("enter a number"));
        }
        let magnitude = u64::from_str_radix(digits, radix).map_err(|error| {
            if *error.kind() == IntErrorKind::PosOverflow {
                Error::InvalidInteger("value does not fit the selected width")
            } else {
                Error::InvalidInteger("use hexadecimal digits or decimal with suffix t")
            }
        })?;
        let max = self.maximum();
        if negative {
            if magnitude > max / 2 + 1 {
                return Err(Error::InvalidInteger(
                    "negative value does not fit the selected width",
                ));
            }
            return Ok(magnitude.wrapping_neg() & max);
        }
        if magnitude > max {
            return Err(Error::InvalidInteger(
                "value does not fit the selected width",
            ));
        }
        Ok(magnitude)
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum IntegerEditor {
    ByteBits,
    WordBits,
    DwordBits,
    DwordValue,
    QwordValue,
}

impl IntegerEditor {
    #[must_use]
    pub const fn width(self) -> IntegerWidth {
        match self {
            Self::ByteBits => IntegerWidth::Byte,
            Self::WordBits => IntegerWidth::Word,
            Self::DwordBits | Self::DwordValue => IntegerWidth::Dword,
            Self::QwordValue => IntegerWidth::Qword,
        }
    }

    #[must_use]
    pub const fn is_bits(self) -> bool {
        matches!(self, Self::ByteBits | Self::WordBits | Self::DwordBits)
    }
}

/// Exact file-backed range and byte order for a fixed-width edit.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct IntegerTarget {
    pub offset: FileOffset,
    pub width: IntegerWidth,
    pub order: Endian,
}

impl<S: ByteSource> Editor<S> {
    /// Check whether the current transaction can open or apply an integer edit.
    /// The selected range and value are validated separately.
    pub fn check_integer_edit(&self) -> Result<(), Error> {
        self.require_editing()?;
        if self.mode == ViewMode::Text {
            return Err(Error::InvalidInteger(
                "integer editors are available in Hex and Decode edit",
            ));
        }
        Ok(())
    }

    /// Check whether `kind` opens here. HIEW 8.63 opens the bit editors in
    /// Hex and Decode edit and the value editors in Hex edit only.
    pub fn check_integer_editor(&self, kind: IntegerEditor) -> Result<(), Error> {
        self.check_integer_edit()?;
        if !kind.is_bits() && self.mode != ViewMode::Hex {
            return Err(Error::InvalidInteger(
                "value editors are available in Hex edit",
            ));
        }
        Ok(())
    }

    /// Read the complete value from the current logical document.
    pub fn read_integer(&mut self, target: IntegerTarget) -> Result<u64, Error> {
        self.check_integer_edit()?;
        self.read_fixed_integer(target)
    }

    pub(super) fn read_fixed_integer(&mut self, target: IntegerTarget) -> Result<u64, Error> {
        let width = target.width.bytes();
        let length = self.document.len();
        if target
            .offset
            .get()
            .checked_add(width as u64)
            .is_none_or(|end| end > length)
        {
            return Err(Error::OutOfBounds {
                offset: target.offset.get(),
                length: width as u64,
                document_len: length,
            });
        }

        let mut bytes = [0; 8];
        let start = if target.order == Endian::Little {
            0
        } else {
            8 - width
        };
        if self
            .document
            .read_at(target.offset, &mut bytes[start..start + width])?
            != width
        {
            return Err(Error::OutOfBounds {
                offset: target.offset.get(),
                length: width as u64,
                document_len: length,
            });
        }
        Ok(match target.order {
            Endian::Little => u64::from_le_bytes(bytes),
            Endian::Big => u64::from_be_bytes(bytes),
        })
    }

    pub(super) fn write_integer(&mut self, target: IntegerTarget, value: u64) -> Result<(), Error> {
        self.check_integer_edit()?;
        if value > target.width.maximum() {
            return Err(Error::InvalidInteger(
                "value does not fit the selected width",
            ));
        }

        let width = target.width.bytes();
        let (bytes, start) = match target.order {
            Endian::Little => (value.to_le_bytes(), 0),
            Endian::Big => (value.to_be_bytes(), 8 - width),
        };
        self.document
            .overwrite(target.offset, &bytes[start..start + width])
    }

    pub(super) fn put_integer(
        &mut self,
        width: IntegerWidth,
        order: Endian,
        value: u64,
    ) -> Result<(), Error> {
        let offset = self.cursor;
        self.write_integer(
            IntegerTarget {
                offset,
                width,
                order,
            },
            value,
        )?;
        // Behind the last byte is the empty cell of an edit.
        self.go_to_cell(offset.get() + width.bytes() as u64);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Command, Document, Effect, MemorySource};
    use std::{cell::Cell, io, rc::Rc};

    #[test]
    fn integer_writes_match_known_bytes_and_are_one_undo_step() {
        let cases: &[(IntegerWidth, u64, &[u8], &[u8])] = &[
            (IntegerWidth::Byte, 0, &[0], &[0]),
            (IntegerWidth::Byte, 0xff, &[0xff], &[0xff]),
            (IntegerWidth::Word, 0, &[0; 2], &[0; 2]),
            (IntegerWidth::Word, 0x8001, &[1, 0x80], &[0x80, 1]),
            (IntegerWidth::Word, 0xffff, &[0xff; 2], &[0xff; 2]),
            (IntegerWidth::Dword, 0, &[0; 4], &[0; 4]),
            (IntegerWidth::Dword, 0xffff_ffff, &[0xff; 4], &[0xff; 4]),
            (
                IntegerWidth::Dword,
                0x8000_0302,
                &[2, 3, 0, 0x80],
                &[0x80, 0, 3, 2],
            ),
            (IntegerWidth::Qword, 0, &[0; 8], &[0; 8]),
            (
                IntegerWidth::Qword,
                0x8877_6655_4433_2211,
                &[0x11, 0x22, 0x33, 0x44, 0x55, 0x66, 0x77, 0x88],
                &[0x88, 0x77, 0x66, 0x55, 0x44, 0x33, 0x22, 0x11],
            ),
            (IntegerWidth::Qword, u64::MAX, &[0xff; 8], &[0xff; 8]),
        ];
        for &(width, value, little, big) in cases {
            for (order, expected) in [(Endian::Little, little), (Endian::Big, big)] {
                let source = vec![0x6a; 10];
                let mut editor =
                    Editor::new(Document::new(MemorySource::new(source.clone())), false);
                let offset = FileOffset::new(1);
                editor.dispatch(Command::BeginEdit).unwrap();
                editor.dispatch(Command::Goto(offset)).unwrap();
                let generation = editor.document().generation();

                let target = IntegerTarget {
                    offset,
                    width,
                    order,
                };
                editor
                    .dispatch(Command::WriteInteger { target, value })
                    .unwrap();
                assert_eq!(editor.cursor(), offset);
                assert!(editor.document().is_dirty());
                assert_ne!(editor.document().generation(), generation);
                assert_eq!(editor.read_integer(target).unwrap(), value);
                let mut bytes = [0; 10];
                editor
                    .document_mut()
                    .read_at(FileOffset::new(0), &mut bytes)
                    .unwrap();
                assert_eq!(&bytes[1..1 + width.bytes()], expected);
                assert_eq!(bytes[0], 0x6a);
                assert_eq!(&bytes[1 + width.bytes()..], &source[1 + width.bytes()..]);

                editor.dispatch(Command::Undo).unwrap();
                assert!(!editor.document().is_dirty());
                editor.dispatch(Command::Redo).unwrap();
                assert_eq!(editor.read_integer(target).unwrap(), value);
                editor.dispatch(Command::DiscardEdit).unwrap();
                assert!(!editor.document().is_dirty());
                assert_eq!(editor.document().source().as_slice(), source);
            }
        }
    }

    #[test]
    fn integer_input_checks_sign_radix_and_width() {
        let unsigned_max = [
            (IntegerWidth::Byte, "FF", "100", "-80", "-81", 0x80),
            (
                IntegerWidth::Word,
                "FFFF",
                "10000",
                "-8000",
                "-8001",
                0x8000,
            ),
            (
                IntegerWidth::Dword,
                "FFFFFFFF",
                "100000000",
                "-2147483648t",
                "-2147483649t",
                0x8000_0000,
            ),
            (
                IntegerWidth::Qword,
                "18446744073709551615t",
                "18446744073709551616t",
                "-8000000000000000",
                "-8000000000000001",
                0x8000_0000_0000_0000,
            ),
        ];
        for (width, max, overflow, min, underflow, sign_bit) in unsigned_max {
            assert_eq!(width.parse(max).unwrap(), width.maximum());
            assert_eq!(width.parse(min).unwrap(), sign_bit);
            assert_eq!(width.parse("+0x0").unwrap(), 0);
            assert_eq!(width.parse(" 42T ").unwrap(), 42);
            for input in [
                overflow, underflow, "--1", "-+1", "0x", "10h", "1 0", "０１", "",
            ] {
                assert!(
                    matches!(width.parse(input), Err(Error::InvalidInteger(_))),
                    "{input}"
                );
            }
        }
    }

    #[test]
    fn rejected_integer_operations_preserve_cursor_history_and_generation() {
        struct FailingSource {
            read_fails: Rc<Cell<bool>>,
            bytes: MemorySource,
        }

        impl ByteSource for FailingSource {
            fn len(&self) -> u64 {
                self.bytes.len()
            }

            fn read_at(&mut self, offset: FileOffset, out: &mut [u8]) -> io::Result<usize> {
                if self.read_fails.get() {
                    return Err(io::Error::other("injected read failure"));
                }
                self.bytes.read_at(offset, out)
            }
        }

        let read_fails = Rc::new(Cell::new(false));
        let source = FailingSource {
            read_fails: Rc::clone(&read_fails),
            bytes: MemorySource::new(vec![0; 9]),
        };
        let mut editor = Editor::new(Document::new(source), false);
        editor.dispatch(Command::BeginEdit).unwrap();
        let offset = FileOffset::new(1);
        let target = IntegerTarget {
            offset,
            width: IntegerWidth::Qword,
            order: Endian::Little,
        };
        editor.dispatch(Command::Goto(offset)).unwrap();
        assert_eq!(
            editor
                .dispatch(Command::OpenIntegerEdit(IntegerEditor::QwordValue))
                .unwrap(),
            Effect::OpenIntegerEdit {
                kind: IntegerEditor::QwordValue,
                target,
                value: 0
            },
        );

        let write = Command::WriteInteger {
            target,
            value: 0x1234,
        };
        editor.dispatch(write).unwrap();
        editor.dispatch(Command::Undo).unwrap();
        let generation = editor.document().generation();
        read_fails.set(true);
        assert!(matches!(editor.dispatch(write), Err(Error::Io(_))));
        let short = IntegerTarget {
            offset: FileOffset::new(2),
            ..target
        };
        assert!(matches!(
            editor.read_integer(short),
            Err(Error::OutOfBounds { .. })
        ));
        assert!(matches!(
            editor.dispatch(Command::WriteInteger {
                target: short,
                value: 0
            }),
            Err(Error::OutOfBounds { .. })
        ));
        assert!(matches!(
            editor.dispatch(Command::WriteInteger {
                target: IntegerTarget {
                    width: IntegerWidth::Word,
                    ..target
                },
                value: 0x1_0000,
            }),
            Err(Error::InvalidInteger(_))
        ));
        assert_eq!(editor.document().generation(), generation);
        assert_eq!(editor.document().len(), 9);
        assert!(!editor.document().is_dirty());
        assert_eq!(editor.cursor(), offset);

        read_fails.set(false);
        editor.dispatch(Command::Redo).unwrap();
        assert_eq!(editor.read_integer(target).unwrap(), 0x1234);
        let mut readonly = Editor::new(Document::new(MemorySource::new(vec![0; 9])), true);
        assert!(matches!(readonly.dispatch(write), Err(Error::ReadOnly)));
        assert!(matches!(
            readonly.dispatch(Command::OpenIntegerEdit(IntegerEditor::ByteBits)),
            Err(Error::ReadOnly)
        ));
    }

    #[test]
    fn a_put_integer_leaves_the_cursor_behind_it() {
        let mut editor = Editor::new(Document::new(MemorySource::new(vec![0; 6])), false);
        editor
            .dispatch(Command::SetMode(crate::ViewMode::Hex))
            .unwrap();
        editor.dispatch(Command::BeginEdit).unwrap();
        for (width, order, value) in [
            (IntegerWidth::Word, Endian::Big, 0x0102),
            (IntegerWidth::Dword, Endian::Little, 0x0304_0506),
        ] {
            let command = Command::PutInteger {
                width,
                order,
                value,
            };
            editor.dispatch(command).unwrap();
        }
        // The empty cell after the file.
        assert_eq!(editor.cursor().get(), 6);
        let mut bytes = [0; 6];
        editor
            .document_mut()
            .read_at(FileOffset::new(0), &mut bytes)
            .unwrap();
        assert_eq!(bytes, [1, 2, 6, 5, 4, 3]);
        let past = Command::PutInteger {
            width: IntegerWidth::Byte,
            order: Endian::Little,
            value: 1,
        };
        assert!(editor.dispatch(past).is_err());
        assert_eq!(editor.cursor().get(), 6);
    }
}
