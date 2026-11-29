//! Cancellable native save staging. The source is replaced only by commit.

#[cfg(windows)]
use super::normalize_temporary_attributes;
use super::{
    FileSource, Fingerprint, SaveError, check_replacement_owner, check_temporary_identity,
    checked_file_read_len, commit_temporary, read_file_at, resolved_entry, save_io,
};
use hiewbie_core::{ByteSource, Document, DocumentRevision, FileOffset, MAX_READ_BYTES};
use std::{
    fs::{self, File, Metadata, Permissions},
    io::{self, Seek, SeekFrom, Write},
    path::{Path, PathBuf},
};

pub enum SaveStart {
    Unchanged(FileSource),
    Staging(SaveJob),
}

pub enum SaveCommit {
    Replacement(FileSource),
    Copy(PathBuf),
}

enum SaveTarget {
    Replacement(Permissions),
    Copy(RecoveryBaseline),
}

struct RecoveryBaseline {
    file: File,
    fingerprint: Fingerprint,
}

impl RecoveryBaseline {
    fn open(source: &FileSource) -> Result<(Self, Metadata), SaveError> {
        let file = save_io(
            "opening a recovery reader for the original file",
            source.handle.as_file().try_clone(),
        )?;
        let baseline = Self {
            file,
            fingerprint: source.fingerprint.clone(),
        };
        let metadata = save_io(
            "verifying the original bytes for recovery",
            baseline.verify(),
        )?;
        Ok((baseline, metadata))
    }

    fn verify(&self) -> io::Result<Metadata> {
        let metadata = self.file.metadata()?;
        if Fingerprint::read(&metadata)? != self.fingerprint {
            return Err(io::Error::other(
                "the original bytes can no longer be verified for a recovery copy",
            ));
        }
        Ok(metadata)
    }
}

impl ByteSource for RecoveryBaseline {
    fn len(&self) -> u64 {
        self.fingerprint.len
    }

    fn read_at(&mut self, offset: FileOffset, out: &mut [u8]) -> io::Result<usize> {
        let count = checked_file_read_len(self.len(), offset, out)?;
        self.verify()?;
        let read = read_file_at(&mut self.file, offset, &mut out[..count])?;
        self.verify()?;
        Ok(read)
    }
}

/// A sibling temporary file owned until the edit is canceled or committed.
pub struct SaveJob {
    revision: DocumentRevision,
    path: PathBuf,
    temporary: tempfile::NamedTempFile,
    target: SaveTarget,
    sparse: bool,
    buffer: Vec<u8>,
    copied: u64,
    total: u64,
}

impl SaveJob {
    /// Preserve sparse allocation when a sparse source can be staged sparsely.
    /// A dense fallback requires a separate confirmed invocation.
    pub fn begin(
        document: &Document<FileSource>,
        allow_dense: bool,
    ) -> Result<SaveStart, SaveError> {
        let metadata = document.source().check_save_policy()?;
        let path = document.source().path().to_path_buf();
        if !document.is_dirty() {
            return save_io("refreshing the clean edit session", FileSource::open(path))
                .map(SaveStart::Unchanged);
        }
        let target = SaveTarget::Replacement(metadata.permissions());
        Self::stage(document, path, target, &metadata, allow_dense).map(SaveStart::Staging)
    }

    /// Stage a private recovery copy to a new file. An existing entry is
    /// rejected even if it appears to be unrelated to the open document.
    pub fn begin_copy(
        document: &Document<FileSource>,
        path: &Path,
        allow_dense: bool,
    ) -> Result<Self, SaveError> {
        let path = save_io(
            "resolving the recovery copy path",
            std::path::absolute(path),
        )?;
        let path = resolved_entry(&path)?;
        if resolved_entry(document.source().path()).is_ok_and(|original| original == path) {
            return Err(SaveError::Unsupported(
                "choose a new path outside the original file entry",
            ));
        }
        match fs::symlink_metadata(&path) {
            Ok(_) => {
                return Err(SaveError::Unsupported(
                    "the recovery copy path already exists",
                ));
            }
            Err(error) if error.kind() == io::ErrorKind::NotFound => {}
            Err(error) => save_io("checking the recovery copy path", Err(error))?,
        }
        let (baseline, metadata) = RecoveryBaseline::open(document.source())?;
        Self::stage(
            document,
            path,
            SaveTarget::Copy(baseline),
            &metadata,
            allow_dense,
        )
    }

    fn stage(
        document: &Document<FileSource>,
        path: PathBuf,
        target: SaveTarget,
        metadata: &Metadata,
        allow_dense: bool,
    ) -> Result<Self, SaveError> {
        let revision = document.revision()?;
        let parent = path.parent().ok_or(SaveError::Unsupported(
            "the destination path has no parent directory",
        ))?;
        let temporary = save_io(
            "creating the temporary save file",
            tempfile::Builder::new()
                .prefix(".hiewbie-")
                .tempfile_in(parent),
        )?;
        if matches!(target, SaveTarget::Replacement(_)) {
            check_replacement_owner(&temporary, metadata)?;
        }
        let sparse = !allow_dense && source_is_sparse(metadata);
        if sparse && !supports_sparse(temporary.as_file())? {
            return Err(SaveError::SparseUnavailable {
                dense_bytes: document.len(),
            });
        }
        Ok(Self {
            revision,
            path,
            temporary,
            target,
            sparse,
            buffer: vec![0; MAX_READ_BYTES],
            copied: 0,
            total: document.len(),
        })
    }

