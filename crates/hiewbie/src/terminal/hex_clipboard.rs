//! Bytes of the document through the text clipboard (#1789).
//!
//! Paste works in Hex edit, as in HIEW 8.63, and never runs a key. A marked
//! block goes out as hex digits that paste takes back, or as characters.

use std::borrow::Cow;
use std::io;

use hiewbie_core::codepage::encode_pc_glyph;
use hiewbie_core::hex_text::{
    CLIPBOARD_BLOCK_LIMIT, HEX_TEXT_LIMIT, HexTextError, format_hex_text, has_control_data,
    parse_hex_text, text_control_byte,
};
use hiewbie_core::{ByteSource, FileOffset, MAX_EDIT_BYTES, ViewMode};

use super::text_encoding::{HexTable, utf8_hex_glyphs};
use super::{EntryColumn, Ui, unsafe_terminal_character};
use crate::clipboard::Copied;

const TOO_LONG: &str = "Paste holds up to 64 KiB of bytes; use Read block (Ctrl+F2) for more";

impl<S: ByteSource> Ui<S> {
    pub(super) fn pastes_bytes(&self) -> bool {
        self.editor.is_editing() && self.editor.mode() == ViewMode::Hex
    }

    pub(super) fn paste_into_hex(&mut self, data: Result<&str, &'static str>) {
        let pasted = data
            .map_err(Cow::Borrowed)
            .and_then(|text| self.pasted_bytes(text));
        match pasted {
            Ok((start, bytes)) => self.write_pasted(start, &bytes),
            Err(error) => self.notice(error),
        }
    }

    /// Where the bytes of `text` start, and the bytes. Nothing is changed
    /// here, so a part that is not certain refuses all.
    fn pasted_bytes(&self, text: &str) -> Result<(FileOffset, Vec<u8>), Cow<'static, str>> {
        if text.len() > HEX_TEXT_LIMIT {
            return Err(TOO_LONG.into());
        }
        if has_control_data(text) {
            return Err(
                "Paste rejected: the text has control characters; nothing was changed".into(),
            );
        }
        let cursor = self.editor.cursor();
        let (start, bytes) = if self.entry_column == EntryColumn::Hex {
            let bytes = parse_hex_text(text).map_err(|error| match error {
                HexTextError::Character(_) => {
                    format!("Nothing pasted: {error}; Tab moves to the characters")
                }
                _ => format!("Nothing pasted: {error}"),
            })?;
            (cursor, bytes)
        } else if let Some(odd) = self.hex_character_alignment() {
            let misplaced = cursor.get() % 2 != u64::from(odd);
            if self.hex_eof_after_partial_word() || misplaced && cursor.get() == 0 {
                return Err("Only one byte fits at this position".into());
            }
            let bytes = text.encode_utf16().flat_map(u16::to_le_bytes).collect();
            let start = FileOffset::new(cursor.get() - u64::from(misplaced));
            (start, bytes)
        } else {
            (cursor, self.characters_to_bytes(text)?)
        };
        if bytes.is_empty() {
            return Err("Nothing to paste".into());
        }
        if bytes.len() > MAX_EDIT_BYTES {
            return Err(TOO_LONG.into());
        }
        Ok((start, bytes))
    }

    fn characters_to_bytes(&self, text: &str) -> Result<Vec<u8>, &'static str> {
        let table = self.text.encoding.hex_table();
        let mut bytes = Vec::with_capacity(text.len());
        for character in text.chars() {
            // A copied block has the glyphs of control bytes, and a text has
            // its own tabs and line breaks.
            let byte = text_control_byte(character)
                .or_else(|| table.encode_byte(character))
                .or_else(|| encode_pc_glyph(character).filter(|_| matches!(table, HexTable::Raw)));
            if let Some(byte) = byte {
                bytes.push(byte);
            } else if matches!(table, HexTable::Utf8) && !unsafe_terminal_character(character) {
                bytes.extend(character.encode_utf8(&mut [0; 4]).as_bytes());
            } else {
                return Err("The current table has no byte for a pasted character");
            }
        }
        Ok(bytes)
    }

    pub(super) fn write_pasted(&mut self, start: FileOffset, bytes: &[u8]) {
        // HIEW starts at the whole byte, also after one typed digit.
        self.clear_hex_entry();
        let length = self.editor.document().len();
        match self.editor.paste_bytes(start, bytes) {
            Ok(()) => {
                if self.editor.document().len() != length {
                    self.reset_structural_view();
                }
                let count = bytes.len();
                let bytes = if count == 1 { "byte" } else { "bytes" };
                self.notice(format!(
                    "Pasted {count} {bytes}; Ctrl+Z undoes; F9 saves; Esc discards"
                ));
            }
            Err(error) => self.notice(error.to_string()),
        }
    }

    pub(super) fn copy_block_with(
        &mut self,
        as_text: bool,
        write: impl FnOnce(&str) -> io::Result<Copied>,
    ) {
        let bytes = match self.editor.read_marked_block(CLIPBOARD_BLOCK_LIMIT) {
            Ok(bytes) => bytes,
            Err(error) => {
                self.notice(error.to_string());
                return;
            }
        };
        let (text, what) = if as_text {
            (self.block_characters(&bytes), "characters")
        } else {
            (format_hex_text(&bytes), "hex digits")
        };
        let count = bytes.len();
        self.notice(match write(&text) {
            Ok(Copied::Clipboard) => format!("Copied {count} bytes as {what}"),
            Ok(Copied::Terminal) => {
                format!("Sent {count} bytes as {what} to the terminal clipboard")
            }
            Err(error) => format!("Clipboard unavailable: {error}"),
        });
    }

    /// The characters that Hex shows, with the line breaks and tabs of a text.
    fn block_characters(&self, bytes: &[u8]) -> String {
        let table = self.text.encoding.hex_table();
        match table {
            HexTable::Unicode { .. } => bytes
                .chunks(2)
                .map(|word| {
                    let word = u16::from_le_bytes([word[0], *word.get(1).unwrap_or(&0)]);
                    let control = char::from_u32(word.into())
                        .filter(|&character| text_control_byte(character).is_some());
                    control.unwrap_or_else(|| table.word_glyph(word))
                })
                .collect(),
            HexTable::Utf8 => String::from_utf8_lossy(bytes)
                .chars()
                .map(|character| {
                    if text_control_byte(character).is_some()
                        || !unsafe_terminal_character(character)
                    {
                        character
                    } else {
                        utf8_hex_glyphs(character.encode_utf8(&mut [0; 4]).as_bytes())[0]
                    }
                })
                .collect(),
            _ => bytes
                .iter()
                .map(|&byte| {
                    if text_control_byte(char::from(byte)).is_some() {
                        char::from(byte)
                    } else {
                        table.byte_glyph(byte)
                    }
                })
                .collect(),
        }
    }
}
