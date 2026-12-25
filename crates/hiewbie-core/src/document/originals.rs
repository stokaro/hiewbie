//! The bytes that saved edits replaced (`save_edit_undo`).

use std::ops::Range;

use super::{ByteSource, Document};
use crate::{Error, FileOffset, MAX_READ_BYTES};

/// The most original bytes that are kept for one file.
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

/// The bytes of a file from before its saved edits, at offsets of the file as it
/// is now. The ranges are in ascending order and do not touch each other.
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

/// Where one step back from the current value of some bytes leads.
enum Older<const N: usize> {
    /// To the value in the file.
    Saved,
    /// Nowhere, this is the first value.
    First,
    Original([u8; N]),
}

impl<S: ByteSource> Document<S> {
    /// Let F3 reach the bytes from before saved edits.
    pub fn keep_originals(&mut self, originals: Option<SavedOriginals>) {
        self.originals = originals;
    }

    #[must_use]
    pub const fn originals(&self) -> Option<&SavedOriginals> {
        self.originals.as_ref()
    }

    /// The originals that belong to the file once the pending edits are saved.
    /// A byte that the save gives its first value back has none, and an inserted
    /// byte has none either.
    pub fn originals_after_save(&mut self) -> Result<SavedOriginals, Error> {
        let known = self.originals.clone().unwrap_or_default();
        let layout = std::sync::Arc::clone(&self.layout);
        let mut next = SavedOriginals::default();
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
            for range in self.replaced_ranges(&known, place, source, piece.is_kept())? {
                let mut at = range.start;
                while at < range.end {
                    let length = (range.end - at).min(MAX_READ_BYTES as u64);
                    let from = source + (at - piece.start);
                    let mut before = vec![0; length as usize];
                    Self::read_source_exact(&mut self.source, from, &mut before)?;
                    for (start, bytes) in known.within(from..from + length) {
                        let start = (start - from) as usize;
                        before[start..start + bytes.len()].copy_from_slice(bytes);
                    }
                    let mut after = vec![0; length as usize];
                    self.read_at(FileOffset::new(at), &mut after)?;
                    let mut start = 0;
                    for run in before
                        .iter()
                        .zip(&after)
                        .collect::<Vec<_>>()
                        .chunk_by(|a, b| (a.0 == a.1) == (b.0 == b.1))
                    {
                        if run[0].0 != run[0].1 {
                            next.push(
                                FileOffset::new(at + start as u64),
                                &before[start..start + run.len()],
                            )?;
                        }
                        start += run.len();
                    }
                    at += length;
                }
            }
        }
        Ok(next)
    }

    /// Where the bytes of one piece can differ from their first value, in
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

    /// Take a byte one step back: a pending change to the value in the file, and
    /// a byte of the file to its value from before the saved edits. A byte that
    /// has its first value stays.
    pub fn restore_older_byte(&mut self, offset: FileOffset) -> Result<(), Error> {
        match self.older_bytes::<1>(offset)? {
            Older::Saved => self.restore_byte(offset),
            Older::First => Ok(()),
            Older::Original(bytes) => self.overwrite(offset, &bytes),
        }
    }

    /// [`Self::restore_older_byte`] for the two bytes of a character.
    pub(crate) fn restore_older_word(&mut self, offset: FileOffset) -> Result<(), Error> {
        match self.older_bytes::<2>(offset)? {
            Older::Saved => self.restore_word(offset),
            Older::First => Ok(()),
            Older::Original(bytes) => self.overwrite(offset, &bytes),
        }
    }

    fn older_bytes<const N: usize>(&mut self, offset: FileOffset) -> Result<Older<N>, Error> {
        self.check_range(offset, N as u64)?;
        let Some(originals) = &self.originals else {
            return Ok(Older::Saved);
        };
        let places: [_; N] = std::array::from_fn(|at| offset.get() + at as u64);
        let known = places.map(|at| {
            let source = self.layout.source_offset(at)?;
            originals.get(FileOffset::new(source))
        });
        if known.iter().all(Option::is_none) {
            return Ok(Older::Saved);
        }
        let changed = places.map(|at| self.is_byte_modified(FileOffset::new(at)));
        let mut current = [0; N];
        self.read_at(offset, &mut current)?;
        // A changed byte without an original has its first value in the file.
        if (0..N).all(|at| known[at].map_or(!changed[at], |byte| byte == current[at])) {
            return Ok(Older::First);
        }
        if changed.contains(&true) {
            return Ok(Older::Saved);
        }
        Ok(Older::Original(std::array::from_fn(|at| {
            known[at].unwrap_or(current[at])
        })))
    }
}

#[cfg(test)]
#[path = "originals_tests.rs"]
mod tests;
