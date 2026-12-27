//! The values that saved edits replaced (`save_edit_undo`). Each changed byte has
//! two of them: the one before its last saved edit, and the first one.

use std::ops::Range;

use super::{ByteSource, Document};
use crate::{Error, FileOffset, MAX_READ_BYTES};

/// The most bytes of one kind that are kept for one file.
pub const MAX_ORIGINAL_BYTES: usize = 16 * 1024 * 1024;
/// The most separate ranges of them.
pub const MAX_ORIGINAL_RANGES: usize = 64 * 1024;

const TOO_MANY_BYTES: Error = Error::LimitExceeded {
    resource: "original bytes of saved edits",
    limit: MAX_ORIGINAL_BYTES,
};
const TOO_MANY_RANGES: Error = Error::LimitExceeded {
    resource: "ranges of saved edits",
    limit: MAX_ORIGINAL_RANGES,
};

/// Older values of some bytes of a file, at offsets of the file as it is now. The
/// ranges are in ascending order and do not touch each other.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct SavedOriginals {
    ranges: Vec<(u64, Vec<u8>)>,
    bytes: usize,
}

impl SavedOriginals {
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.ranges.is_empty()
    }

    pub fn ranges(&self) -> impl Iterator<Item = (FileOffset, &[u8])> {
        self.ranges
            .iter()
            .map(|(start, bytes)| (FileOffset::new(*start), bytes.as_slice()))
    }

    /// Add bytes behind all others.
    pub fn push(&mut self, offset: FileOffset, bytes: &[u8]) -> Result<(), Error> {
        if bytes.is_empty() {
            return Ok(());
        }
        let start = offset.get();
        let length = bytes.len() as u64;
        let end = match self.ranges.last() {
            Some((start, bytes)) => start + bytes.len() as u64,
            None => 0,
        };
        if start < end || start.checked_add(length).is_none() {
            return Err(Error::OutOfBounds {
                offset: start,
                length,
                document_len: end,
            });
        }
        if bytes.len() > MAX_ORIGINAL_BYTES - self.bytes {
            return Err(TOO_MANY_BYTES);
        }
        let full = self.ranges.len() == MAX_ORIGINAL_RANGES;
        match self.ranges.last_mut() {
            Some((_, last)) if start == end => last.extend_from_slice(bytes),
            _ if full => return Err(TOO_MANY_RANGES),
            _ => self.ranges.push((start, bytes.to_vec())),
        }
        self.bytes += bytes.len();
        Ok(())
    }

    #[must_use]
    pub fn get(&self, offset: FileOffset) -> Option<u8> {
        let at = offset.get();
        let next = self.ranges.partition_point(|(start, _)| *start <= at);
        let (start, bytes) = self.ranges.get(next.checked_sub(1)?)?;
        bytes.get(usize::try_from(at - start).ok()?).copied()
    }

    /// Add the values that `value` has for the bytes behind `start`.
    fn push_values(
        &mut self,
        start: u64,
        length: usize,
        value: impl Fn(usize) -> Option<u8>,
    ) -> Result<(), Error> {
        let mut run = Vec::new();
        for index in 0..length {
            if let Some(byte) = value(index) {
                run.push(byte);
                continue;
            }
            self.push(FileOffset::new(start + (index - run.len()) as u64), &run)?;
            run.clear();
        }
        self.push(FileOffset::new(start + (length - run.len()) as u64), &run)
    }

    /// The parts of the ranges inside `range`.
    fn within(&self, range: Range<u64>) -> impl Iterator<Item = (u64, &[u8])> {
        let first = self
            .ranges
            .partition_point(|(start, bytes)| start + bytes.len() as u64 <= range.start);
        self.ranges[first..]
            .iter()
            .take_while(move |(start, _)| *start < range.end)
            .map(move |(start, bytes)| {
                let from = range.start.max(*start);
                let to = range.end.min(start + bytes.len() as u64);
                (from, &bytes[(from - start) as usize..(to - start) as usize])
            })
    }
}

/// What the saved edits of a file replaced.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct SavedEdits {
    /// Each byte that a save changed, with the value before the last save that
    /// changed it.
    pub previous: SavedOriginals,
    /// The value before the first of these saves. A byte that has this value
    /// again is not here.
    pub first: SavedOriginals,
}

impl SavedEdits {
    /// Every byte with a first value has a previous one.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.previous.is_empty()
    }
}

/// Which older value a command asks for.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum OlderValue {
    /// The one before the last saved edit of the byte.
    Previous,
    First,
}

impl<S: ByteSource> Document<S> {
    /// Let F3 reach the values from before saved edits.
    pub fn keep_saved_edits(&mut self, edits: Option<SavedEdits>) {
        self.saved_edits = edits;
    }

    #[must_use]
    pub const fn saved_edits(&self) -> Option<&SavedEdits> {
        self.saved_edits.as_ref()
    }

