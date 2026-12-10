use crate::{FileOffset, formats::FileRange};

/// Number of bytes in the reference fill dialog's pattern.
pub const MAX_BLOCK_PATTERN_BYTES: usize = 20;

/// A nonempty pattern available to all command callers.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct BlockPattern {
    bytes: [u8; MAX_BLOCK_PATTERN_BYTES],
    len: u8,
}

impl BlockPattern {
    pub fn new(pattern: &[u8]) -> Result<Self, crate::Error> {
        if pattern.is_empty() {
            return Err(crate::Error::Block("Enter a nonempty fill pattern"));
        }
        if pattern.len() > MAX_BLOCK_PATTERN_BYTES {
            return Err(crate::Error::LimitExceeded {
                resource: "block fill pattern bytes",
                limit: MAX_BLOCK_PATTERN_BYTES,
            });
        }
        let mut bytes = [0; MAX_BLOCK_PATTERN_BYTES];
        bytes[..pattern.len()].copy_from_slice(pattern);
        Ok(Self {
            bytes,
            len: pattern.len() as u8,
        })
    }

    #[must_use]
    pub fn bytes(&self) -> &[u8] {
        &self.bytes[..usize::from(self.len)]
    }
}

/// Progress of a fill before it becomes a pending document edit.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum BlockFillProgress {
    Checking { checked: u64, total: u64 },
    Complete { changed: bool },
}

/// Which inclusive endpoint a block navigation command targets.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum BlockBoundary {
    First,
    Last,
}

/// Whether a transfer leaves the marked bytes in their original position.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum BlockTransfer {
    Copy,
    Move,
}

/// How a transfer places its starting-generation bytes at the destination.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum BlockPlacement {
    Overwrite,
    Insert,
}

/// A block with both marked bytes included in the file range.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct BlockSelection {
    pub range: FileRange,
    pub is_marking: bool,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum BlockMark {
    Tracking(FileOffset),
    Fixed {
        anchor: FileOffset,
        edge: FileOffset,
    },
}

impl BlockMark {
    pub(crate) fn selection(self, cursor: FileOffset, len: u64) -> Option<BlockSelection> {
        let (anchor, edge) = match self {
            Self::Tracking(anchor) => (anchor, cursor),
            Self::Fixed { anchor, edge } => (anchor, edge),
        };
        let first = anchor.min(edge);
        let last = anchor.max(edge);
        if last.get() >= len {
            return None;
        }
        Some(BlockSelection {
            range: FileRange {
                offset: first,
                len: last.get() - first.get() + 1,
            },
            is_marking: matches!(self, Self::Tracking(_)),
        })
    }

    pub(crate) fn finish(self, cursor: FileOffset) -> Self {
        match self {
            Self::Tracking(anchor) => Self::Fixed {
                anchor,
                edge: cursor,
            },
            fixed => fixed,
        }
    }

    pub(crate) fn resize(self, cursor: FileOffset) -> Self {
        let Self::Fixed { anchor, edge } = self else {
            return self;
        };
        let first = anchor.min(edge);
        let last = anchor.max(edge);
        if cursor <= first {
            Self::Fixed {
                anchor: cursor,
                edge: last,
            }
        } else {
            Self::Fixed {
                anchor: first,
                edge: cursor,
            }
        }
    }
}
