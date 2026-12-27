use std::sync::{
    Arc, Mutex,
    atomic::{AtomicUsize, Ordering},
};

use hiewbie_core::{
    BlockImportPlan, BlockPlacement, DocumentRevision, EditSnapshot, Editor, formats::FileRange,
};

use super::*;

const MAX_IMPORT_BYTES: usize = 256 * 1024 * 1024;

/// What an import does with the bytes of the document.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ImportMode {
    Overwrite,
    Insert,
    /// Each byte of the document becomes its value XOR the byte of the source.
    Xor,
}

impl From<BlockPlacement> for ImportMode {
    fn from(placement: BlockPlacement) -> Self {
        match placement {
            BlockPlacement::Overwrite => Self::Overwrite,
            BlockPlacement::Insert => Self::Insert,
        }
    }
}

/// The exact marked range and checked file identity retained on a file switch.
#[derive(Debug)]
pub struct PreviousBlockSource {
    source: FileSource,
    range: FileRange,
}

impl PreviousBlockSource {
    pub fn capture(source: &FileSource, range: FileRange) -> Result<Self, SaveError> {
        if range.len == 0 || range.end().map_or(true, |end| end.get() > source.len()) {
            return Err(SaveError::Unsupported(
                "The previous block is outside its source file",
            ));
        }
        Ok(Self {
            source: save_io("capturing the previous block source", Self::reopen(source))?,
            range,
        })
    }

    #[must_use]
    pub fn path(&self) -> &Path {
        self.source.path()
    }

    fn reopen(source: &FileSource) -> io::Result<FileSource> {
        source.check_unchanged()?;
        let copy = source.reread()?;
        source.check_unchanged()?;
        Ok(copy)
    }
}

/// Bounds the temporary disk space retained by live imports and their history.
#[derive(Debug, Default)]
pub struct ImportBudget(Arc<AtomicUsize>);

impl ImportBudget {
    fn reserve(&self, len: u64) -> Result<Reservation, SaveError> {
        let limit_error = || hiewbie_core::Error::LimitExceeded {
            resource: "retained block import bytes",
            limit: MAX_IMPORT_BYTES,
        };
        let bytes = usize::try_from(len).map_err(|_| limit_error())?;
        let mut used = self.0.load(Ordering::Relaxed);
        loop {
            let next = used
                .checked_add(bytes)
                .filter(|&next| next <= MAX_IMPORT_BYTES)
                .ok_or_else(limit_error)?;
            match self
                .0
                .compare_exchange_weak(used, next, Ordering::Relaxed, Ordering::Relaxed)
            {
                Ok(_) => break,
                Err(current) => used = current,
            }
        }
        Ok(Reservation {
            used: Arc::clone(&self.0),
            bytes,
        })
    }
}

#[derive(Debug)]
struct Reservation {
    used: Arc<AtomicUsize>,
    bytes: usize,
}

impl Drop for Reservation {
    fn drop(&mut self) {
        self.used.fetch_sub(self.bytes, Ordering::Relaxed);
    }
}

#[derive(Debug)]
struct Snapshot {
    file: Mutex<File>,
    len: u64,
    _reservation: Reservation,
}

impl EditSnapshot for Snapshot {
    fn len(&self) -> u64 {
        self.len
    }

    fn read_exact_at(&self, offset: FileOffset, out: &mut [u8]) -> io::Result<()> {
        let mut file = self
            .file
            .lock()
            .map_err(|_| io::Error::other("import snapshot lock failed"))?;
        file.seek(SeekFrom::Start(offset.get()))?;
        file.read_exact(out)
    }
}

#[derive(Debug)]
struct Staging {
    file: File,
    reservation: Reservation,
    buffer: Vec<u8>,
    /// The bytes of the document, for XOR.
    current: Vec<u8>,
}

/// A reviewed source range and the temporary file used while copying it.
#[derive(Debug)]
pub struct BlockImport {
    source: FileSource,
    /// The file that the import was reviewed for. The bytes of an archive
    /// member cannot change.
    destination: Option<(Handle, Fingerprint)>,
    range: FileRange,
    plan: BlockImportPlan,
    xor: bool,
    copied: u64,
    started: bool,
    staging: Option<Staging>,
}

impl BlockImport {
    pub fn prepare(
        editor: &Editor<FileSource>,
        path: &Path,
        start: FileOffset,
        len: Option<u64>,
        mode: impl Into<ImportMode>,
    ) -> Result<Self, SaveError> {
        if editor.is_read_only() {
            return Err(hiewbie_core::Error::ReadOnly.into());
        }
        let source = save_io("opening the import source", FileSource::open(path))?;
        Self::prepare_source(editor, source, start, len, mode.into())
    }

