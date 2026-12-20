use std::sync::Arc;

use crate::{
    ByteSource, Error, FileOffset, ViewMode,
    document::DocumentRevision,
    formats::FileRange,
    transform::{
        MAX_TRANSFORM_BYTES, TransformDirection, TransformError, TransformExecution,
        TransformProgram, TransformWidth,
    },
};

use super::Editor;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum TransformAction {
    /// View-mode CryBlk, using a completed selection.
    Block,
    /// Edit-mode Crypt, using one unit at the cursor.
    Value,
    /// Edit-mode CrySet, retaining the current program and parameters.
    Settings,
}

#[derive(Debug)]
pub(super) struct TransformJob {
    revision: DocumentRevision,
    range: FileRange,
    action: TransformAction,
    direction: TransformDirection,
    state: TransformState,
}

#[derive(Debug)]
enum TransformState {
    Loading(TransformProgram, TransformWidth),
    Running(Box<TransformExecution>),
}

fn transform_error(reason: &'static str) -> Error {
    TransformError::new(reason).into()
}

impl<S: ByteSource> Editor<S> {
    /// Determine the default physical range using the same rules in every adapter.
    pub fn transform_range(
        &self,
        action: TransformAction,
        width: TransformWidth,
    ) -> Result<Option<FileRange>, Error> {
        if self.mode == ViewMode::Text {
            return Err(transform_error("Use Hex or Code mode for Crypt"));
        }
        match (action, self.is_editing()) {
            (TransformAction::Block, false) => self
                .block_selection()
                .filter(|block| !block.is_marking)
                .map(|block| Some(block.range))
                .ok_or_else(|| transform_error("Finish marking a block before opening CryBlk")),
            (TransformAction::Value, true) => Ok(Some(FileRange {
                offset: self.cursor,
                len: width.bytes() as u64,
            })),
            (TransformAction::Settings, true) => Ok(None),
            _ => Err(transform_error(
                "Crypt command is unavailable in this editor state",
            )),
        }
    }

    /// Validate and register a read-only preview. File I/O is deferred to advance.
    pub fn start_transform(
        &mut self,
        action: TransformAction,
        range: FileRange,
        program: TransformProgram,
        width: TransformWidth,
        direction: TransformDirection,
    ) -> Result<(), Error> {
        if self.transform_range(action, width)?.is_none() {
            return Err(transform_error("CrySet only configures the program"));
        }
        if self.transform.is_some() {
            return Err(transform_error("A Crypt preview is already open"));
        }
        if range.len == 0 || range.len > MAX_TRANSFORM_BYTES as u64 {
            return Err(transform_error(
                "Crypt requires an input range from 1 byte to 64 KiB",
            ));
        }
        if !range.len.is_multiple_of(width.bytes() as u64) {
            return Err(transform_error(
                "Input range ends with an incomplete value for the selected width",
            ));
        }
        if range
            .offset
            .get()
            .checked_add(range.len)
            .is_none_or(|end| end > self.document.len())
        {
            return Err(Error::OutOfBounds {
                offset: range.offset.get(),
                length: range.len,
                document_len: self.document.len(),
            });
        }
        self.transform = Some(TransformJob {
            revision: self.document.revision()?,
            range,
            action,
            direction,
            state: TransformState::Loading(program, width),
        });
        Ok(())
    }

    #[must_use]
    pub fn transform_progress(&self) -> Option<(usize, usize)> {
        self.transform.as_ref().map(|job| match &job.state {
            TransformState::Loading(..) => (0, job.range.len as usize),
            TransformState::Running(execution) => execution.progress(),
        })
    }

    #[must_use]
    pub fn transform_output(&self) -> Option<&[u8]> {
        let job = self.transform.as_ref()?;
        if !job.revision.matches(&self.document) {
            return None;
        }
        match &job.state {
            TransformState::Loading(..) => None,
            TransformState::Running(execution) => execution.output(),
        }
    }

    /// The registers that the last applied Crypt run left, in x86 encoding
    /// order: RAX, RCX, RDX, RBX, RSP, RBP, RSI, RDI, then R8 to R15.
    #[must_use]
    pub const fn transform_registers(&self) -> [u64; 16] {
        self.transform_registers
    }

    /// The zero-based instruction where the next run or Trace starts. As in
    /// HIEW 8.63 it is a position in the program: editing the program keeps
    /// it, and it can be past the last instruction after a deletion.
    #[must_use]
    pub const fn transform_start(&self) -> usize {
        self.transform_start
    }

    /// The zero-based line of `source` that shows the start arrow. Blank and
    /// comment lines hold no instruction, so the arrow skips them.
    #[must_use]
    pub fn transform_start_line(&self, source: &str) -> usize {
        crate::transform::start_line(source, self.transform_start)
    }

