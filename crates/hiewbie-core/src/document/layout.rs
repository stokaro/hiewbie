//! Checked pieces over the immutable source and staged insertions.

use std::{ops::Range, sync::Arc};

use crate::{EditSnapshot, Error};

pub(super) const MAX_PIECES: usize = 4096;

#[derive(Clone, Debug)]
pub(super) enum Origin {
    Source(u64),
    CopiedSource(u64),
    Fill(u8),
    Literal {
        bytes: Arc<[u8]>,
        start: usize,
        // A complete cell typed at Hex EOF can be restored by shortening
        // the transaction. An explicit insertion has no saved origin.
        hex_append: bool,
    },
    Pattern {
        bytes: Arc<[u8]>,
        phase: usize,
        source: Option<u64>,
    },
    /// Bytes of [`random`](super::random) from `start` on.
    Random {
        seed: u64,
        start: u64,
        source: Option<u64>,
    },
    Snapshot {
        snapshot: Arc<dyn EditSnapshot>,
        start: u64,
        source: Option<u64>,
    },
}

impl Origin {
    fn advance(&self, by: u64) -> Self {
        match self {
            Self::Source(offset) => Self::Source(offset + by),
            Self::CopiedSource(offset) => Self::CopiedSource(offset + by),
            Self::Fill(byte) => Self::Fill(*byte),
            Self::Literal {
                bytes,
                start,
                hex_append,
            } => Self::Literal {
                bytes: Arc::clone(bytes),
                start: start + by as usize,
                hex_append: *hex_append && by == 0,
            },
            Self::Pattern {
                bytes,
                phase,
                source,
            } => Self::Pattern {
                bytes: Arc::clone(bytes),
                phase: pattern_phase(*phase, by, bytes.len()),
                source: source.map(|at| at + by),
            },
            Self::Random {
                seed,
                start,
                source,
            } => Self::Random {
                seed: *seed,
                start: start + by,
                source: source.map(|at| at + by),
            },
            Self::Snapshot {
                snapshot,
                start,
                source,
            } => Self::Snapshot {
                snapshot: Arc::clone(snapshot),
                start: start + by,
                source: source.map(|at| at + by),
            },
        }
    }

    pub(super) fn source_at(&self, relative: u64) -> Option<u64> {
        match self {
            Self::Source(at)
            | Self::Snapshot {
                source: Some(at), ..
            }
            | Self::Random {
                source: Some(at), ..
            }
            | Self::Pattern {
                source: Some(at), ..
            } => Some(at + relative),
            _ => None,
        }
    }

    fn joins(&self, len: u64, next: &Self) -> bool {
        match (self, next) {
            (Self::Source(a), Self::Source(b)) | (Self::CopiedSource(a), Self::CopiedSource(b)) => {
                a + len == *b
            }
            (Self::Fill(a), Self::Fill(b)) => a == b,
            (
                Self::Literal {
                    bytes: a,
                    start: left,
                    ..
                },
                Self::Literal {
                    bytes: b,
                    start: right,
                    ..
                },
            ) => Arc::ptr_eq(a, b) && left + len as usize == *right,
            (
                Self::Pattern {
                    bytes: a,
                    phase: left,
                    source: first,
                },
                Self::Pattern {
                    bytes: b,
                    phase: right,
                    source: second,
                },
            ) => {
                Arc::ptr_eq(a, b)
                    && pattern_phase(*left, len, a.len()) == *right
                    && first.map(|at| at + len) == *second
            }
            (
                Self::Random {
                    seed: a,
                    start: left,
                    source: first,
                },
                Self::Random {
                    seed: b,
                    start: right,
                    source: second,
                },
            ) => a == b && left + len == *right && first.map(|at| at + len) == *second,
            (
                Self::Snapshot {
                    snapshot: a,
                    start: left,
                    source: first,
                },
                Self::Snapshot {
                    snapshot: b,
                    start: right,
                    source: second,
                },
            ) => Arc::ptr_eq(a, b) && left + len == *right && first.map(|at| at + len) == *second,
            _ => false,
        }
    }
}

#[derive(Clone, Debug)]
pub(super) struct Piece {
    pub start: u64,
    pub end: u64,
    pub origin: Origin,
}

impl Piece {
    /// The bytes are those of the file, apart from the overlay.
    pub fn is_kept(&self) -> bool {
        matches!(self.origin, Origin::Source(_))
    }
}

#[derive(Debug)]
pub(super) struct Layout {
    pub pieces: Vec<Piece>,
}

impl Layout {
    pub fn original(len: u64) -> Self {
        Self {
            pieces: if len == 0 {
                Vec::new()
            } else {
                vec![Piece {
                    start: 0,
                    end: len,
                    origin: Origin::Source(0),
                }]
            },
        }
    }

