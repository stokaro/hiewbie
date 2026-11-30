use std::sync::Arc;

use crate::{
    BlockPlacement, BlockTransfer, ByteSource, Error, FileOffset, ViewMode,
    analysis::Interpretation, document::BlockTransferJob, formats::FileRange,
};

use super::Editor;

#[derive(Debug)]
pub(super) struct PendingTransfer {
    job: BlockTransferJob,
    transfer: BlockTransfer,
    mode: ViewMode,
    interpretation: Interpretation,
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
        let interpretation = self.analysis.interpretation;
        self.block_transfer = job.map(|job| PendingTransfer {
            job,
            transfer,
            mode: self.mode,
            interpretation,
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
    /// chunk. Report readiness without changing bytes, history, or cursor.
    pub fn check_block_transfer(&mut self) -> Result<bool, Error> {
        let mut pending = self.take_valid_transfer()?;
        let ready = pending.job.check_chunk(&mut self.document)?;
        self.block_transfer = Some(pending);
        Ok(ready)
    }

    /// Publish a fully checked copy or move as one transaction, without file reads.
    pub fn publish_block_transfer(&mut self) -> Result<bool, Error> {
        if self
            .block_transfer_position()
            .is_some_and(|(checked, total)| checked != total)
        {
            return Err(Error::Block("Block transfer validation is incomplete"));
        }
        let pending = self.take_valid_transfer()?;
        let placement = pending.job.placement;
        let result = pending.job.apply(&mut self.document)?;
        if let Some(destination) = result {
            self.accept_block_transfer(placement, destination);
        }
        self.record_completed(super::Command::TransferBlock {
            transfer: pending.transfer,
            placement,
        });
        Ok(result.is_some())
    }

    /// Check one chunk and apply when ready for synchronous frontends.
    pub fn advance_block_transfer(&mut self) -> Result<Option<bool>, Error> {
        if self.check_block_transfer()? {
            self.publish_block_transfer().map(Some)
        } else {
            Ok(None)
        }
    }

    fn take_valid_transfer(&mut self) -> Result<PendingTransfer, Error> {
        let pending = self
            .block_transfer
            .take()
            .ok_or(Error::Block("No pending block transfer"))?;
        if self.cursor != pending.job.destination
            || self.mode != pending.mode
            || self.analysis.interpretation != pending.interpretation
            || self.transfer_source().ok() != Some(pending.job.source)
        {
            return Err(Error::Block(
                "The selected block, interpretation, or transfer destination changed",
            ));
        }
        Ok(pending)
    }
}
