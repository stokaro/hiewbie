//! Bounded reads and navigation for values stored under the cursor.

use super::{Editor, IntegerTarget, IntegerWidth, ViewMode};
use crate::formats::{AddressError, BinaryFormat, Endian};
use crate::{ByteSource, Effect, Error, FileOffset, analysis::analysis_error};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum CursorOffsetMenu {
    Table,
    Absolute,
    Relative,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum CursorOffsetTarget {
    Absolute { width: IntegerWidth, mode: ViewMode },
    Relative { width: IntegerWidth, order: Endian },
}

impl<S: ByteSource> Editor<S> {
    pub(super) fn require_cursor_offsets(&self, relative: bool) -> Result<(), Error> {
        if self.is_editing()
            || self.mode == ViewMode::Text
            || (relative && self.mode != ViewMode::Hex)
        {
            return Err(analysis_error(if relative {
                "Relative offsets are available in Hex view"
            } else {
                "Cursor offsets are available in Hex and Code view"
            }));
        }
        Ok(())
    }

    /// The pointer stride for the Offset Table and largest absolute choice.
    pub fn cursor_offset_width(&mut self) -> IntegerWidth {
        self.refresh_analysis();
        match self.executable().map(|image| image.bitness) {
            Some(64) => IntegerWidth::Qword,
            Some(16) => IntegerWidth::Word,
            _ if self.document.len() > u64::from(u32::MAX) => IntegerWidth::Qword,
            _ => IntegerWidth::Dword,
        }
    }

    /// Read a complete value without creating an edit transaction.
    pub fn read_cursor_offset(&mut self, target: IntegerTarget) -> Result<u64, Error> {
        self.require_cursor_offsets(false)?;
        self.read_fixed_integer(target)
    }

    pub(super) fn follow_cursor_offset(
        &mut self,
        source: FileOffset,
        target: CursorOffsetTarget,
    ) -> Result<Effect, Error> {
        self.require_cursor_offsets(matches!(target, CursorOffsetTarget::Relative { .. }))?;
        let (width, order) = match target {
            CursorOffsetTarget::Absolute { width, .. } => (width, Endian::Little),
            CursorOffsetTarget::Relative { width, order } => (width, order),
        };
        let value = self.read_cursor_offset(IntegerTarget {
            offset: source,
            width,
            order,
        })?;
        let (offset, mode) = match target {
            CursorOffsetTarget::Absolute { mode, .. } => {
                if mode == ViewMode::Text {
                    return Err(analysis_error("Offset targets open in Hex or Code"));
                }
                (self.absolute_cursor_offset(value)?, mode)
            }
            CursorOffsetTarget::Relative { .. } => (
                FileOffset::new(
                    source
                        .get()
                        .checked_add(value)
                        .ok_or(AddressError::Overflow)
                        .map_err(analysis_error)?,
                ),
                self.mode,
            ),
        };
        if offset.get() >= self.document.len() {
            return Err(Error::OutOfBounds {
                offset: offset.get(),
                length: 1,
                document_len: self.document.len(),
            });
        }
        self.set_mode(mode);
        self.analysis.symbol_mode = None;
        self.analysis.reset_code_window();
        self.cursor = offset;
        self.reset_search_origin();
        Ok(Effect::None)
    }

    pub(super) fn absolute_cursor_offset(&mut self, value: u64) -> Result<FileOffset, Error> {
        self.refresh_analysis();
        let Some(image) = self
            .executable()
            .filter(|image| matches!(image.format, BinaryFormat::Pe32 | BinaryFormat::Pe64))
        else {
            return Ok(FileOffset::new(value));
        };
        if self.shows_file_offsets() {
            return Ok(FileOffset::new(value));
        }
        image.file_view_offset_or_rva(value).map_err(analysis_error)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Command, Document, MemorySource};

    #[test]
    fn follow_cursor_offsets_restores_mode_and_uses_unsigned_byte_order() {
        let mut input = vec![0; 0x300];
        input[0x20..0x22].copy_from_slice(&[0x40, 0]);
        input[0x80..0x82].copy_from_slice(&[0xf0, 1]);
        let mut editor = Editor::new(Document::new(MemorySource::new(input)), true);
        editor
            .dispatch(Command::Goto(FileOffset::new(0x20)))
            .unwrap();
        editor
            .dispatch(Command::FollowCursorOffset {
                source: editor.cursor(),
                target: CursorOffsetTarget::Absolute {
                    width: IntegerWidth::Word,
                    mode: ViewMode::Code,
                },
            })
            .unwrap();
        assert_eq!(
            (editor.mode(), editor.cursor().get()),
            (ViewMode::Code, 0x40)
        );
        editor.dispatch(Command::ReturnNavigation).unwrap();
        assert_eq!(
            (editor.mode(), editor.cursor().get()),
            (ViewMode::Hex, 0x20)
        );

        for (width, order, expected) in [
            (IntegerWidth::Byte, Endian::Little, Some(0x170)),
            (IntegerWidth::Word, Endian::Little, Some(0x270)),
            (IntegerWidth::Word, Endian::Big, None),
        ] {
            editor
                .dispatch(Command::Goto(FileOffset::new(0x80)))
                .unwrap();
            let result = editor.dispatch(Command::FollowCursorOffset {
                source: editor.cursor(),
                target: CursorOffsetTarget::Relative { width, order },
            });
            assert_eq!(result.is_ok(), expected.is_some());
            assert_eq!(editor.cursor().get(), expected.unwrap_or(0x80));
        }
        assert_eq!(editor.document().generation(), 0);
        assert!(!editor.document().is_dirty());
    }

    #[test]
    fn absolute_pe_offsets_choose_backed_va_or_rva_without_file_fallback() {
        let mut input = crate::symbol_fixtures::pe64();
        input[0x200..0x208].copy_from_slice(&0x1_4000_1040_u64.to_le_bytes());
        input[0x210..0x218].copy_from_slice(&0x240_u64.to_le_bytes());
        let mut editor = Editor::new(Document::new(MemorySource::new(input)), true);
        assert_eq!(editor.cursor_offset_width(), IntegerWidth::Qword);
        for (source, width, target) in [
            (0x200, IntegerWidth::Word, Some(0x240)),
            (0x200, IntegerWidth::Dword, None),
            (0x200, IntegerWidth::Qword, Some(0x240)),
            (0x210, IntegerWidth::Word, None),
        ] {
            editor
                .dispatch(Command::Goto(FileOffset::new(source)))
                .unwrap();
            let result = editor.dispatch(Command::FollowCursorOffset {
                source: editor.cursor(),
                target: CursorOffsetTarget::Absolute {
                    width,
                    mode: ViewMode::Hex,
                },
            });
            assert_eq!(result.is_ok(), target.is_some(), "{source:X}: {width:?}");
            assert_eq!(editor.cursor().get(), target.unwrap_or(source));
        }

        editor.dispatch(Command::ToggleFileOffsets).unwrap();
        editor
            .dispatch(Command::Goto(FileOffset::new(0x210)))
            .unwrap();
        editor
            .dispatch(Command::FollowCursorOffset {
                source: editor.cursor(),
                target: CursorOffsetTarget::Absolute {
                    width: IntegerWidth::Word,
                    mode: ViewMode::Hex,
                },
            })
            .unwrap();
        assert_eq!(editor.cursor().get(), 0x240);
    }

    #[test]
    fn cursor_offset_choices_reject_short_reads_and_modal_conflicts() {
        let mut editor = Editor::new(Document::new(MemorySource::new(vec![0; 3])), false);
        assert!(matches!(
            editor.read_cursor_offset(IntegerTarget {
                offset: FileOffset::new(0),
                width: IntegerWidth::Dword,
                order: Endian::Little,
            }),
            Err(Error::OutOfBounds { .. })
        ));
        editor.dispatch(Command::SetMode(ViewMode::Text)).unwrap();
        assert!(
            editor
                .dispatch(Command::OpenCursorOffsets(CursorOffsetMenu::Table))
                .is_err()
        );
        editor.dispatch(Command::SetMode(ViewMode::Code)).unwrap();
        assert!(
            editor
                .dispatch(Command::OpenCursorOffsets(CursorOffsetMenu::Relative))
                .is_err()
        );
        editor.dispatch(Command::SetMode(ViewMode::Hex)).unwrap();
        editor.dispatch(Command::BeginEdit).unwrap();
        assert!(
            editor
                .dispatch(Command::OpenCursorOffsets(CursorOffsetMenu::Absolute))
                .is_err()
        );
        assert_eq!(editor.cursor(), FileOffset::new(0));
        assert!(!editor.document().is_dirty());
    }
}
