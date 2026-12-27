//! Validate all layout and sparse-run coordinates before publishing an image.

use std::sync::Arc;

use super::{
    ByteSource, Document, EditSnapshot, Error, FileOffset, HEX_APPEND, Layout, MAGIC,
    MAX_PENDING_DELTA_BYTES, MAX_READ_BYTES, NONE, Origin, RANDOM, Slot, is_hex_cell,
};
use crate::{
    MAX_BLOCK_PATTERN_BYTES, MAX_EDIT_BYTES,
    document::{
        layout::{MAX_PIECES, Piece},
        overlay::{Exchange, Tier},
        spill::Segment,
    },
};

pub(super) struct Restored {
    pub(super) pieces: Layout,
    pub(super) literal_bytes: usize,
}

fn invalid() -> Error {
    Error::Unavailable("Invalid pending edit journal")
}

pub(in crate::document) struct Input {
    snapshot: Arc<dyn EditSnapshot>,
    at: u64,
    end: u64,
    buffer: Vec<u8>,
    start: u64,
}

impl Input {
    fn new(snapshot: Arc<dyn EditSnapshot>, at: u64, end: u64) -> Self {
        Self {
            snapshot,
            at,
            end,
            buffer: Vec::new(),
            start: at,
        }
    }

    fn take(&mut self, len: u64) -> Result<u64, Error> {
        let start = self.at;
        self.at = start
            .checked_add(len)
            .filter(|&next| next <= self.end)
            .ok_or_else(invalid)?;
        Ok(start)
    }

    pub(in crate::document) fn bytes(&mut self, len: usize) -> Result<&[u8], Error> {
        if len > MAX_READ_BYTES {
            return Err(invalid());
        }
        let start = self.take(len as u64)?;
        if self.at - self.start > self.buffer.len() as u64 {
            self.buffer
                .resize((self.end - start).min(MAX_READ_BYTES as u64) as usize, 0);
            self.snapshot
                .read_exact_at(FileOffset::new(start), &mut self.buffer)?;
            self.start = start;
        }
        let index = (start - self.start) as usize;
        Ok(&self.buffer[index..index + len])
    }

    fn byte(&mut self) -> Result<u8, Error> {
        Ok(self.bytes(1)?[0])
    }

    pub(in crate::document) fn number(&mut self) -> Result<u64, Error> {
        Ok(u64::from_le_bytes(
            self.bytes(8)?.try_into().map_err(|_| invalid())?,
        ))
    }

    pub(in crate::document) fn count(&mut self) -> Result<usize, Error> {
        Ok(u32::from_le_bytes(self.bytes(4)?.try_into().map_err(|_| invalid())?) as usize)
    }

    fn source(&mut self, len: u64, limit: u64) -> Result<Option<u64>, Error> {
        let at = self.number()?;
        if at == NONE {
            return Ok(None);
        }
        if at.checked_add(len).is_none_or(|end| end > limit) {
            return Err(invalid());
        }
        Ok(Some(at))
    }

