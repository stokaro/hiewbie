//! Two files side by side, with anchors that say which bytes belong together.
//!
//! An anchor pairs an offset of the left file with one of the right file. From
//! there both go on byte by byte up to the next anchor. The first bytes of both files
//! are an anchor too, unless another one uses them. Bytes that then have no
//! partner are on one side only. Nothing here changes a file, and no step reads
//! more than its budget.

mod align;

use std::ops::Range;

pub use align::{AlignProgress, Aligned, AnchorSearch};

use crate::{ByteSource, Document, Error, FileOffset, MAX_READ_BYTES};

pub const MAX_ANCHORS: usize = 4096;

/// Offsets of the same place in both files.
#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub struct Anchor {
    pub left: u64,
    pub right: u64,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum PartKind {
    /// Bytes with a partner. They are equal or changed.
    Paired,
    LeftOnly,
    RightOnly,
}

/// A piece of the alignment. A side without bytes has the place where the others
/// would stand.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Part {
    pub kind: PartKind,
    pub left: u64,
    pub right: u64,
    pub length: u64,
}

/// The lengths of both files and how they belong together.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Alignment {
    left_len: u64,
    right_len: u64,
    anchors: Vec<Anchor>,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Side {
    Left,
    Right,
}

/// Bytes that differ, with the offsets of both files.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Difference {
    pub kind: PartKind,
    pub left: u64,
    pub right: u64,
    pub length: u64,
}

impl Alignment {
    /// Both files from their first bytes.
    #[must_use]
    pub const fn new(left_len: u64, right_len: u64) -> Self {
        Self {
            left_len,
            right_len,
            anchors: Vec::new(),
        }
    }

    #[must_use]
    pub fn anchors(&self) -> &[Anchor] {
        &self.anchors
    }

    #[must_use]
    pub const fn length(&self, side: Side) -> u64 {
        match side {
            Side::Left => self.left_len,
            Side::Right => self.right_len,
        }
    }

    /// Add an anchor. Anchors that would cross the new one go away, because the
    /// same byte cannot have two partners.
    pub fn set(&mut self, anchor: Anchor) -> Result<(), Error> {
        for (offset, length) in [(anchor.left, self.left_len), (anchor.right, self.right_len)] {
            if offset >= length {
                return Err(Error::OutOfBounds {
                    offset,
                    length: 1,
                    document_len: length,
                });
            }
        }
        self.anchors.retain(|other| {
            other.left < anchor.left && other.right < anchor.right
                || other.left > anchor.left && other.right > anchor.right
        });
        if self.anchors.len() == MAX_ANCHORS {
            return Err(Error::Unavailable("There are too many anchors"));
        }
        let at = self.anchors.partition_point(|other| *other < anchor);
        self.anchors.insert(at, anchor);
        Ok(())
    }

    /// Forget all anchors, so that both files begin together again.
    pub fn clear(&mut self) {
        self.anchors.clear();
    }

    /// Use the anchors with other lengths, after a file was read again. Returns
    /// how many of them have no place any more.
    pub fn resize(&mut self, left_len: u64, right_len: u64) -> usize {
        (self.left_len, self.right_len) = (left_len, right_len);
        let before = self.anchors.len();
        self.anchors
            .retain(|anchor| anchor.left < left_len && anchor.right < right_len);
        before - self.anchors.len()
    }

    /// The pieces in the order of both files. Each byte of each file is in one.
    #[must_use]
    pub fn parts(&self) -> Vec<Part> {
        let mut parts = Vec::with_capacity(3 * self.anchors.len() + 3);
        let mut push = |kind, left, right, length| {
            if length > 0 {
                parts.push(Part {
                    kind,
                    left,
                    right,
                    length,
                });
            }
        };
        // Both files begin together, unless the first anchor pairs the first byte
        // of one of them with a later byte of the other.
        let origin = Anchor { left: 0, right: 0 };
        let (first, later) = match self.anchors.split_first() {
            Some((first, later)) if first.left == 0 || first.right == 0 => (*first, later),
            _ => (origin, &self.anchors[..]),
        };
        push(PartKind::LeftOnly, 0, 0, first.left);
        push(PartKind::RightOnly, 0, 0, first.right);
        let end = Anchor {
            left: self.left_len,
            right: self.right_len,
        };
        let starts = std::iter::once(first).chain(later.iter().copied());
        let ends = later.iter().copied().chain([end]);
        for (start, end) in starts.zip(ends) {
            let (left, right) = (end.left - start.left, end.right - start.right);
            let common = left.min(right);
            push(PartKind::Paired, start.left, start.right, common);
            push(
                PartKind::LeftOnly,
                start.left + common,
                start.right + common,
                left - common,
            );
            push(
                PartKind::RightOnly,
                end.left,
                start.right + common,
                right - common,
            );
        }
        parts
    }

