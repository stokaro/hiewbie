use std::sync::Arc;

use hiewbie_core::formats::FileRange;
use hiewbie_core::{
    BlockFillProgress, BlockImportPlan, BlockPlacement, ByteSource, Command, EditSnapshot, Effect,
    Error, FileOffset,
};
use serde::Serialize;

use super::Session;

pub(crate) const MAX_BROWSER_FILE_BYTES: u64 = (1 << 53) - 1;
const MAX_IMPORT_BYTES: u64 = 256 * 1024 * 1024;

#[derive(Clone, Copy, Debug, Serialize)]
pub(super) struct FillProgress {
    checked: u64,
    total: u64,
}

pub(super) struct BlockImportReview {
    ticket: u32,
    plan: BlockImportPlan,
    source_offset: u64,
    length: u64,
}

#[derive(Clone, Copy, Debug, Serialize)]
pub(super) struct BlockImportFrame {
    ticket: u32,
    source_offset: u64,
    length: u64,
    destination_offset: u64,
}

impl<S: ByteSource> Session<S> {
    pub(super) fn block_fill_step(&mut self) -> Result<(), Error> {
        if self.editor.block_fill_position().is_none() {
            return Ok(());
        }
        if let BlockFillProgress::Complete { changed } = self.editor.advance_block_fill()? {
            self.low_nibble = false;
            self.status = if changed {
                "Block fill staged"
            } else {
                "The block already matches the fill pattern"
            }
            .into();
        }
        Ok(())
    }

    pub(super) fn block_fill_frame(&self) -> Option<FillProgress> {
        self.editor
            .block_fill_position()
            .map(|(checked, total)| FillProgress { checked, total })
    }

    pub(super) fn block_import_review(
        &mut self,
        ticket: u32,
        size: u64,
        offset: &str,
        length: &str,
        insertion: bool,
    ) -> Result<(), Error> {
        self.block_import = None;
        if size > MAX_BROWSER_FILE_BYTES {
            return Err(Error::Unavailable(
                "The import file exceeds the browser offset limit",
            ));
        }
        let source_offset = hiewbie_core::parse_goto(offset, FileOffset::new(0), size)
            .map_err(|error| Error::Analysis(error.to_string()))?
            .get();
        let remaining = size.checked_sub(source_offset).ok_or(Error::Unavailable(
            "The import offset extends beyond the selected file",
        ))?;
        let length = if length.trim().is_empty() {
            remaining
        } else {
            hiewbie_core::parse_virtual_address(length)
                .map_err(|error| Error::Analysis(error.to_string()))?
                .get()
        };
        if length > MAX_IMPORT_BYTES {
            return Err(Error::Unavailable(
                "A browser import can stage at most 256 MiB",
            ));
        }
        if length > remaining {
            return Err(Error::Unavailable(
                "The import range extends beyond the selected file",
            ));
        }
        let placement = if insertion {
            if self.editor.document().len().saturating_add(length) > MAX_BROWSER_FILE_BYTES {
                return Err(Error::Unavailable(
                    "The result would exceed the browser offset limit",
                ));
            }
            BlockPlacement::Insert
        } else {
            BlockPlacement::Overwrite
        };
        let plan = self.editor.prepare_block_import(length, placement)?;
        self.block_import = Some(BlockImportReview {
            ticket,
            plan,
            source_offset,
            length,
        });
        Ok(())
    }

    pub(super) fn block_import_frame(&self) -> Option<BlockImportFrame> {
        self.block_import.as_ref().map(|review| BlockImportFrame {
            ticket: review.ticket,
            source_offset: review.source_offset,
            length: review.length,
            destination_offset: review.plan.offset().get(),
        })
    }

    pub(crate) fn apply_browser_block_import(
        &mut self,
        ticket: u32,
        snapshot: Arc<dyn EditSnapshot>,
    ) -> Result<(), Error> {
        let review = self.block_import.take().ok_or(Error::Unavailable(
            "Review the block import before applying it",
        ))?;
        if ticket != review.ticket || snapshot.len() != review.length {
            return Err(Error::Unavailable("The block import review changed"));
        }
        self.editor.apply_block_import(review.plan, snapshot)?;
        self.low_nibble = false;
        self.status = "Block import staged".into();
        self.request_failed = false;
        Ok(())
    }