    fn layout(&mut self, source_len: u64) -> Result<Restored, Error> {
        if self.bytes(MAGIC.len())? != MAGIC || self.number()? != source_len {
            return Err(invalid());
        }
        let count = self.count()?;
        if count > MAX_PIECES {
            return Err(invalid());
        }
        let mut pieces = Vec::with_capacity(count);
        let mut literal_bytes = 0;
        let mut start = 0_u64;
        let mut origins = Vec::new();
        for _ in 0..count {
            let len = self.number()?;
            if len == 0 {
                return Err(invalid());
            }
            let end = start.checked_add(len).ok_or_else(invalid)?;
            let origin = match self.byte()? {
                0 => Origin::Source(self.source(len, source_len)?.ok_or_else(invalid)?),
                1 => Origin::CopiedSource(self.source(len, source_len)?.ok_or_else(invalid)?),
                2 => Origin::Fill(self.byte()?),
                3 => Origin::Snapshot {
                    source: self.source(len, source_len)?,
                    start: self.take(len)?,
                    snapshot: Arc::clone(&self.snapshot),
                },
                4 => {
                    let width = usize::from(self.byte()?);
                    let phase = usize::from(self.byte()?);
                    if width > MAX_BLOCK_PATTERN_BYTES || phase >= width {
                        return Err(invalid());
                    }
                    literal_bytes += width;
                    Origin::Pattern {
                        source: self.source(len, source_len)?,
                        bytes: Arc::from(self.bytes(width)?),
                        phase,
                    }
                }
                RANDOM => {
                    let seed = self.number()?;
                    let start = self.number()?;
                    start.checked_add(len).ok_or_else(invalid)?;
                    Origin::Random {
                        seed,
                        start,
                        source: self.source(len, source_len)?,
                    }
                }
                HEX_APPEND if len <= 3 => {
                    let cell = self.bytes(len as usize)?;
                    if !is_hex_cell(cell) {
                        return Err(invalid());
                    }
                    literal_bytes += cell.len();
                    Origin::Literal {
                        bytes: Arc::from(cell),
                        start: 0,
                        hex_append: true,
                    }
                }
                _ => return Err(invalid()),
            };
            if let Some(at) = origin.source_at(0) {
                origins.push((at, at + len));
            }
            pieces.push(Piece { start, end, origin });
            start = end;
        }
        origins.sort_unstable();
        if origins.windows(2).any(|pair| pair[0].1 > pair[1].0) {
            return Err(invalid());
        }
        Ok(Restored {
            pieces: Layout { pieces },
            literal_bytes,
        })
    }

    fn span(&mut self, limit: u64) -> Result<(u64, usize), Error> {
        let start = self.number()?;
        let count = self.count()?;
        if count == 0
            || count > MAX_EDIT_BYTES
            || start
                .checked_add(count as u64)
                .is_none_or(|end| end > limit)
        {
            return Err(invalid());
        }
        Ok((start, count))
    }

    fn slot(&mut self) -> Result<Slot, Error> {
        match self.bytes(2)? {
            [0, 0] => Ok(Slot::Inherit),
            [1, byte] => Ok(Slot::Byte(*byte)),
            [2, 0] => Ok(Slot::Restored),
            _ => Err(invalid()),
        }
    }

    fn tier(&mut self, len: u64, limit: usize) -> Result<Tier, Error> {
        let count = self.count()?;
        if count > limit {
            return Err(invalid());
        }
        let mut memory = Tier::default();
        let mut previous = 0;
        for _ in 0..count {
            let at = self.number()?;
            let slot = self.slot()?;
            if at < previous || at >= len || matches!(slot, Slot::Inherit) {
                return Err(invalid());
            }
            memory.set(at, slot);
            previous = at + 1;
        }
        Ok(memory)
    }
}

pub(super) fn read<S: ByteSource>(
    doc: &mut Document<S>,
    snapshot: Arc<dyn EditSnapshot>,
    base_len: u64,
    expected_len: u64,
) -> Result<(Restored, Exchange), Error> {
    let end = snapshot.len();
    if base_len > end || end - base_len > MAX_PENDING_DELTA_BYTES as u64 {
        return Err(invalid());
    }
    let mut image = Input::new(Arc::clone(&snapshot), 0, base_len);
    let restored = image.layout(doc.source_len)?;
    let len = restored.pieces.len();
    if expected_len != len {
        return Err(invalid());
    }
    let mut memory = image.tier(len, doc.overlay.memory_limit())?;
    let views = doc.overlay.disk()?.read_checkpoint(&mut image, len)?;
    if image.at != base_len {
        return Err(invalid());
    }
    let mut suffix = Input::new(snapshot, base_len, end);
    while suffix.at < end {
        let (start, count) = suffix.span(len)?;
        for offset in start..start + count as u64 {
            memory.set(offset, suffix.slot()?);
        }
        doc.check_memory(memory.len())?;
    }
    if memory
        .restored()
        .any(|at| !Segment::checkpoint_covers(&views, at))
        || (views.is_empty() && memory.len() == 0 && restored.pieces.is_original(doc.source_len))
    {
        return Err(invalid());
    }
    Ok((restored, Exchange::recovered(views, memory)))
}