    /// The older values that belong to the file once the pending edits are saved.
    /// A byte that this save does not change keeps its own, and an inserted byte has
    /// none.
    pub fn saved_edits_after_save(&mut self) -> Result<SavedEdits, Error> {
        let known = self.saved_edits.clone().unwrap_or_default();
        let layout = std::sync::Arc::clone(&self.layout);
        let mut next = SavedEdits::default();
        let mut replaced = 0;
        for piece in &layout.pieces {
            let Some(source) = piece.origin.source_at(0) else {
                continue;
            };
            if !piece.is_kept() {
                // Reading more would only delay the save.
                replaced += piece.end - piece.start;
                if replaced > MAX_ORIGINAL_BYTES as u64 {
                    return Err(TOO_MANY_BYTES);
                }
            }
            let place = piece.start..piece.end;
            let ranges = self.replaced_ranges(&known.previous, place, source, piece.is_kept())?;
            for range in ranges {
                let mut at = range.start;
                while at < range.end {
                    let length = (range.end - at).min(MAX_READ_BYTES as u64);
                    let from = source + (at - piece.start);
                    let mut saved = vec![0; length as usize];
                    Self::read_source_exact(&mut self.source, from, &mut saved)?;
                    let mut now = vec![0; length as usize];
                    self.read_at(FileOffset::new(at), &mut now)?;
                    let older = |kept: &SavedOriginals| {
                        let mut values = vec![None; length as usize];
                        for (start, bytes) in kept.within(from..from + length) {
                            let start = (start - from) as usize;
                            for (value, byte) in values[start..].iter_mut().zip(bytes) {
                                *value = Some(*byte);
                            }
                        }
                        values
                    };
                    let [previous, first] = [older(&known.previous), older(&known.first)];
                    let changed = |index: usize| saved[index] != now[index];
                    next.previous.push_values(at, length as usize, |index| {
                        if changed(index) {
                            Some(saved[index])
                        } else {
                            previous[index]
                        }
                    })?;
                    next.first.push_values(at, length as usize, |index| {
                        // The first save of a byte replaces its first value, also
                        // after the byte had that value again.
                        Some(first[index].unwrap_or(saved[index]))
                            .filter(|value| *value != now[index])
                    })?;
                    at += length;
                }
            }
        }
        Ok(next)
    }

    /// Where the bytes of one piece have an older value or a pending change, in
    /// ascending order.
    fn replaced_ranges(
        &self,
        known: &SavedOriginals,
        piece: Range<u64>,
        source: u64,
        kept: bool,
    ) -> Result<Vec<Range<u64>>, Error> {
        if !kept {
            return Ok(vec![piece]);
        }
        let mut found: Vec<Range<u64>> = known
            .within(source..source + (piece.end - piece.start))
            .map(|(start, bytes)| {
                let start = piece.start + (start - source);
                start..start + bytes.len() as u64
            })
            .collect();
        let mut pending: Vec<Range<u64>> = Vec::new();
        let mut count = 0;
        self.overlay.for_each(piece, |offset, _| {
            count += 1;
            // The result is refused below, so the rest needs no memory.
            let full = pending.len() > MAX_ORIGINAL_RANGES;
            match pending.last_mut() {
                Some(last) if last.end == offset => last.end += 1,
                _ if full => {}
                _ => pending.push(offset..offset + 1),
            }
        })?;
        if count > MAX_ORIGINAL_BYTES {
            return Err(TOO_MANY_BYTES);
        }
        if pending.len() > MAX_ORIGINAL_RANGES {
            return Err(TOO_MANY_RANGES);
        }
        found.append(&mut pending);
        found.sort_unstable_by_key(|range| range.start);
        let mut merged: Vec<Range<u64>> = Vec::with_capacity(found.len());
        for range in found {
            match merged.last_mut() {
                Some(last) if range.start <= last.end => last.end = last.end.max(range.end),
                _ => merged.push(range),
            }
        }
        Ok(merged)
    }

    /// Take a byte one step back: a pending change to the value in the file, and a
    /// byte of the file to its value from before the last saved edit. A byte
    /// without such an edit stays.
    pub(crate) fn restore_older<const N: usize>(
        &mut self,
        offset: FileOffset,
        value: OlderValue,
    ) -> Result<(), Error> {
        self.check_range(offset, N as u64)?;
        let places: [_; N] = std::array::from_fn(|at| offset.get() + at as u64);
        let changed = places.map(|at| self.is_byte_modified(FileOffset::new(at)));
        let known = self.saved_edits.as_ref().map(|edits| match value {
            OlderValue::Previous => &edits.previous,
            OlderValue::First => &edits.first,
        });
        let older = places.map(|at| {
            let source = self.layout.source_offset(at)?;
            known?.get(FileOffset::new(source))
        });
        // Previous leads away from the saved value and back to it. It does not walk
        // through more saves before the next one.
        let to_file = value == OlderValue::Previous && changed.contains(&true);
        if to_file || older.iter().all(Option::is_none) {
            return match N {
                1 => self.restore_byte(offset),
                _ => self.restore_word(offset),
            };
        }
        let mut bytes = [0; N];
        for (index, byte) in bytes.iter_mut().enumerate() {
            *byte = match older[index] {
                Some(value) => value,
                None => self.saved_byte(places[index])?,
            };
        }
        self.overwrite(offset, &bytes)
    }

    /// The value that a byte has in the file, or its own for an inserted byte.
    fn saved_byte(&mut self, offset: u64) -> Result<u8, Error> {
        let mut byte = [0];
        match self.layout.source_offset(offset) {
            Some(source) => Self::read_source_exact(&mut self.source, source, &mut byte)?,
            None => {
                self.read_at(FileOffset::new(offset), &mut byte)?;
            }
        }
        Ok(byte[0])
    }

    /// Take a byte one step back, see [`Self::restore_older`].
    pub fn restore_older_byte(&mut self, offset: FileOffset) -> Result<(), Error> {
        self.restore_older::<1>(offset, OlderValue::Previous)
    }

    /// Whether a saved edit changed the byte and it does not have its first value.
    #[must_use]
    pub fn has_first_value(&self, offset: FileOffset) -> bool {
        self.saved_edits.as_ref().is_some_and(|edits| {
            self.layout
                .source_offset(offset.get())
                .is_some_and(|source| edits.first.get(FileOffset::new(source)).is_some())
        })
    }
}

#[cfg(test)]
#[path = "originals_tests.rs"]
mod tests;
