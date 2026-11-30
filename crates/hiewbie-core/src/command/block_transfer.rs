use std::sync::Arc;

use crate::{
    BlockPlacement, BlockTransfer, ByteSource, Error, FileOffset, ViewMode,
    document::{BlockTransferJob, TransferAdvance},
    formats::FileRange,
    instructions::DecodeMode,
};

use super::Editor;

#[derive(Debug)]
pub(super) struct PendingTransfer {
    job: BlockTransferJob,
    transfer: BlockTransfer,
    mode: ViewMode,
    decode_profile: Option<DecodeMode>,
}

impl<S: ByteSource> Editor<S> {
    pub(super) fn transfer_source(&self) -> Result<FileRange, Error> {
        self.require_resize()?;
        self.require_block_view()?;
        self.block_selection()
            .filter(|block| !block.is_marking)
            .map(|block| block.range)
            .ok_or(Error::Block(
                "Finish marking a block before transferring it",
            ))
    }

    pub(super) fn accept_block_transfer(
        &mut self,
        placement: BlockPlacement,
        destination: FileOffset,
    ) {
        self.edit_session = Some(Arc::new(()));
        self.insert_mode = self.mode == ViewMode::Hex && placement == BlockPlacement::Insert;
        // An overwrite move can delete bytes preceding its destination.
        // Insert mode keeps the original destination chosen by the user.
        if placement == BlockPlacement::Overwrite {
            self.cursor = destination;
        }
        self.structure_changed();
    }

    /// Start validating a copy or move without publishing an edit.
    pub fn start_block_transfer(
        &mut self,
        transfer: BlockTransfer,
        placement: BlockPlacement,
    ) -> Result<(), Error> {
        if self.block_transfer.is_some() {
            return Err(Error::Block("A block transfer is already in progress"));
        }
        let source = self.transfer_source()?;
        let job = self
            .document
            .prepare_transfer(source, self.cursor, transfer, placement)?;
        let decode_profile = self.decode_mode_override();
        self.block_transfer = job.map(|job| PendingTransfer {
            job,
            transfer,
            mode: self.mode,
            decode_profile,
        });
        Ok(())
    }

    #[must_use]
    pub fn block_transfer_position(&self) -> Option<(u64, u64)> {
        self.block_transfer
            .as_ref()
            .map(|pending| pending.job.progress())
    }

    pub fn cancel_block_transfer(&mut self) {
        self.block_transfer = None;
    }

    /// Read at most one source chunk and, for overwrite copy, one comparison
    /// chunk. Return `None` while reading and `Some(changed)` at completion.
    pub fn advance_block_transfer(&mut self) -> Result<Option<bool>, Error> {
        let mut pending = self
            .block_transfer
            .take()
            .ok_or(Error::Block("No pending block transfer"))?;
        if self.cursor != pending.job.destination
            || self.mode != pending.mode
            || self.decode_mode_override() != pending.decode_profile
            || self.transfer_source().ok() != Some(pending.job.source)
        {
            return Err(Error::Block(
                "The selected block or transfer destination changed",
            ));
        }
        match pending.job.step(&mut self.document)? {
            TransferAdvance::Checking => {
                self.block_transfer = Some(pending);
                Ok(None)
            }
            TransferAdvance::Complete(result) => {
                if let Some(destination) = result {
                    self.accept_block_transfer(pending.job.placement, destination);
                }
                self.record_completed(super::Command::TransferBlock {
                    transfer: pending.transfer,
                    placement: pending.job.placement,
                });
                Ok(Some(result.is_some()))
            }
        }
    }
}