    pub fn is_original(&self, len: u64) -> bool {
        match self.pieces.as_slice() {
            [] => len == 0,
            [
                Piece {
                    end,
                    origin: Origin::Source(0),
                    ..
                },
            ] => *end == len,
            _ => false,
        }
    }

    pub fn len(&self) -> u64 {
        self.pieces.last().map_or(0, |piece| piece.end)
    }

    pub fn first_piece(&self, offset: u64) -> usize {
        self.pieces.partition_point(|piece| piece.end <= offset)
    }

    pub fn source_offset(&self, offset: u64) -> Option<u64> {
        let piece = self.pieces.get(self.first_piece(offset))?;
        piece.origin.source_at(offset - piece.start)
    }

    pub fn is_modified(&self, offset: u64) -> bool {
        self.pieces
            .get(self.first_piece(offset))
            .is_some_and(|piece| !matches!(piece.origin, Origin::Source(_)))
    }

    pub fn with_pattern(&self, at: u64, end: u64, bytes: Arc<[u8]>) -> Result<Self, Error> {
        self.with_replacement(at, end, |start, source| Origin::Pattern {
            phase: pattern_phase(0, start, bytes.len()),
            bytes: Arc::clone(&bytes),
            source,
        })
    }

    pub fn with_replacement(
        &self,
        at: u64,
        end: u64,
        origin: impl Fn(u64, Option<u64>) -> Origin,
    ) -> Result<Self, Error> {
        self.splice_with(at, end - at, |next| {
            for piece in &self.pieces[self.first_piece(at)..] {
                let start = at.max(piece.start);
                let stop = end.min(piece.end);
                if start >= stop {
                    break;
                }
                next.push(
                    stop - start,
                    origin(start - at, piece.origin.source_at(start - piece.start)),
                );
            }
        })
    }

    pub fn retained_bytes(&self) -> usize {
        self.pieces.capacity() * std::mem::size_of::<Piece>()
    }

    pub fn splice(
        &self,
        at: u64,
        removed: u64,
        inserted: u64,
        origin: Origin,
    ) -> Result<Self, Error> {
        self.splice_with(at, removed, |next| next.push(inserted, origin))
    }

    pub fn splice_snapshot(
        &self,
        at: u64,
        removed: u64,
        snapshot: &Self,
        range: Range<u64>,
        copying: bool,
    ) -> Result<Self, Error> {
        self.splice_with(at, removed, |next| {
            next.copy_slice(snapshot, range, copying);
        })
    }

    fn splice_with(
        &self,
        at: u64,
        removed: u64,
        insert: impl FnOnce(&mut Self),
    ) -> Result<Self, Error> {
        let mut next = Self {
            pieces: Vec::with_capacity(self.pieces.len() + 2),
        };
        next.copy_slice(self, 0..at, false);
        insert(&mut next);
        next.copy_slice(self, at + removed..self.len(), false);
        if next.pieces.len() > MAX_PIECES {
            return Err(Error::LimitExceeded {
                resource: "document pieces",
                limit: MAX_PIECES,
            });
        }
        Ok(next)
    }

    fn copy_slice(&mut self, source: &Self, range: Range<u64>, copying: bool) {
        for piece in &source.pieces[source.first_piece(range.start)..] {
            let end = piece.end.min(range.end);
            let start = piece.start.max(range.start);
            if start >= end {
                break;
            }
            let mut origin = piece.origin.advance(start - piece.start);
            // A copied, split or shifted piece is no longer the typed cell.
            if let Origin::Literal { hex_append, .. } = &mut origin
                && (copying || self.len() != start || end != piece.end)
            {
                *hex_append = false;
            }
            if copying {
                match &mut origin {
                    Origin::Source(offset) => origin = Origin::CopiedSource(*offset),
                    Origin::Pattern { source, .. }
                    | Origin::Random { source, .. }
                    | Origin::Snapshot { source, .. } => *source = None,
                    _ => {}
                }
            }
            self.push(end - start, origin);
        }
    }

    fn push(&mut self, len: u64, origin: Origin) {
        if len == 0 {
            return;
        }
        let start = self.len();
        if let Some(last) = self.pieces.last_mut()
            && last.origin.joins(last.end - last.start, &origin)
        {
            last.end = start + len;
            return;
        }
        self.pieces.push(Piece {
            start,
            end: start + len,
            origin,
        });
    }
}

pub(super) fn pattern_phase(phase: usize, offset: u64, width: usize) -> usize {
    (phase + (offset % width as u64) as usize) % width
}
