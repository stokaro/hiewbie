//! The private pending-image format. The adapter verifies its digest and
//! source identity before giving the core an immutable snapshot. No host
//! paths, command history or untouched source contents are serialized.

use std::{
    io::{self, Write},
    sync::Arc,
};

use super::{
    ByteSource, Document, DocumentRevision, Edit, EditSnapshot, Error, FileOffset, Layout,
    MAX_PENDING_BYTES, MAX_READ_BYTES, Mapped, Origin, Slot,
};

mod restore;
pub(super) use restore::Input;

const MAGIC: &[u8; 8] = b"HBPEND01";
const NONE: u64 = u64::MAX;
const HEX_APPEND: u8 = 5;
const RANDOM: u8 = 6;

// A byte, a word, or the alignment zero followed by a word. Other literals
// remain snapshots and are never retractable with F3 or Backspace.
fn is_hex_cell(bytes: &[u8]) -> bool {
    matches!(bytes, [_] | [_, _] | [0, _, _])
}

/// After this much incremental data the next update writes a fresh image.
/// Each overwritten byte uses a slot tag and a value.
pub const MAX_PENDING_DELTA_BYTES: usize = 2 * MAX_PENDING_BYTES;

impl<S: ByteSource> Document<S> {
    /// Write a rewindable image without reading unmodified source bytes.
    /// The caller bounds total output and only publishes complete writes.
    pub fn write_pending(&self, out: &mut impl Write) -> Result<(), Error> {
        out.write_all(MAGIC)?;
        out.write_all(&self.source_len.to_le_bytes())?;
        out.write_all(&(self.layout.pieces.len() as u32).to_le_bytes())?;
        for piece in &self.layout.pieces {
            let len = piece.end - piece.start;
            out.write_all(&len.to_le_bytes())?;
            write_origin(out, &piece.origin, len)?;
        }
        self.overlay.checkpoint(out)
    }

    /// Encode just the most recent contiguous edit when it immediately
    /// follows the saved revision. Undo, Redo, structural changes and missed
    /// generations all require a new full image.
    #[must_use]
    pub fn pending_delta(&self, previous: &DocumentRevision) -> Option<Vec<u8>> {
        let range = self.recent_overwrite.as_ref()?;
        if !Arc::ptr_eq(&previous.layout, &self.layout)
            || previous.generation.checked_add(1) != Some(self.generation)
        {
            return None;
        }
        let len = (range.end - range.start) as usize;
        let mut record = Vec::with_capacity(12 + len * 2);
        record.extend_from_slice(&range.start.to_le_bytes());
        record.extend_from_slice(&(len as u32).to_le_bytes());
        for at in range.clone() {
            let pair = match self.overlay.slot(at) {
                Slot::Inherit => [0, 0],
                Slot::Byte(value) => [1, value],
                Slot::Restored => [2, 0],
            };
            record.extend_from_slice(&pair);
        }
        Some(record)
    }

    /// Restore a verified pending image and its bounded suffix as one
    /// reversible command on a clean, spill-enabled document. The adapter
    /// owns the immutable input, which can back imported pieces.
    pub fn restore_pending(
        &mut self,
        snapshot: Arc<dyn EditSnapshot>,
        base_len: u64,
        expected_len: u64,
    ) -> Result<(), Error> {
        if self.is_dirty() || !self.undo.is_empty() || !self.redo.is_empty() {
            return Err(Error::Unavailable(
                "Pending recovery needs a clean document",
            ));
        }
        let start = self.overlay.spilled_bytes();
        let result = (|| {
            let (layout, exchange) = restore::read(self, snapshot, base_len, expected_len)?;
            let after = if layout.pieces.is_original(self.source_len) {
                Arc::clone(&self.layout)
            } else {
                Arc::new(layout.pieces)
            };
            self.commit_edit(Edit::Mapped(Box::new(Mapped {
                before: Arc::clone(&self.layout),
                after,
                literal_bytes: layout.literal_bytes,
                exchange,
            })))
        })();
        if result.is_err() && self.overlay.can_spill() {
            self.overlay.disk()?.abandon(start);
        }
        result
    }
}

fn write_origin(out: &mut impl Write, origin: &Origin, len: u64) -> io::Result<()> {
    match origin {
        Origin::Source(offset) | Origin::CopiedSource(offset) => {
            out.write_all(&[u8::from(matches!(origin, Origin::CopiedSource(_)))])?;
            out.write_all(&offset.to_le_bytes())
        }
        Origin::Fill(byte) => out.write_all(&[2, *byte]),
        Origin::Literal {
            bytes,
            start,
            hex_append: true,
        } => {
            if *start != 0 || bytes.len() as u64 != len || !is_hex_cell(bytes) {
                return Err(io::ErrorKind::InvalidData.into());
            }
            out.write_all(&[HEX_APPEND])?;
            out.write_all(bytes)
        }
        Origin::Literal {
            bytes,
            start,
            hex_append: false,
        } => {
            out.write_all(&[3])?;
            out.write_all(&NONE.to_le_bytes())?;
            out.write_all(&bytes[*start..*start + len as usize])
        }
        Origin::Snapshot {
            snapshot,
            start,
            source,
        } => {
            out.write_all(&[3])?;
            out.write_all(&source.unwrap_or(NONE).to_le_bytes())?;
            let mut buffer = vec![0; MAX_READ_BYTES];
            let mut next = 0;
            while next < len {
                let count = (len - next).min(MAX_READ_BYTES as u64) as usize;
                snapshot.read_exact_at(FileOffset::new(start + next), &mut buffer[..count])?;
                out.write_all(&buffer[..count])?;
                next += count as u64;
            }
            Ok(())
        }
        Origin::Random {
            seed,
            start,
            source,
        } => {
            out.write_all(&[RANDOM])?;
            out.write_all(&seed.to_le_bytes())?;
            out.write_all(&start.to_le_bytes())?;
            out.write_all(&source.unwrap_or(NONE).to_le_bytes())
        }
        Origin::Pattern {
            bytes,
            phase,
            source,
        } => {
            out.write_all(&[4, bytes.len() as u8, *phase as u8])?;
            out.write_all(&source.unwrap_or(NONE).to_le_bytes())?;
            out.write_all(bytes)
        }
    }
}
