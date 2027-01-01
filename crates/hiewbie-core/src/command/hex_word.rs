//! An aligned Unicode OEM character spans two physical file bytes. Keep
//! the alignment in the recorded command so replay needs no table state.

use super::{ByteSource, Editor, Error, FileOffset, ViewMode};
use crate::MAX_READ_BYTES;
use crate::document::OlderValue;

impl<S: ByteSource> Editor<S> {
    /// Write pasted bytes in Hex edit as one Undo step and go past them.
    /// They replace the bytes from `start` on, or go between them while
    /// inserting. Bytes past the end make the file longer.
    pub fn paste_bytes(&mut self, start: FileOffset, bytes: &[u8]) -> Result<(), Error> {
        self.require_editing()?;
        if self.mode != ViewMode::Hex {
            return Err(Error::Unavailable("Paste bytes in Hex edit"));
        }
        let Some(available) = self.document.len().checked_sub(start.get()) else {
            return Err(Error::OutOfBounds {
                offset: start.get(),
                length: bytes.len() as u64,
                document_len: self.document.len(),
            });
        };
        let replaced = if self.insert_mode {
            0
        } else {
            available.min(bytes.len() as u64)
        };
        let grows = replaced < bytes.len() as u64;
        if grows {
            self.require_resize()?;
        }
        self.document.replace_literal(start, replaced, bytes)?;
        self.interrupt_recording("This recording contains a paste, which has no portable command");
        if grows {
            self.structure_changed();
        }
        self.cursor = FileOffset::new(start.get() + bytes.len() as u64);
        Ok(())
    }

    /// The marked block for the clipboard, in Hex or Decode.
    pub fn read_marked_block(&mut self, limit: usize) -> Result<Vec<u8>, Error> {
        let range = self
            .block_selection()
            .filter(|block| !block.is_marking)
            .ok_or(Error::Unavailable("Finish marking a block first"))?
            .range;
        let length = usize::try_from(range.len)
            .ok()
            .filter(|length| *length <= limit)
            .ok_or(Error::LimitExceeded {
                resource: "bytes for the clipboard",
                limit,
            })?;
        let mut bytes = vec![0; length];
        for (index, chunk) in bytes.chunks_mut(MAX_READ_BYTES).enumerate() {
            let at = range.offset.get() + (index * MAX_READ_BYTES) as u64;
            self.document.read_at(FileOffset::new(at), chunk)?;
        }
        Ok(bytes)
    }

    pub(super) fn append_hex_byte(&mut self, byte: u8) -> Result<(), Error> {
        self.require_editing()?;
        if self.mode != ViewMode::Hex
            || self.insert_mode
            || self.cursor.get() != self.document.len()
        {
            return Err(Error::Unavailable("Select EOF in Hex overwrite"));
        }
        self.require_resize()?;
        self.document.append_hex_cell(&[byte])?;
        self.structure_changed();
        Ok(())
    }

    pub(super) fn retract_hex_cell(
        &mut self,
        at: u64,
        width: u64,
        previous: bool,
    ) -> Result<bool, Error> {
        if self.mode != ViewMode::Hex
            || self.insert_mode
            || !self.document.retract_hex_cell(at, width)?
        {
            return Ok(false);
        }
        self.structure_changed();
        // Backspace stays at the new EOF. F3 selects the preceding cell.
        self.cursor = FileOffset::new(if previous {
            self.document.len()
        } else {
            at.saturating_sub(width).max(at % width)
        });
        Ok(true)
    }

    fn hex_word_start(&self, odd: bool) -> Result<u64, Error> {
        self.require_editing()?;
        let cursor = self.cursor.get();
        let first = u64::from(odd);
        if self.mode != ViewMode::Hex || self.insert_mode || cursor < first {
            return Err(Error::Unavailable(
                "Select an aligned character in Hex overwrite",
            ));
        }
        // EOF is a separate append position, even after a partial word.
        Ok(if cursor == self.document.len() {
            cursor
        } else {
            cursor - (cursor - first) % 2
        })
    }

    pub(super) fn write_hex_word(&mut self, odd: bool, value: u16) -> Result<(), Error> {
        let start = self.hex_word_start(odd)?;
        let offset = FileOffset::new(start);
        let remaining = self.document.len() - start;
        // An existing unpaired byte has no editable high half (H25-03).
        let partial = remaining == 1;
        let bytes = value.to_le_bytes();
        if partial && bytes[1] != 0 {
            return Err(Error::Unavailable("Only one byte fits at this position"));
        }
        if remaining == 0 {
            self.require_resize()?;
            // Only a new character in the next blank cell needs alignment.
            // Backspace retracts the entire append, including that zero.
            let aligned = [0, bytes[0], bytes[1]];
            let skip = usize::from(start % 2 == u64::from(odd));
            self.document.append_hex_cell(&aligned[skip..])?;
            self.structure_changed();
            self.cursor = FileOffset::new(self.document.len());
            return Ok(());
        }
        let bytes = if partial { &bytes[..1] } else { &bytes[..] };
        self.document.overwrite(offset, bytes)?;
        self.cursor = FileOffset::new(start + bytes.len() as u64);
        Ok(())
    }

    pub(super) fn restore_hex_word(&mut self, odd: bool, previous: bool) -> Result<(), Error> {
        let current = self.hex_word_start(odd)?;
        let at = if previous {
            let Some(start) = previous_word(current, odd) else {
                return Ok(());
            };
            start
        } else {
            current
        };
        let offset = FileOffset::new(at);
        if self.retract_hex_cell(at, 2, previous)? {
            return Ok(());
        }
        let end = match self.document.len() - at {
            0 => return Ok(()),
            1 => {
                if previous {
                    self.document.restore_byte(offset)?;
                } else {
                    self.document.restore_older_byte(offset)?;
                }
                at + 1
            }
            _ => {
                if previous {
                    self.document.restore_word(offset)?;
                } else {
                    self.document
                        .restore_older::<2>(offset, OlderValue::Previous)?;
                }
                at + 2
            }
        };
        self.cursor = if previous {
            offset
        } else {
            FileOffset::new(end)
        };
        Ok(())
    }

    /// The adjacent character in a Hex word row, including the EOF position.
    pub fn adjacent_hex_word(&self, odd: bool, forward: bool) -> Result<FileOffset, Error> {
        let start = self.hex_word_start(odd)?;
        let target = if forward {
            start.saturating_add(2).min(self.document.len())
        } else {
            previous_word(start, odd).unwrap_or(start)
        };
        Ok(FileOffset::new(target))
    }
}

fn previous_word(start: u64, odd: bool) -> Option<u64> {
    let relative = start.checked_sub(u64::from(odd))?.checked_sub(1)?;
    Some(start - 1 - relative % 2)
}
