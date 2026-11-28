//! Checked pieces over the immutable source and staged insertions.

use std::sync::Arc;

use crate::Error;

pub(super) const MAX_PIECES: usize = 4096;

#[derive(Clone, Debug)]
pub(super) enum Origin {
    Source(u64),
    Fill(u8),
    Literal { bytes: Arc<[u8]>, start: usize },
}

impl Origin {
    fn advance(&self, by: u64) -> Self {
        match self {
            Self::Source(offset) => Self::Source(offset + by),
            Self::Fill(byte) => Self::Fill(*byte),
            Self::Literal { bytes, start } => Self::Literal {
                bytes: Arc::clone(bytes),
                start: start + by as usize,
            },
        }
    }

    fn joins(&self, len: u64, next: &Self) -> bool {
        match (self, next) {
            (Self::Source(a), Self::Source(b)) => a + len == *b,
            (Self::Fill(a), Self::Fill(b)) => a == b,
            (
                Self::Literal {
                    bytes: a,
                    start: left,
                },
                Self::Literal {
                    bytes: b,
                    start: right,
                },
            ) => Arc::ptr_eq(a, b) && left + len as usize == *right,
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
        match piece.origin {
            Origin::Source(source) => Some(source + (offset - piece.start)),
            _ => None,
        }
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
        let mut next = Self {
            pieces: Vec::with_capacity(self.pieces.len() + 2),
        };
        next.copy_slice(self, 0, at);
        next.push(inserted, origin);
        next.copy_slice(self, at + removed, self.len());
        if next.pieces.len() > MAX_PIECES {
            return Err(Error::LimitExceeded {
                resource: "document pieces",
                limit: MAX_PIECES,
            });
        }
        Ok(next)
    }

    fn copy_slice(&mut self, source: &Self, from: u64, to: u64) {
        for piece in &source.pieces[source.first_piece(from)..] {
            let end = piece.end.min(to);
            let start = piece.start.max(from);
            if start >= end {
                break;
            }
            self.push(end - start, piece.origin.advance(start - piece.start));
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