    pub fn prepare_previous(
        editor: &Editor<FileSource>,
        previous: &PreviousBlockSource,
        mode: impl Into<ImportMode>,
    ) -> Result<Self, SaveError> {
        if editor.is_read_only() {
            return Err(hiewbie_core::Error::ReadOnly.into());
        }
        let source = save_io(
            "checking the captured previous block source",
            PreviousBlockSource::reopen(&previous.source),
        )?;
        Self::prepare_source(
            editor,
            source,
            previous.range.offset,
            Some(previous.range.len),
            mode.into(),
        )
    }

    fn prepare_source(
        editor: &Editor<FileSource>,
        source: FileSource,
        start: FileOffset,
        len: Option<u64>,
        mode: ImportMode,
    ) -> Result<Self, SaveError> {
        let placement = match mode {
            ImportMode::Overwrite | ImportMode::Xor => BlockPlacement::Overwrite,
            ImportMode::Insert => BlockPlacement::Insert,
        };
        let destination = editor.document().source();
        save_io(
            "checking the destination before reviewing the import",
            destination.check_unchanged(),
        )?;
        if source.is_same_file(destination)? {
            return Err(SaveError::Unsupported(
                "Choose an import file distinct from the open document",
            ));
        }
        let remaining = source
            .len()
            .checked_sub(start.get())
            .ok_or(SaveError::Unsupported(
                "The import offset is past the end of the source file",
            ))?;
        let len = len.unwrap_or(remaining);
        if len > remaining {
            return Err(SaveError::Unsupported(
                "The import range extends past the end of the source file",
            ));
        }
        let plan = editor.prepare_block_import(len, placement)?;
        let destination = if destination.is_member() {
            None
        } else {
            let regular = destination.regular()?;
            let handle = save_io(
                "retaining the reviewed destination identity",
                regular
                    .handle
                    .as_file()
                    .try_clone()
                    .and_then(Handle::from_file),
            )?;
            Some((handle, regular.fingerprint.clone()))
        };
        Ok(Self {
            source,
            destination,
            range: FileRange { offset: start, len },
            plan,
            xor: mode == ImportMode::Xor,
            copied: 0,
            started: false,
            staging: None,
        })
    }

    #[must_use]
    pub fn source_len(&self) -> u64 {
        self.source.len()
    }

    #[must_use]
    pub const fn source_range(&self) -> FileRange {
        self.range
    }

    #[must_use]
    pub const fn destination(&self) -> FileOffset {
        self.plan.offset()
    }

    #[must_use]
    pub const fn copied(&self) -> u64 {
        self.copied
    }

    pub fn start(&mut self, budget: &ImportBudget) -> Result<(), SaveError> {
        if self.started {
            return Err(SaveError::Unsupported("The import has already started"));
        }
        save_io(
            "rechecking the reviewed import source",
            self.source.check_unchanged(),
        )?;
        let reservation = budget.reserve(self.range.len)?;
        let file = save_io("creating a temporary import snapshot", tempfile::tempfile())?;
        let buffer = vec![0; self.range.len.min(MAX_READ_BYTES as u64) as usize];
        self.staging = Some(Staging {
            file,
            reservation,
            current: if self.xor { buffer.clone() } else { Vec::new() },
            buffer,
        });
        self.started = true;
        Ok(())
    }

    /// Stage one chunk. The following tick after the last chunk is the only
    /// point at which the editor can be changed.
    pub fn step(&mut self, editor: &mut Editor<FileSource>) -> Result<bool, SaveError> {
        if self.is_staged() {
            self.apply(editor)?;
            return Ok(true);
        }
        self.stage_step(editor)?;
        Ok(false)
    }

    /// The private snapshot is complete and can be reviewed before applying it.
    pub const fn is_staged(&self) -> bool {
        self.staging.is_some() && self.copied == self.range.len
    }

    pub fn stage_step(&mut self, editor: &mut Editor<FileSource>) -> Result<(), SaveError> {
        let result = self
            .check_destination(editor)
            .and_then(|()| self.copy_chunk(editor));
        if result.is_err() {
            self.staging = None;
        }
        result
    }

    fn check_destination(&self, editor: &Editor<FileSource>) -> Result<(), SaveError> {
        let source = editor.document().source();
        let same = match &self.destination {
            None => source.is_member(),
            Some((handle, fingerprint)) => {
                let regular = source.regular()?;
                regular.handle == *handle && regular.fingerprint == *fingerprint
            }
        };
        if !same {
            return Err(SaveError::Unsupported("The import destination changed"));
        }
        Ok(())
    }