    pub(crate) fn browser_raw_block_range(&mut self) -> Result<FileRange, Error> {
        if self.replay.is_some()
            || self.editor.is_searching()
            || self.editor.block_fill_position().is_some()
        {
            return Err(Error::Unavailable(
                "Finish or cancel the current operation first",
            ));
        }
        let Effect::ExportBlock(range) = self.editor.dispatch(Command::ExportBlock)? else {
            return Err(Error::Unavailable("No fixed block is available for export"));
        };
        Ok(range)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use hiewbie_core::{BlockPattern, MemorySource, ViewMode};

    #[derive(Debug)]
    struct Snapshot(Vec<u8>);

    impl EditSnapshot for Snapshot {
        fn len(&self) -> u64 {
            self.0.len() as u64
        }

        fn read_exact_at(&self, offset: FileOffset, output: &mut [u8]) -> std::io::Result<()> {
            let at = offset.get() as usize;
            output.copy_from_slice(&self.0[at..at + output.len()]);
            Ok(())
        }
    }

    fn logical_bytes(session: &mut Session<MemorySource>) -> Vec<u8> {
        let mut bytes = vec![0; session.editor.document().len() as usize];
        session
            .editor
            .document_mut()
            .read_at(FileOffset::new(0), &mut bytes)
            .unwrap();
        bytes
    }

    #[test]
    fn block_import_checks_size_and_scope_before_staging_a_single_edit() {
        let mut session = Session::new(MemorySource::new(b"AB".to_vec()));
        session
            .editor
            .dispatch(Command::SetMode(ViewMode::Hex))
            .unwrap();
        session
            .editor
            .dispatch(Command::Goto(FileOffset::new(1)))
            .unwrap();
        assert!(
            session
                .block_import_review(1, MAX_BROWSER_FILE_BYTES + 1, "0", "1", false)
                .is_err()
        );
        assert!(
            session
                .block_import_review(1, MAX_IMPORT_BYTES + 1, "0", "", true)
                .is_err()
        );
        assert!(session.block_import_review(1, 4, "0", "5", true).is_err());
        assert!(session.block_import_review(1, 4, "0", "4", false).is_err());
        session.block_import_review(1, 4, "1", "2", true).unwrap();
        let review = session.block_import_frame().unwrap();
        assert_eq!(
            (
                review.source_offset,
                review.length,
                review.destination_offset
            ),
            (1, 2, 1)
        );
        assert_eq!(logical_bytes(&mut session), b"AB");
        let snapshot = Arc::new(Snapshot(b"xy".to_vec()));
        session.apply_browser_block_import(1, snapshot).unwrap();
        assert_eq!(logical_bytes(&mut session), b"AxyB");
        session.editor.dispatch(Command::Undo).unwrap();
        assert_eq!(logical_bytes(&mut session), b"AB");
        session.editor.dispatch(Command::Redo).unwrap();
        assert_eq!(logical_bytes(&mut session), b"AxyB");
    }

    #[test]
    fn fill_and_raw_export_keep_selection_and_logical_bytes_checked() {
        let mut session = Session::new(MemorySource::new(b"ABCDEFG".to_vec()));
        session
            .editor
            .dispatch(Command::SetMode(ViewMode::Hex))
            .unwrap();
        let range = FileRange {
            offset: FileOffset::new(1),
            len: 5,
        };
        session
            .editor
            .dispatch(Command::SelectFileBlock(range))
            .unwrap();
        assert_eq!(session.browser_raw_block_range().unwrap(), range);
        let pattern = BlockPattern::new(b"xy").unwrap();
        session
            .editor
            .dispatch(Command::FillBlock(pattern))
            .unwrap();
        assert_eq!(session.block_fill_frame().unwrap().total, 5);
        session.editor.cancel_block_fill();
        assert_eq!(logical_bytes(&mut session), b"ABCDEFG");
        session
            .editor
            .dispatch(Command::FillBlock(pattern))
            .unwrap();
        session.block_fill_step().unwrap();
        assert!(session.block_fill_frame().is_none());
        assert_eq!(logical_bytes(&mut session), b"AxyxyxG");
        assert!(session.browser_raw_block_range().is_err());
        session.editor.dispatch(Command::Undo).unwrap();
        assert_eq!(logical_bytes(&mut session), b"ABCDEFG");
    }
}
