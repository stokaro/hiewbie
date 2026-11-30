use std::sync::Arc;

use crate::{BlockPlacement, ByteSource, EditSnapshot, Error, FileOffset, ViewMode};

use super::Editor;

/// Destination and document generation checked before the source is staged.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct BlockImportPlan {
    offset: FileOffset,
    len: u64,
    placement: BlockPlacement,
    generation: u64,
}

impl BlockImportPlan {
    #[must_use]
    pub const fn offset(self) -> FileOffset {
        self.offset
    }
}

impl<S: ByteSource> Editor<S> {
    pub(super) fn require_block_import(&self) -> Result<(), Error> {
        if self.read_only {
            return Err(Error::ReadOnly);
        }
        if self.is_editing() {
            return Err(Error::EditingInProgress);
        }
        if self.mode == ViewMode::Text {
            return Err(Error::Block("Import is available in Hex and Code view"));
        }
        Ok(())
    }

    pub fn prepare_block_import(
        &self,
        len: u64,
        placement: BlockPlacement,
    ) -> Result<BlockImportPlan, Error> {
        self.require_block_import()?;
        if len == 0 {
            return Err(Error::Block("The import range is empty"));
        }
        let generation = self.document.generation();
        if generation == u64::MAX {
            return Err(Error::GenerationExhausted);
        }
        let offset = self.cursor;
        let document_len = self.document.len();
        let fits = match placement {
            BlockPlacement::Overwrite => offset
                .get()
                .checked_add(len)
                .is_some_and(|end| end <= document_len),
            BlockPlacement::Insert => {
                offset.get() <= document_len && document_len.checked_add(len).is_some()
            }
        };
        if !fits {
            return Err(Error::OutOfBounds {
                offset: offset.get(),
                length: len,
                document_len,
            });
        }
        Ok(BlockImportPlan {
            offset,
            len,
            placement,
            generation,
        })
    }

    /// Publish an immutable snapshot as one edit. The adapter calls this on the
    /// same editor after reviewing and staging the complete source range.
    pub fn apply_block_import(
        &mut self,
        plan: BlockImportPlan,
        snapshot: Arc<dyn EditSnapshot>,
    ) -> Result<(), Error> {
        if self.prepare_block_import(snapshot.len(), plan.placement)? != plan {
            return Err(Error::Block("The document or import range changed"));
        }
        let insert = plan.placement == BlockPlacement::Insert;
        self.document
            .stage_snapshot(plan.offset, snapshot, insert)?;
        self.edit_session = Some(Arc::new(()));
        self.interrupt_recording("A file import has no portable command");
        self.insert_mode = insert && self.mode == ViewMode::Hex;
        if insert {
            self.structure_changed();
        } else {
            self.analysis.invalidate();
        }
        Ok(())
    }
}