    /// The place in the other file that belongs to an offset. Without a partner it
    /// is the place where the byte would stand.
    #[must_use]
    pub fn partner(&self, side: Side, offset: u64) -> u64 {
        for part in self.parts() {
            let (here, there, has_bytes) = match side {
                Side::Left => (part.left, part.right, part.kind != PartKind::RightOnly),
                Side::Right => (part.right, part.left, part.kind != PartKind::LeftOnly),
            };
            if has_bytes && (here..here + part.length).contains(&offset) {
                return if part.kind == PartKind::Paired {
                    there + (offset - here)
                } else {
                    there
                };
            }
        }
        self.length(match side {
            Side::Left => Side::Right,
            Side::Right => Side::Left,
        })
    }
}

/// Where a scan is: a part, and the offset in it.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
struct Position {
    part: usize,
    offset: u64,
}

/// The search for the next or the previous difference, in steps.
#[derive(Clone, Debug)]
pub struct DifferenceScan {
    parts: Vec<Part>,
    at: Position,
    backward: bool,
    /// The changed bytes that the scan is in: the end for a search backward, and
    /// otherwise the start.
    edge: Option<Position>,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum DifferenceProgress {
    Found(Difference),
    /// The scan goes on at this offset of the left file.
    Pending(u64),
    Finished,
}

impl DifferenceScan {
    /// Differences from the first byte of both files.
    #[must_use]
    pub fn all(alignment: &Alignment) -> Self {
        Self {
            parts: alignment.parts(),
            at: Position { part: 0, offset: 0 },
            backward: false,
            edge: None,
        }
    }

    /// The first difference behind the one at `offset`, or the last one before it.
    #[must_use]
    pub fn from(alignment: &Alignment, side: Side, offset: u64, backward: bool) -> Self {
        let parts = alignment.parts();
        let place = parts
            .iter()
            .enumerate()
            .find_map(|(index, part)| {
                let (start, has_bytes) = match side {
                    Side::Left => (part.left, part.kind != PartKind::RightOnly),
                    Side::Right => (part.right, part.kind != PartKind::LeftOnly),
                };
                (has_bytes && (start..start + part.length).contains(&offset)).then(|| Position {
                    part: index,
                    offset: offset - start,
                })
            })
            .unwrap_or(Position {
                part: parts.len(),
                offset: 0,
            });
        Self {
            parts,
            at: place,
            backward,
            edge: None,
        }
    }

    /// Leave the difference at the start, if there is one, and compare at most
    /// `budget` bytes of each file.
    pub fn step<L: ByteSource, R: ByteSource>(
        &mut self,
        left: &mut Document<L>,
        right: &mut Document<R>,
        budget: usize,
    ) -> Result<DifferenceProgress, Error> {
        if self.backward {
            self.step_back(left, right, budget)
        } else {
            self.step_on(left, right, budget)
        }
    }

