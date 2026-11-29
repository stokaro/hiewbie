//! Stage an overlapping block transfer using shared pieces and sparse patches.

use std::{mem::size_of, ops::Range, sync::Arc};

use super::{
    ByteSource, Document, Edit, MAX_HISTORY_BYTES, MAX_PENDING_BYTES, MAX_READ_BYTES, Origin,
    Splice,
};
use crate::{BlockPlacement, BlockTransfer, Error, FileOffset, formats::FileRange};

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
        if !self.validate_transfer(start..end, compare.then_some(at))? {
            return Ok(None);
        }

        let snapshot = &self.layout;
        let source_patches = self.patches_in(start..end)?;
        let mut final_at = at;
        let (edit, patch_count) = if overwriting {
            let destination_end = at + source.len;
            let replaced = self.patches_in(at..destination_end)?;
            let placed = Arc::new(snapshot.splice_snapshot(
                at,
                source.len,
                snapshot,
                start..end,
                copying,
            )?);
            let placed_patches = source_patches.len();
            let mut retained = self.overlay.len() - replaced.len() + placed_patches;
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
                let cleared = self.removal(placed, vacated)?;
                retained -= cleared.removed_patches.len();
                (Edit::Move(Box::new([placement, cleared])), retained)
            }
        } else if copying {
            let after = snapshot.splice_snapshot(at, 0, snapshot, start..end, true)?;
            let patch_count = self.overlay.len() + source_patches.len();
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
            let removal = self.removal(Arc::clone(snapshot), start..end)?;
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
                self.overlay.len(),
            )
        };
        if patch_count > MAX_PENDING_BYTES {
            return Err(Error::LimitExceeded {
                resource: "pending edited bytes",
                limit: MAX_PENDING_BYTES,
            });
        }
        self.commit_edit(edit)?;
        Ok(Some(FileOffset::new(final_at)))
    }

    pub(super) fn patches_in(&self, range: Range<u64>) -> Result<Vec<(u64, u8)>, Error> {
        let mut patches = Vec::new();
        let maximum = MAX_HISTORY_BYTES / size_of::<(u64, u8)>();
        for (&offset, &byte) in self.overlay.range(range) {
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

    fn removal(&self, before: Arc<super::Layout>, range: Range<u64>) -> Result<Splice, Error> {
        let offset = range.start;
        let removed_len = range.end - offset;
        let after = Arc::new(before.splice(offset, removed_len, 0, Origin::Fill(0))?);
        Ok(Splice {
            offset,
            removed_len,
            inserted_len: 0,
            before,
            after,
            removed_patches: self.patches_in(range)?,
            inserted_patches: Vec::new(),
            literal_bytes: 0,
        })
    }

    // Validate readable input before mutating the layout. Comparing overwrites
    // also preserves redo for identical bytes, even at different coordinates.
    fn validate_transfer(
        &mut self,
        mut source: Range<u64>,
        mut compare_to: Option<u64>,
    ) -> Result<bool, Error> {
        let capacity = (source.end - source.start).min(MAX_READ_BYTES as u64) as usize;
        let mut input = vec![0; capacity];
        let mut output = compare_to.map(|_| vec![0; capacity]);
        let mut changed = compare_to.is_none();
        while source.start < source.end {
            let len = (source.end - source.start).min(capacity as u64) as usize;
            self.read_at(FileOffset::new(source.start), &mut input[..len])?;
            if let (Some(at), Some(output)) = (compare_to.as_mut(), output.as_mut()) {
                self.read_at(FileOffset::new(*at), &mut output[..len])?;
                changed |= input[..len] != output[..len];
                *at += len as u64;
            }
            source.start += len as u64;
        }
        Ok(changed)
    }
}

fn relocate_patches(mut patches: Vec<(u64, u8)>, start: u64, at: u64) -> Vec<(u64, u8)> {
    for (offset, _) in &mut patches {
        *offset = at + (*offset - start);
    }
    patches
}
