//! Stage an overlapping block transfer using shared pieces and sparse patches.

use std::{mem::size_of, ops::Range, sync::Arc};

use super::{
    ByteSource, Document, DocumentRevision, Edit, MAX_HISTORY_BYTES, MAX_PENDING_BYTES,
    MAX_READ_BYTES, Origin, Splice,
};
use crate::{BlockPlacement, BlockTransfer, Error, FileOffset, formats::FileRange};

#[derive(Debug)]
pub(crate) struct BlockTransferJob {
    revision: DocumentRevision,
    pub(crate) source: FileRange,
    pub(crate) destination: FileOffset,
    transfer: BlockTransfer,
    pub(crate) placement: BlockPlacement,
    checked: u64,
    changed: bool,
    input: Vec<u8>,
    compare: Option<Vec<u8>>,
}

impl BlockTransferJob {
    pub(crate) const fn progress(&self) -> (u64, u64) {
        (self.checked, self.source.len)
    }

    fn validate<S: ByteSource>(&self, document: &Document<S>) -> Result<(), Error> {
        if !self.revision.matches(document) {
            return Err(Error::Block("The document changed during block transfer"));
        }
        Ok(())
    }

    pub(crate) fn check_chunk<S: ByteSource>(
        &mut self,
        document: &mut Document<S>,
    ) -> Result<bool, Error> {
        self.validate(document)?;
        if self.checked == self.source.len {
            return Ok(true);
        }
        let count = (self.source.len - self.checked).min(self.input.len() as u64) as usize;
        let source = FileOffset::new(self.source.offset.get() + self.checked);
        document.read_at(source, &mut self.input[..count])?;
        if let Some(compare) = &mut self.compare {
            let destination = FileOffset::new(self.destination.get() + self.checked);
            document.read_at(destination, &mut compare[..count])?;
            self.changed |= self.input[..count] != compare[..count];
        }
        self.checked += count as u64;
        Ok(self.checked == self.source.len)
    }

    pub(crate) fn apply<S: ByteSource>(
        self,
        document: &mut Document<S>,
    ) -> Result<Option<FileOffset>, Error> {
        self.validate(document)?;
        if self.checked != self.source.len {
            return Err(Error::Block("Block transfer validation is incomplete"));
        }
        if !self.changed {
            return Ok(None);
        }
        document
            .publish_transfer(self.source, self.destination, self.transfer, self.placement)
            .map(Some)
    }
}

impl<S: ByteSource> Document<S> {
    /// Stage one copy or move. Offsets identify the starting document.
    ///
    /// Overwrite moves remove only the source bytes outside the destination.
    /// Insert moves remove the source and insert at the corresponding position
    /// in the shortened layout. An insertion into the same block is a no-op.
    /// Returns the final destination of a changed block.
    pub fn transfer_block(
        &mut self,
        source: FileRange,
        destination: FileOffset,
        transfer: BlockTransfer,
        placement: BlockPlacement,
    ) -> Result<Option<FileOffset>, Error> {
        let Some(mut job) = self.prepare_transfer(source, destination, transfer, placement)? else {
            return Ok(None);
        };
        while !job.check_chunk(self)? {}
        job.apply(self)
    }

    pub(crate) fn prepare_transfer(
        &self,
        source: FileRange,
        destination: FileOffset,
        transfer: BlockTransfer,
        placement: BlockPlacement,
    ) -> Result<Option<BlockTransferJob>, Error> {
        self.check_range(source.offset, source.len)?;
        let overwriting = placement == BlockPlacement::Overwrite;
        self.check_range(destination, if overwriting { source.len } else { 0 })?;

        let start = source.offset.get();
        let end = start + source.len;
        let at = destination.get();
        let copying = transfer == BlockTransfer::Copy;
        if source.len == 0
            || (at == start && (overwriting || !copying))
            || (!copying && !overwriting && (start..=end).contains(&at))
        {
            return Ok(None);
        }

        if copying && !overwriting {
            self.len.checked_add(source.len).ok_or(Error::OutOfBounds {
                offset: at,
                length: source.len,
                document_len: self.len,
            })?;
        }
        let compare = copying && overwriting;
        let capacity = source.len.min(MAX_READ_BYTES as u64) as usize;
        Ok(Some(BlockTransferJob {
            revision: self.revision()?,
            source,
            destination,
            transfer,
            placement,
            checked: 0,
            changed: !compare,
            input: vec![0; capacity],
            compare: compare.then(|| vec![0; capacity]),
        }))
    }

