//! A macro that plays again and again over a block or to the end of the file, as
//! one step of Undo.

use super::{ByteSource, Command, Editor};
use crate::{Error, FileOffset};

/// All passes together. The history of the edit stays bounded.
const MAX_CHANGES: usize = 65_536;
/// Bytes behind a block that no pass may change.
const GUARD_BYTES: u64 = 4096;

/// Why no other pass follows.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum LastPass {
    /// The next pass would start behind the range.
    End,
    /// The pass ended where it started, or before.
    Stays,
    /// The pass wrote behind the range or made the file longer, and it is taken
    /// back.
    TooLong,
    /// The history holds no more changes.
    Full,
}

/// The passes of one macro.
#[derive(Debug)]
pub struct MacroPasses {
    /// The number of bytes behind the range. Passes that insert or delete before
    /// them do not change it.
    behind: u64,
    /// The first of these bytes.
    guard: Vec<u8>,
    /// Where the edits of all passes and of this one start in the history.
    first_edit: usize,
    pass_edit: usize,
    start: FileOffset,
    length: u64,
    /// How the first pass changed the length of the file.
    growth: Option<i128>,
    passes: usize,
    changes: usize,
}

impl MacroPasses {
    /// Complete passes.
    #[must_use]
    pub const fn passes(&self) -> usize {
        self.passes
    }

    /// The edits of the complete passes.
    #[must_use]
    pub const fn changes(&self) -> usize {
        self.changes
    }
}

impl<S: ByteSource> Editor<S> {
    /// Prepare the passes over the marked block, or from the cursor to the end of
    /// the file.
    pub fn begin_macro_passes(&mut self) -> Result<MacroPasses, Error> {
        let length = self.document.len();
        let block = self.block_selection().filter(|block| !block.is_marking);
        let end = match block {
            Some(block) => {
                self.dispatch(Command::Goto(block.range.offset))?;
                block.range.end().map_err(super::analysis_error)?.get()
            }
            None => length,
        };
        let behind = length.saturating_sub(end);
        let edits = self.document.edit_count();
        let guard = self.bytes_behind(behind)?;
        Ok(MacroPasses {
            behind,
            guard,
            first_edit: edits,
            pass_edit: edits,
            start: self.cursor,
            length,
            growth: None,
            passes: 0,
            changes: 0,
        })
    }

    fn bytes_behind(&mut self, behind: u64) -> Result<Vec<u8>, Error> {
        let mut bytes = vec![0; behind.min(GUARD_BYTES) as usize];
        let start = self.document.len().saturating_sub(behind);
        let read = self.document.read_at(FileOffset::new(start), &mut bytes)?;
        bytes.truncate(read);
        Ok(bytes)
    }

    /// Finish one pass. `None` means that the next one can start.
    pub fn end_macro_pass(&mut self, run: &mut MacroPasses) -> Result<Option<LastPass>, Error> {
        let length = self.document.len();
        let growth = i128::from(length) - i128::from(run.length);
        let first = *run.growth.get_or_insert(growth);
        // Only at the end of the file does an overwrite add bytes.
        if run.behind == 0 && growth > first || self.bytes_behind(run.behind)? != run.guard {
            self.take_back_macro_pass(run)?;
            return Ok(Some(LastPass::TooLong));
        }
        // A macro with Undo or with the end of the edit has fewer edits now.
        let edits = self.document.edit_count();
        run.first_edit = run.first_edit.min(edits);
        run.changes += edits.saturating_sub(run.pass_edit);
        run.passes += 1;
        self.document.join_edits(run.first_edit);
        run.pass_edit = self.document.edit_count();
        let start = std::mem::replace(&mut run.start, self.cursor);
        run.length = length;
        Ok(if run.changes >= MAX_CHANGES {
            Some(LastPass::Full)
        } else if self.cursor <= start {
            Some(LastPass::Stays)
        } else if self.cursor.get() >= length.saturating_sub(run.behind) {
            Some(LastPass::End)
        } else {
            None
        })
    }

    /// Whether one Undo takes back all passes. An edit that moved pending bytes to
    /// the disk is a step of its own.
    #[must_use]
    pub fn macro_is_one_undo_step(&self, run: &MacroPasses) -> bool {
        self.document.edit_count() == run.first_edit + 1
    }

    /// Take back what an incomplete pass changed.
    pub fn take_back_macro_pass(&mut self, run: &MacroPasses) -> Result<(), Error> {
        let mut taken = false;
        while self.document.edit_count() > run.pass_edit {
            self.dispatch(Command::Undo)?;
            taken = true;
        }
        if taken {
            self.document.forget_undone();
        }
        self.cursor = self.clamp(run.start.get());
        Ok(())
    }
}

#[cfg(test)]
#[path = "passes_tests.rs"]
mod tests;
