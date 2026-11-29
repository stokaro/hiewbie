//! Cancellable native save staging. The source is replaced only by commit.

#[cfg(windows)]
use super::normalize_temporary_attributes;
use super::{
    FileSource, SaveError, check_replacement_owner, check_temporary_identity, commit_temporary,
    save_io,
};
use hiewbie_core::{ByteSource, Document, DocumentRevision, FileOffset, MAX_READ_BYTES};
use std::{
    fs::{File, Metadata, Permissions},
    io::{self, Seek, SeekFrom, Write},
    path::PathBuf,
};

pub enum SaveStart {
    Unchanged(FileSource),
    Staging(SaveJob),
}

/// A sibling temporary file owned until the edit is canceled or committed.
pub struct SaveJob {
    revision: DocumentRevision,
    path: PathBuf,
    temporary: tempfile::NamedTempFile,
    permissions: Permissions,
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
        let revision = document.revision()?;
        let parent = path.parent().ok_or(SaveError::Unsupported(
            "the source path has no parent directory",
        ))?;
        let temporary = save_io(
            "creating the temporary save file",
            tempfile::Builder::new()
                .prefix(".hiewbie-")
                .tempfile_in(parent),
        )?;
        check_replacement_owner(&temporary, &metadata)?;
        let sparse = if !allow_dense && source_is_sparse(&metadata) {
            if !supports_sparse(temporary.as_file())? {
                return Err(SaveError::SparseUnavailable {
                    dense_bytes: document.len(),
                });
            }
            true
        } else {
            false
        };
        Ok(SaveStart::Staging(Self {
            revision,
            path,
            temporary,
            permissions: metadata.permissions(),
            sparse,
            buffer: vec![0; MAX_READ_BYTES],
            copied: 0,
            total: document.len(),
        }))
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
        let offset = self.copied;
        let output = self.temporary.as_file_mut();
        let copied = copy_chunk(document, offset, &mut self.buffer, |bytes| {
            if self.sparse {
                if bytes.iter().all(|byte| *byte == 0) {
                    return Ok(());
                }
                save_io(
                    "seeking to the staged data",
                    output.seek(SeekFrom::Start(offset)),
                )?;
            }
            save_io("writing the temporary save file", output.write_all(bytes))
        })?;
        self.copied += copied as u64;
        Ok(())
    }

    /// Finish the replacement and obtain its verified source. The frontend
    /// calls this after giving the user an opportunity to cancel staging.
    pub fn commit(self, document: &Document<FileSource>) -> Result<FileSource, SaveError> {
        self.validate(document)?;
        if !self.is_staged() {
            return Err(SaveError::Unsupported(
                "the temporary save file has not been fully staged",
            ));
        }
        let Self {
            path,
            temporary,
            permissions,
            total,
            ..
        } = self;
        save_io(
            "setting the final file length",
            temporary.as_file().set_len(total),
        )?;
        save_io(
            "preserving file permissions",
            temporary.as_file().set_permissions(permissions),
        )?;
        #[cfg(windows)]
        let temporary = normalize_temporary_attributes(temporary)?;
        save_io(
            "syncing the temporary save file",
            temporary.as_file().sync_all(),
        )?;
        document.source().check_save_policy()?;
        save_io(
            "checking temporary file identity",
            check_temporary_identity(&temporary),
        )?;
        let persisted = commit_temporary(temporary, &path)?;
        FileSource::from_file(path, persisted).map_err(SaveError::ReplacedButRefreshFailed)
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

pub(super) fn copy_chunk<S: ByteSource>(
    document: &mut Document<S>,
    offset: u64,
    buffer: &mut [u8],
    write: impl FnOnce(&[u8]) -> Result<(), SaveError>,
) -> Result<usize, SaveError> {
    let read = document.read_at(FileOffset::new(offset), buffer)?;
    if read == 0 {
        return Err(
            io::Error::new(io::ErrorKind::UnexpectedEof, "source truncated during save").into(),
        );
    }
    write(&buffer[..read])?;
    Ok(read)
}