    fn step_on<L: ByteSource, R: ByteSource>(
        &mut self,
        left: &mut Document<L>,
        right: &mut Document<R>,
        budget: usize,
    ) -> Result<DifferenceProgress, Error> {
        let Some(part) = self.parts.get(self.at.part).copied() else {
            return Ok(DifferenceProgress::Finished);
        };
        if part.kind != PartKind::Paired {
            let found = part.rest(self.at.offset);
            self.next_part();
            return Ok(DifferenceProgress::Found(found));
        }
        let (a, b) = read_both(&part, self.at.offset, budget, left, right)?;
        for (index, (x, y)) in a.iter().zip(&b).enumerate() {
            let here = Position {
                part: self.at.part,
                offset: self.at.offset + index as u64,
            };
            match (self.edge, x == y) {
                (None, false) => self.edge = Some(here),
                (Some(start), true) => {
                    self.edge = None;
                    self.at = here;
                    return Ok(DifferenceProgress::Found(
                        part.slice(start.offset..here.offset),
                    ));
                }
                _ => {}
            }
        }
        self.at.offset += a.len() as u64;
        if self.at.offset < part.length {
            return Ok(DifferenceProgress::Pending(part.left + self.at.offset));
        }
        self.next_part();
        Ok(match self.edge.take() {
            Some(start) => DifferenceProgress::Found(part.slice(start.offset..part.length)),
            None if self.at.part == self.parts.len() => DifferenceProgress::Finished,
            None => DifferenceProgress::Pending(part.left + part.length),
        })
    }

    fn step_back<L: ByteSource, R: ByteSource>(
        &mut self,
        left: &mut Document<L>,
        right: &mut Document<R>,
        budget: usize,
    ) -> Result<DifferenceProgress, Error> {
        if self.at.offset == 0 {
            let edge = self.edge.take();
            if let (Some(end), Some(part)) = (edge, self.parts.get(self.at.part)) {
                return Ok(DifferenceProgress::Found(part.slice(0..end.offset)));
            }
            let Some(before) = self.at.part.checked_sub(1) else {
                return Ok(DifferenceProgress::Finished);
            };
            self.at = Position {
                part: before,
                offset: self.parts[before].length,
            };
        }
        let part = self.parts[self.at.part];
        if part.kind != PartKind::Paired {
            let found = part.slice(0..self.at.offset);
            self.at.offset = 0;
            return Ok(DifferenceProgress::Found(found));
        }
        let length = self.at.offset.min(budget.clamp(1, MAX_READ_BYTES) as u64);
        let start = self.at.offset - length;
        let (a, b) = read_both(&part, start, length as usize, left, right)?;
        for (index, (x, y)) in a.iter().zip(&b).enumerate().rev() {
            let behind = Position {
                part: self.at.part,
                offset: start + index as u64 + 1,
            };
            match (self.edge, x == y) {
                (None, false) => self.edge = Some(behind),
                (Some(end), true) => {
                    self.edge = None;
                    self.at = behind;
                    return Ok(DifferenceProgress::Found(
                        part.slice(behind.offset..end.offset),
                    ));
                }
                _ => {}
            }
        }
        self.at.offset = start;
        Ok(DifferenceProgress::Pending(part.left + start))
    }

    fn next_part(&mut self) {
        self.at = Position {
            part: self.at.part + 1,
            offset: 0,
        };
    }
}

impl Part {
    fn slice(&self, range: Range<u64>) -> Difference {
        let offset = |start: u64, moves: bool| if moves { start + range.start } else { start };
        Difference {
            kind: self.kind,
            left: offset(self.left, self.kind != PartKind::RightOnly),
            right: offset(self.right, self.kind != PartKind::LeftOnly),
            length: range.end - range.start,
        }
    }

    fn rest(&self, from: u64) -> Difference {
        self.slice(from..self.length)
    }
}

/// The same bytes of both files. A file that became shorter is an error.
fn read_both<L: ByteSource, R: ByteSource>(
    part: &Part,
    offset: u64,
    budget: usize,
    left: &mut Document<L>,
    right: &mut Document<R>,
) -> Result<(Vec<u8>, Vec<u8>), Error> {
    let length = (part.length - offset).min(budget.clamp(1, MAX_READ_BYTES) as u64) as usize;
    let (mut a, mut b) = (vec![0; length], vec![0; length]);
    let first = left.read_at(FileOffset::new(part.left + offset), &mut a)?;
    let second = right.read_at(FileOffset::new(part.right + offset), &mut b)?;
    let count = first.min(second);
    if count == 0 {
        return Err(Error::Unavailable(
            "One of the files is shorter than before",
        ));
    }
    a.truncate(count);
    b.truncate(count);
    Ok((a, b))
}

#[cfg(test)]
#[path = "compare_tests.rs"]
mod tests;
