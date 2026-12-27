use std::sync::Arc;

use crate::{
    BlockFillProgress, BlockPattern, ByteSource, Error, FileOffset, MAX_READ_BYTES, ViewMode,
    analysis::Interpretation, document::DocumentRevision, formats::FileRange,
    instructions::DecodeMode,
};

use super::{AssemblyPurpose, Editor};

#[derive(Debug)]
pub(super) struct BlockFill {
    range: FileRange,
    revision: DocumentRevision,
    mode: ViewMode,
    interpretation: Interpretation,
    pattern: BlockPattern,
    checked: u64,
    changed: bool,
    buffer: Vec<u8>,
}

impl<S: ByteSource> Editor<S> {
    /// Raw Hex fills default to the original 16-bit assembler.
    /// Refresh format analysis before asking for the mode.
    #[must_use]
    pub fn block_assembly_mode(&self) -> Option<DecodeMode> {
        let context = self.decode_context();
        if context.raw && self.mode == crate::ViewMode::Hex && self.decode_mode_override().is_none()
        {
            Some(DecodeMode::X86_16)
        } else {
            self.assembly_mode_at(self.cursor)
        }
    }

    /// Assemble a contribution to the fill draft without staging document bytes.
    pub fn assemble_block_pattern(
        &mut self,
        source: &str,
        position: usize,
    ) -> Result<Vec<u8>, Error> {
        self.require_block_view()?;
        if position >= crate::MAX_BLOCK_PATTERN_BYTES {
            return Err(Error::Block("The fill pattern is full"));
        }
        let offset = self
            .block_selection()
            .filter(|block| !block.is_marking)
            .and_then(|block| block.range.offset.get().checked_add(position as u64))
            .ok_or(Error::Block("No valid block assembly position"))?;
        self.assemble_at_offset(
            source,
            FileOffset::new(offset),
            AssemblyPurpose::FillPattern,
        )?
        .into_iter()
        .next()
        .ok_or(Error::Block("The instruction has no encoding"))
    }

    /// The completed block, if a fill can start now.
    fn fillable_block(&self) -> Result<FileRange, Error> {
        if self.read_only {
            return Err(Error::ReadOnly);
        }
        self.require_block_view()?;
        let block = self
            .block_selection()
            .filter(|block| !block.is_marking)
            .ok_or(Error::Block("Finish marking a block before filling it"))?;
        if self.block_fill.is_some() {
            return Err(Error::Block("A fill is already in progress"));
        }
        Ok(block.range)
    }

    /// The document keeps the seed and not the bytes, so this is one step for a
    /// block of any size.
    pub(super) fn fill_block_random(&mut self, seed: u64) -> Result<(), Error> {
        let range = self.fillable_block()?;
        self.document.stage_random(range, seed)?;
        self.edit_session = Some(Arc::new(()));
        Ok(())
    }

    pub(super) fn start_block_fill(&mut self, pattern: BlockPattern) -> Result<(), Error> {
        let range = self.fillable_block()?;
        self.block_fill = Some(BlockFill {
            range,
            revision: self.document.revision()?,
            mode: self.mode,
            interpretation: self.analysis.interpretation,
            pattern,
            checked: 0,
            changed: false,
            buffer: vec![0; range.len.min(MAX_READ_BYTES as u64) as usize],
        });
        Ok(())
    }

    #[must_use]
    pub const fn block_fill_position(&self) -> Option<(u64, u64)> {
        match &self.block_fill {
            Some(fill) => Some((fill.checked, fill.range.len)),
            None => None,
        }
    }

    pub fn cancel_block_fill(&mut self) {
        self.block_fill = None;
    }

    /// Check one bounded chunk. Ready fills remain cancellable until publication.
    pub fn check_block_fill(&mut self) -> Result<bool, Error> {
        let mut fill = self.take_valid_fill()?;
        if fill.checked == fill.range.len {
            self.block_fill = Some(fill);
            return Ok(true);
        }
        let remaining = fill.range.len - fill.checked;
        let count = remaining.min(fill.buffer.len() as u64) as usize;
        let offset = FileOffset::new(fill.range.offset.get() + fill.checked);
        self.document.read_at(offset, &mut fill.buffer[..count])?;
        if !fill.changed {
            let pattern = fill.pattern.bytes();
            let phase = (fill.checked % pattern.len() as u64) as usize;
            fill.changed = fill.buffer[..count]
                .iter()
                .zip(pattern[phase..].iter().chain(pattern.iter().cycle()))
                .any(|(current, replacement)| current != replacement);
        }
        fill.checked += count as u64;

        let ready = fill.checked == fill.range.len;
        self.block_fill = Some(fill);
        Ok(ready)
    }

    /// Publish a fully checked fill without further reads.
    pub fn publish_block_fill(&mut self) -> Result<bool, Error> {
        if self
            .block_fill_position()
            .is_some_and(|(checked, total)| checked != total)
        {
            return Err(Error::Block("Block fill validation is incomplete"));
        }
        let fill = self.take_valid_fill()?;
        if fill.changed {
            self.document.stage_pattern(fill.range, fill.pattern)?;
            self.edit_session = Some(Arc::new(()));
        }
        self.record_completed(super::Command::FillBlock(fill.pattern));
        Ok(fill.changed)
    }

    /// Check one chunk and apply when ready for synchronous frontends.
    pub fn advance_block_fill(&mut self) -> Result<BlockFillProgress, Error> {
        if self.check_block_fill()? {
            return self
                .publish_block_fill()
                .map(|changed| BlockFillProgress::Complete { changed });
        }
        let (checked, total) = self
            .block_fill_position()
            .expect("an unfinished fill remains pending");
        Ok(BlockFillProgress::Checking { checked, total })
    }

    fn take_valid_fill(&mut self) -> Result<BlockFill, Error> {
        let fill = self
            .block_fill
            .take()
            .ok_or(Error::Block("No pending block fill"))?;
        if !fill.revision.matches(&self.document)
            || self.mode != fill.mode
            || self.analysis.interpretation != fill.interpretation
            || self.require_block_view().is_err()
            || !self
                .block_selection()
                .is_some_and(|block| !block.is_marking && block.range == fill.range)
        {
            return Err(Error::Block(
                "The document, interpretation, or selected block changed",
            ));
        }
        Ok(fill)
    }
}