    pub const fn is_copy(&self) -> bool {
        matches!(self.target, SaveTarget::Copy(_))
    }

    pub const fn progress(&self) -> (u64, u64) {
        (self.copied, self.total)
    }

    pub const fn is_staged(&self) -> bool {
        self.copied == self.total
    }

    fn validate(&self, document: &Document<FileSource>) -> Result<(), SaveError> {
        if !self.revision.matches(document) {
            return Err(SaveError::Unsupported(
                "the document changed during save staging. Restart the save.",
            ));
        }
        Ok(())
    }

    /// Copy one bounded chunk. This method never replaces the original.
    pub fn step(&mut self, document: &mut Document<FileSource>) -> Result<(), SaveError> {
        self.validate(document)?;
        if self.is_staged() {
            return Ok(());
        }
        let offset = FileOffset::new(self.copied);
        let count = match &mut self.target {
            SaveTarget::Replacement(_) => document.read_at(offset, &mut self.buffer)?,
            SaveTarget::Copy(baseline) => {
                document.read_at_from(baseline, offset, &mut self.buffer)?
            }
        };
        self.write_chunk(offset, count)?;
        self.copied += count as u64;
        Ok(())
    }

    fn write_chunk(&mut self, offset: FileOffset, count: usize) -> Result<(), SaveError> {
        if count == 0 {
            return Err(io::Error::new(
                io::ErrorKind::UnexpectedEof,
                "source truncated during save",
            )
            .into());
        }
        let bytes = &self.buffer[..count];
        let output = self.temporary.as_file_mut();
        if self.sparse {
            if bytes.iter().all(|byte| *byte == 0) {
                return Ok(());
            }
            save_io(
                "seeking to the staged data",
                output.seek(SeekFrom::Start(offset.get())),
            )?;
        }
        write_bytes(output, bytes)
    }

    /// Finalize staging and verify the newly published file entry.
    pub fn commit(self, document: &Document<FileSource>) -> Result<SaveCommit, SaveError> {
        self.validate(document)?;
        if !self.is_staged() {
            return Err(SaveError::Unsupported(
                "the temporary save file has not been fully staged",
            ));
        }
        let Self {
            path,
            temporary,
            target,
            total,
            ..
        } = self;
        save_io(
            "setting the final file length",
            temporary.as_file().set_len(total),
        )?;
        if let SaveTarget::Replacement(permissions) = &target {
            save_io(
                "preserving file permissions",
                temporary.as_file().set_permissions(permissions.clone()),
            )?;
        }
        #[cfg(windows)]
        let temporary = normalize_temporary_attributes(temporary)?;
        save_io(
            "syncing the temporary save file",
            temporary.as_file().sync_all(),
        )?;
        match target {
            SaveTarget::Replacement(_) => {
                document.source().check_save_policy()?;
                save_io(
                    "checking temporary file identity",
                    check_temporary_identity(&temporary),
                )?;
                let persisted = commit_temporary(temporary, &path)?;
                FileSource::from_file(path, persisted)
                    .map(SaveCommit::Replacement)
                    .map_err(SaveError::ReplacedButRefreshFailed)
            }
            SaveTarget::Copy(baseline) => {
                save_io(
                    "verifying the original bytes before publication",
                    baseline.verify(),
                )?;
                save_io(
                    "checking temporary file identity",
                    check_temporary_identity(&temporary),
                )?;
                let persisted = save_io(
                    "creating the recovery copy without replacing an existing file",
                    temporary
                        .persist_noclobber(&path)
                        .map_err(|error| error.error),
                )?;
                let verified = FileSource::from_file(path, persisted)
                    .map_err(SaveError::CopyPublishedButRefreshFailed)?;
                Ok(SaveCommit::Copy(verified.path))
            }
        }
    }
}

fn source_is_sparse(metadata: &Metadata) -> bool {
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        metadata.blocks().saturating_mul(512) < metadata.len()
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        // FILE_ATTRIBUTE_SPARSE_FILE
        metadata.file_attributes() & 0x200 != 0
    }
    #[cfg(not(any(unix, windows)))]
    {
        let _ = metadata;
        false
    }
}

fn supports_sparse(temporary: &File) -> Result<bool, SaveError> {
    #[cfg(unix)]
    {
        // Check the actual staging filesystem before committing to a sparse
        // strategy. Clean up the small probe before writing document bytes.
        save_io("probing sparse allocation", temporary.set_len(1024 * 1024))?;
        let sparse = source_is_sparse(&save_io("reading sparse allocation", temporary.metadata())?);
        save_io("clearing the sparse allocation probe", temporary.set_len(0))?;
        Ok(sparse)
    }
    #[cfg(not(unix))]
    {
        // Windows needs FSCTL_SET_SPARSE on the new file. Until the native
        // adapter can request it, require an explicit dense fallback.
        let _ = temporary;
        Ok(false)
    }
}

pub(super) fn write_bytes(output: &mut impl Write, bytes: &[u8]) -> Result<(), SaveError> {
    save_io("writing the temporary save file", output.write_all(bytes))
}
