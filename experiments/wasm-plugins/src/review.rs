//! Exercise the editor's real revision-bound transaction with detached bytes.

use std::{io, sync::Arc};

use hiewbie_core::{
    BlockImportPlan, BlockPlacement, ByteSource, Command, Editor, Effect, Error, FileOffset,
};

use crate::MAX_BLOCK_BYTES;

#[derive(Clone)]
pub struct ReviewId(Arc<()>);

pub struct ReviewSession<S: ByteSource> {
    editor: Editor<S>,
    pending: Option<(ReviewId, BlockImportPlan, Vec<u8>)>,
}

impl<S: ByteSource> ReviewSession<S> {
    pub fn new(editor: Editor<S>) -> Self {
        Self {
            editor,
            pending: None,
        }
    }

    pub fn editor(&self) -> &Editor<S> {
        &self.editor
    }

    pub fn dispatch(&mut self, command: Command) -> Result<Effect, Error> {
        self.editor.dispatch(command)
    }

    pub fn read_at(&mut self, offset: FileOffset, output: &mut [u8]) -> Result<usize, Error> {
        self.editor.document_mut().read_at(offset, output)
    }

    pub fn capture(&mut self, count: usize) -> Result<(ReviewId, &[u8]), Error> {
        self.cancel();
        if self.editor.is_searching() {
            return Err(Error::Block(
                "finish the active search before running a plugin",
            ));
        }
        if count > MAX_BLOCK_BYTES {
            return Err(Error::LimitExceeded {
                resource: "plugin selection",
                limit: MAX_BLOCK_BYTES,
            });
        }
        let plan = self
            .editor
            .prepare_block_import(count as u64, BlockPlacement::Overwrite)?;
        let mut before = vec![0; count];
        if self.read_at(plan.offset(), &mut before)? != count {
            return Err(Error::Io(io::ErrorKind::UnexpectedEof.into()));
        }
        let id = ReviewId(Arc::new(()));
        Ok((id.clone(), &self.pending.insert((id, plan, before)).2))
    }

    pub fn cancel(&mut self) {
        self.pending = None;
    }

    /// The UI consumes the single outstanding review on explicit confirmation.
    pub fn confirm(&mut self, id: &ReviewId, proposed: Vec<u8>) -> Result<(), Error> {
        self.pending
            .take_if(|(pending, _, _)| Arc::ptr_eq(&pending.0, &id.0))
            .ok_or(Error::Block(
                "plugin response does not match the live review",
            ))
            .and_then(|(_, plan, before)| self.apply(plan, before, proposed))
    }

    fn apply(
        &mut self,
        plan: BlockImportPlan,
        before: Vec<u8>,
        proposed: Vec<u8>,
    ) -> Result<(), Error> {
        if proposed.len() != before.len() {
            return Err(Error::Block(
                "plugin output length differs from the reviewed range",
            ));
        }
        if self
            .editor
            .prepare_block_import(proposed.len() as u64, BlockPlacement::Overwrite)?
            != plan
        {
            return Err(Error::Block("document generation or plugin range changed"));
        }
        if proposed == before {
            return Ok(());
        }
        self.editor
            .apply_block_import(plan, Arc::new(Snapshot(proposed)))
    }
}

#[derive(Debug)]
struct Snapshot(Vec<u8>);

impl hiewbie_core::EditSnapshot for Snapshot {
    fn len(&self) -> u64 {
        self.0.len() as u64
    }

    fn read_exact_at(&self, offset: FileOffset, out: &mut [u8]) -> io::Result<()> {
        let start = usize::try_from(offset.get()).map_err(|_| io::ErrorKind::UnexpectedEof)?;
        let bytes = self
            .0
            .get(start..)
            .and_then(|bytes| bytes.get(..out.len()))
            .ok_or(io::ErrorKind::UnexpectedEof)?;
        out.copy_from_slice(bytes);
        Ok(())
    }
}