    fn copy_chunk(&mut self, editor: &mut Editor<FileSource>) -> Result<(), SaveError> {
        let staging = self
            .staging
            .as_mut()
            .ok_or(SaveError::Unsupported("No active block import"))?;
        let count = (self.range.len - self.copied).min(staging.buffer.len() as u64) as usize;
        let mut read = 0;
        while read < count {
            let offset = FileOffset::new(self.range.offset.get() + self.copied + read as u64);
            let size = save_io(
                "reading the import range",
                self.source
                    .read_at(offset, &mut staging.buffer[read..count]),
            )?;
            if size == 0 {
                return Err(io::Error::new(
                    io::ErrorKind::UnexpectedEof,
                    "the import source was truncated",
                )
                .into());
            }
            read += size;
        }
        if self.xor {
            // The plan refuses a document that changes before the edit is staged.
            let current = &mut staging.current[..count];
            let offset = FileOffset::new(self.plan.offset().get() + self.copied);
            if editor.document_mut().read_at(offset, current)? != count {
                return Err(SaveError::Unsupported("The import destination changed"));
            }
            for (byte, current) in staging.buffer.iter_mut().zip(current) {
                *byte ^= *current;
            }
        }
        save_io(
            "writing the temporary import snapshot",
            staging.file.write_all(&staging.buffer[..count]),
        )?;
        self.copied += count as u64;
        Ok(())
    }

    /// Apply a complete snapshot on the same editor that reviewed it.
    pub fn apply(&mut self, editor: &mut Editor<FileSource>) -> Result<(), SaveError> {
        let prepared = self.prepare_apply(editor)?;
        prepared.apply(editor)
    }

    /// Verify the completed snapshot before handing it back to the editor.
    /// Dropping the result releases its disk reservation without editing.
    pub fn prepare_apply(
        &mut self,
        editor: &Editor<FileSource>,
    ) -> Result<PreparedBlockImport, SaveError> {
        if !self.is_staged() {
            return Err(SaveError::Unsupported("The import snapshot is incomplete"));
        }
        let result = self.prepare_staged(editor);
        if result.is_err() {
            self.staging = None;
        }
        result
    }

    fn prepare_staged(
        &mut self,
        editor: &Editor<FileSource>,
    ) -> Result<PreparedBlockImport, SaveError> {
        self.check_destination(editor)?;
        let destination = editor.document().source();
        save_io(
            "checking the source before staging the edit",
            self.source.check_unchanged(),
        )?;
        save_io(
            "checking the document before staging the edit",
            destination.check_unchanged(),
        )?;
        let staging = self
            .staging
            .take()
            .ok_or(SaveError::Unsupported("No active block import"))?;
        Ok(PreparedBlockImport {
            plan: self.plan,
            revision: editor.document().revision()?,
            snapshot: Arc::new(Snapshot {
                file: Mutex::new(staging.file),
                len: self.range.len,
                _reservation: staging.reservation,
            }),
        })
    }
}

pub struct PreparedBlockImport {
    plan: BlockImportPlan,
    revision: DocumentRevision,
    snapshot: Arc<Snapshot>,
}

impl PreparedBlockImport {
    pub fn imported_bytes(&self) -> u64 {
        self.snapshot.len
    }

    /// Adopt the snapshot without revisiting the filesystem. The logical
    /// revision includes the document identity as well as its generation.
    pub fn apply(self, editor: &mut Editor<FileSource>) -> Result<(), SaveError> {
        if !self.revision.matches(editor.document()) {
            return Err(SaveError::Unsupported("The import destination changed"));
        }
        editor.apply_block_import(self.plan, self.snapshot)?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn concurrent_imports_cannot_overcommit_the_disk_budget() {
        let budget = ImportBudget::default();
        let start = std::sync::Barrier::new(2);
        std::thread::scope(|scope| {
            let reserve = || {
                start.wait();
                budget.reserve(MAX_IMPORT_BYTES as u64)
            };
            let first = scope.spawn(reserve);
            let second = scope.spawn(reserve);
            let first = first.join().unwrap();
            let second = second.join().unwrap();
            assert_ne!(first.is_ok(), second.is_ok());
            assert!(budget.reserve(1).is_err());
        });
        assert!(budget.reserve(MAX_IMPORT_BYTES as u64).is_ok());
    }

    #[test]
    fn import_disk_budget_releases_reservations_when_dropped() {
        let budget = ImportBudget::default();
        let reservation = budget.reserve(MAX_IMPORT_BYTES as u64).unwrap();
        assert!(budget.reserve(1).is_err());
        drop(reservation);
        assert!(budget.reserve(1).is_ok());
    }
}