    /// Move the start to the next instruction of `source`, as Plus does in
    /// HIEW 8.63. It stays on the last instruction and past the end.
    pub fn next_transform_start(&mut self, source: &str) {
        if self.transform_start + 1 < crate::transform::instruction_count(source) {
            self.transform_start += 1;
            self.cancel_transform();
        }
    }

    /// Move the start to the previous instruction of `source`, as Minus does
    /// in HIEW 8.63. It stays on the first instruction.
    pub fn previous_transform_start(&mut self, source: &str) {
        let last = crate::transform::instruction_count(source).saturating_sub(1);
        let previous = self.transform_start.min(last + 1).saturating_sub(1);
        if previous != self.transform_start {
            self.transform_start = previous;
            self.cancel_transform();
        }
    }

    /// Run the instruction at the start on the retained registers, as F11
    /// Trace does in HIEW 8.63. No input unit is read and no byte is written,
    /// so the document and the cursor stay as they are. The start moves to
    /// the next instruction or the LOOP target; past the program nothing
    /// runs. A failing instruction leaves the registers and the start.
    pub fn trace_transform(&mut self, program: &TransformProgram) -> Result<(), Error> {
        let mut registers = self.transform_registers;
        if let Some(next) = program.trace(self.transform_start, &mut registers)? {
            self.cancel_transform();
            self.transform_registers = registers;
            self.transform_start = next;
        }
        Ok(())
    }

    /// Clear the registers and return the start to the first instruction.
    pub fn reset_transform(&mut self) {
        self.clear_transform_registers();
        self.transform_start = 0;
    }

    pub fn clear_transform_registers(&mut self) {
        self.transform_registers = [0; 16];
        self.cancel_transform();
    }

    pub fn cancel_transform(&mut self) {
        self.transform = None;
    }

    pub fn advance_transform(&mut self) -> Result<bool, Error> {
        let mut job = self.take_transform()?;
        if let TransformState::Loading(program, width) = job.state {
            let mut input = vec![0; job.range.len as usize];
            let mut offset = job.range.offset.get();
            for chunk in input.chunks_mut(crate::MAX_READ_BYTES) {
                if self.document.read_at(FileOffset::new(offset), chunk)? != chunk.len() {
                    return Err(transform_error("The Crypt input range could not be read"));
                }
                offset += chunk.len() as u64;
            }
            let mut execution = TransformExecution::new(program, width, job.direction, input)?;
            execution.resume(self.transform_registers, self.transform_start);
            job.state = TransformState::Running(Box::new(execution));
        }
        let TransformState::Running(execution) = &mut job.state else {
            unreachable!("the input was captured before execution")
        };
        let ready = execution.advance()?;
        self.transform = Some(job);
        Ok(ready)
    }

    /// Stage the entire completed preview as one undoable overwrite.
    pub fn apply_transform(&mut self) -> Result<(), Error> {
        if self.read_only {
            return Err(Error::ReadOnly);
        }
        if self.is_recording() {
            return Err(transform_error(
                "Stop recording before applying this Crypt preview",
            ));
        }
        {
            let job = self
                .transform
                .as_ref()
                .ok_or_else(|| transform_error("No Crypt preview is open"))?;
            if !job.revision.matches(&self.document) {
                return Err(transform_error("The document changed while Crypt was open"));
            }
            let output = self
                .transform_output()
                .ok_or_else(|| transform_error("Complete the Crypt preview before applying"))?;
            let range = job.range;
            let action = job.action;
            let direction = job.direction;
            let TransformState::Running(execution) = &job.state else {
                return Err(transform_error(
                    "Complete the Crypt preview before applying",
                ));
            };
            let (registers, start) = execution.completed_state();
            let output = output.to_vec();
            let revision = self.document.generation();
            self.document.overwrite(range.offset, &output)?;
            self.transform_registers = registers;
            self.transform_start = start;
            if action == TransformAction::Value {
                let next = match direction {
                    TransformDirection::Forward => range.offset.get() + range.len,
                    TransformDirection::Backward => range.offset.get().saturating_sub(range.len),
                };
                self.cursor = FileOffset::new(next.min(self.document.len().saturating_sub(1)));
            }
            if self.document.generation() != revision && self.edit_session.is_none() {
                self.edit_session = Some(Arc::new(()));
            }
        }
        self.cancel_transform();
        Ok(())
    }

    fn take_transform(&mut self) -> Result<TransformJob, Error> {
        let job = self
            .transform
            .take()
            .ok_or_else(|| transform_error("No Crypt preview is open"))?;
        if !job.revision.matches(&self.document) {
            return Err(transform_error("The document changed while Crypt was open"));
        }
        Ok(job)
    }
}