    fn publish_transfer(
        &mut self,
        source: FileRange,
        destination: FileOffset,
        transfer: BlockTransfer,
        placement: BlockPlacement,
    ) -> Result<FileOffset, Error> {
        let mapped = self.map_transfer(source.len);
        let start = source.offset.get();
        let end = start + source.len;
        let at = destination.get();
        let copying = transfer == BlockTransfer::Copy;
        let snapshot = &self.layout;
        let source_patches = if mapped {
            Vec::new()
        } else {
            self.patches_in(start..end)?
        };
        let mut final_at = at;
        let (edit, patch_count) = if placement == BlockPlacement::Overwrite {
            let destination_end = at + source.len;
            let replaced = if mapped {
                Vec::new()
            } else {
                self.patches_in(at..destination_end)?
            };
            let placed = Arc::new(snapshot.splice_snapshot(
                at,
                source.len,
                snapshot,
                start..end,
                copying,
            )?);
            let placed_patches = source_patches.len();
            let mut retained = self.overlay.memory_len() - replaced.len() + placed_patches;
            let placement = Splice {
                offset: at,
                removed_len: source.len,
                inserted_len: source.len,
                before: Arc::clone(snapshot),
                after: Arc::clone(&placed),
                removed_patches: replaced,
                inserted_patches: relocate_patches(source_patches, start, at),
                literal_bytes: 0,
            };
            if copying {
                (Edit::Splice(placement), retained)
            } else {
                let vacated = if start < at {
                    start..end.min(at)
                } else {
                    start.max(destination_end)..end
                };
                if vacated.start < at {
                    final_at -= vacated.end - vacated.start;
                }
                let cleared = self.removal(placed, vacated, mapped)?;
                retained -= cleared.removed_patches.len();
                (Edit::Move(Box::new([placement, cleared])), retained)
            }
        } else if copying {
            let after = snapshot.splice_snapshot(at, 0, snapshot, start..end, true)?;
            let patch_count = self.overlay.memory_len() + source_patches.len();
            (
                Edit::Splice(Splice {
                    offset: at,
                    removed_len: 0,
                    inserted_len: source.len,
                    before: Arc::clone(snapshot),
                    after: Arc::new(after),
                    removed_patches: Vec::new(),
                    inserted_patches: relocate_patches(source_patches, start, at),
                    literal_bytes: 0,
                }),
                patch_count,
            )
        } else {
            if at > end {
                final_at -= source.len;
            }
            let removal = self.removal(Arc::clone(snapshot), start..end, mapped)?;
            let shortened = &removal.after;
            let after = shortened.splice_snapshot(final_at, 0, snapshot, start..end, false)?;
            let placement = Splice {
                offset: final_at,
                removed_len: 0,
                inserted_len: source.len,
                before: Arc::clone(shortened),
                after: Arc::new(after),
                removed_patches: Vec::new(),
                inserted_patches: relocate_patches(source_patches, start, final_at),
                literal_bytes: 0,
            };
            (
                Edit::Move(Box::new([removal, placement])),
                self.overlay.memory_len(),
            )
        };
        if mapped {
            let after = match edit {
                Edit::Splice(edit) => edit.after,
                Edit::Move(edits) => Arc::clone(&edits[1].after),
                _ => return Err(Error::Unavailable("Missing block transfer layout")),
            };
            let removed = if placement == BlockPlacement::Overwrite {
                source.len
            } else {
                0
            };
            self.transfer_mapped(start..end, at..at + removed, copying, after)?;
            return Ok(FileOffset::new(final_at));
        }
        if patch_count > MAX_PENDING_BYTES {
            return Err(Error::LimitExceeded {
                resource: "pending edited bytes",
                limit: MAX_PENDING_BYTES,
            });
        }
        self.commit_edit(edit)?;
        Ok(FileOffset::new(final_at))
    }

    pub(super) fn patches_in(&self, range: Range<u64>) -> Result<Vec<(u64, u8)>, Error> {
        let mut patches = Vec::new();
        let maximum = MAX_HISTORY_BYTES / size_of::<(u64, u8)>();
        for (&offset, &byte) in self.overlay.memory().range(range) {
            if patches.len() == maximum {
                return Err(Error::LimitExceeded {
                    resource: "undo/redo payload bytes",
                    limit: MAX_HISTORY_BYTES,
                });
            }
            patches.push((offset, byte));
        }
        Ok(patches)
    }

    fn removal(
        &self,
        before: Arc<super::Layout>,
        range: Range<u64>,
        mapped: bool,
    ) -> Result<Splice, Error> {
        let offset = range.start;
        let removed_len = range.end - offset;
        let after = Arc::new(before.splice(offset, removed_len, 0, Origin::Fill(0))?);
        Ok(Splice {
            offset,
            removed_len,
            inserted_len: 0,
            before,
            after,
            removed_patches: if mapped {
                Vec::new()
            } else {
                self.patches_in(range)?
            },
            inserted_patches: Vec::new(),
            literal_bytes: 0,
        })
    }
}

fn relocate_patches(mut patches: Vec<(u64, u8)>, start: u64, at: u64) -> Vec<(u64, u8)> {
    for (offset, _) in &mut patches {
        *offset = at + (*offset - start);
    }
    patches
}
