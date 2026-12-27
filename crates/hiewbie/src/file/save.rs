//! Cancellable native save staging. The source is replaced only by commit.

#[cfg(test)]
use super::save_faults::{Fault, fail_at};

use super::checked_rename;
#[cfg(windows)]
use super::normalize_temporary_attributes;
use super::recovery::{
    PendingReplacement, STAGE_PREFIX, STAGE_RANDOM_BYTES, checkpoint, in_place, require_new_record,
};
#[cfg(windows)]
use super::save_metadata::WINDOWS_SPARSE_FILE;
use super::save_metadata::{ReplacementMetadata, clear_inherited_acl};
use super::{
    Backing, FileSource, Fingerprint, MemberBytes, Publication, SaveError, UnverifiedMetadata,
    check_temporary_identity, checked_file_read_len, read_file_at, resolved_entry, save_io,
};
use hiewbie_core::{
    ByteSource, Document, DocumentRevision, FileOffset, MAX_READ_BYTES, SpillReview,
};
use sha2::{Digest, Sha256};
use std::{
    fs::{self, File, Metadata},
    io::{self, Seek, SeekFrom, Write},
    path::{Path, PathBuf},
    time::SystemTime,
};

pub enum SaveStart {
    Unchanged(FileSource),
    Staging(SaveJob),
}

pub enum SaveCommit {
    /// The saved file at its path, replaced or written in place.
    Replacement(FileSource),
    Device(FileSource),
    Copy(PathBuf),
}

enum SaveTarget {
    Replacement {
        metadata: Box<ReplacementMetadata>,
        digest: Box<Sha256>,
        opening_modified: SystemTime,
    },
    Copy(RecoveryBaseline),
}

/// The original bytes that a copy starts from.
enum RecoveryBaseline {
    File(FileBaseline),
    Member(MemberBytes),
}

impl RecoveryBaseline {
    /// The baseline, and whether its file is sparse.
    fn open(source: &FileSource) -> Result<(Self, bool), SaveError> {
        if let Backing::Member { bytes, .. } = &source.backing {
            return Ok((Self::Member(bytes.clone()), false));
        }
        let (baseline, metadata) = FileBaseline::open(source)?;
        Ok((Self::File(baseline), source_is_sparse(&metadata)))
    }

    fn verify(&self) -> io::Result<()> {
        match self {
            Self::File(file) => file.verify().map(drop),
            Self::Member(_) => Ok(()),
        }
    }
}

impl ByteSource for RecoveryBaseline {
    fn len(&self) -> u64 {
        match self {
            Self::File(file) => file.fingerprint.len,
            Self::Member(bytes) => bytes.len(),
        }
    }

    fn read_at(&mut self, offset: FileOffset, out: &mut [u8]) -> io::Result<usize> {
        match self {
            Self::File(file) => file.read_at(offset, out),
            Self::Member(bytes) => bytes.read_at(offset, out),
        }
    }
}

struct FileBaseline {
    file: File,
    fingerprint: Fingerprint,
    #[cfg(windows)]
    change_time: Option<i64>,
}

impl FileBaseline {
    fn open(source: &FileSource) -> Result<(Self, Metadata), SaveError> {
        let source = source.regular()?;
        let file = save_io(
            "opening a recovery reader for the original file",
            source.handle.as_file().try_clone(),
        )?;
        let baseline = Self {
            file,
            fingerprint: source.fingerprint.clone(),
            #[cfg(windows)]
            change_time: source.change_time,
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
        #[cfg(windows)]
        super::verify_windows_change_time(&self.file, self.change_time)?;
        Ok(metadata)
    }

    fn read_at(&mut self, offset: FileOffset, out: &mut [u8]) -> io::Result<usize> {
        let count = checked_file_read_len(self.fingerprint.len, offset, out)?;
        self.verify()?;
        let read = read_file_at(&mut self.file, offset, &mut out[..count])?;
        self.verify()?;
        Ok(read)
    }
}

enum SaveCheckpoint {
    Writing(Box<checkpoint::Writer>),
    Sealed(checkpoint::ActiveCheckpoint),
}

/// A save that is owned until the edit is canceled or committed.
pub struct SaveJob(Strategy);

enum Strategy {
    /// A complete new file takes the place of the old one.
    Image(Box<ImageJob>),
    /// A large file keeps its place and only the changed bytes are written.
    InPlace(Box<in_place::Job>),
}

/// A sibling temporary file with the complete output.
struct ImageJob {
    revision: DocumentRevision,
    review: Option<SpillReview>,
    path: PathBuf,
    temporary: tempfile::NamedTempFile,
    target: SaveTarget,
    checkpoint: Option<SaveCheckpoint>,
    sparse: bool,
    buffer: Vec<u8>,
    copied: u64,
    total: u64,
}

fn check_damage(
    document: &Document<FileSource>,
    review: Option<&SpillReview>,
) -> Result<(), SaveError> {
    if let Some(review) = review {
        review.verify(document)?;
    } else if let Some(damage) = document.review_spill()? {
        return Err(SaveError::SpillDamage(damage));
    }
    Ok(())
}

pub(super) fn read_output(
    document: &mut Document<FileSource>,
    review: Option<&SpillReview>,
    offset: FileOffset,
    out: &mut [u8],
) -> Result<usize, SaveError> {
    Ok(match review {
        Some(review) => review.read_at(document, offset, out)?,
        None => document.read_at(offset, out)?,
    })
}

impl SaveJob {
    /// Preserve sparse allocation when a sparse source can be staged sparsely.
    /// A dense fallback requires a separate confirmed invocation.
    /// This low-level entry point accepts loss of unobservable metadata.
    /// Interactive callers must use [`Self::begin_with_metadata_check`].
    pub fn begin(
        document: &Document<FileSource>,
        allow_dense: bool,
    ) -> Result<SaveStart, SaveError> {
        Self::begin_with_metadata_check(document, allow_dense, |_| true)
    }

    /// Check the exact snapshot used for staging. Refusal creates no temporary
    /// file or recovery record. A retry rereads the source and all metadata.
    pub fn begin_with_metadata_check(
        document: &Document<FileSource>,
        allow_dense: bool,
        approved: impl FnOnce(UnverifiedMetadata) -> bool,
    ) -> Result<SaveStart, SaveError> {
        Self::begin_reviewed(document, allow_dense, approved, None)
    }

    /// Only pass a review after confirming all its ranges. Metadata and
    /// dense-storage permissions are independent of this decision.
    pub fn begin_reviewed(
        document: &Document<FileSource>,
        allow_dense: bool,
        approved: impl FnOnce(UnverifiedMetadata) -> bool,
        review: Option<SpillReview>,
    ) -> Result<SaveStart, SaveError> {
        let source = document.source();
        let metadata = source.check_write_policy()?;
        let path = source.path().to_path_buf();
        let regular = source.regular()?;
        if !document.is_dirty() {
            if let Some(review) = &review {
                review.verify(document)?;
            }
            let mut refreshed = save_io(
                "refreshing the clean edit session",
                regular
                    .handle
                    .as_file()
                    .try_clone()
                    .and_then(|file| FileSource::from_file(path, file)),
            )?;
            save_io("verifying the refreshed source", source.check_unchanged())?;
            refreshed.regular_mut()?.restore_modified = regular.restore_modified;
            #[cfg(windows)]
            {
                // A clean edit cannot advance the revision authorized for
                // restoring a timestamp, even if mtime did not change.
                refreshed.regular_mut()?.change_time = regular.change_time;
            }
            return Ok(SaveStart::Unchanged(refreshed));
        }
        require_new_record(&path)?;
        let opening_modified = match regular.restore_modified {
            Some(original) => original,
            None => save_io("reading the opening modification time", metadata.modified())?,
        };
        // The file keeps its metadata, so nothing of it needs approval.
        if review.is_none()
            && let Some(job) = in_place::Job::begin(document, &metadata, opening_modified)?
        {
            check_damage(document, None)?;
            return Ok(SaveStart::Staging(Self(Strategy::InPlace(Box::new(job)))));
        }
        let metadata = source.check_save_policy()?;
        let captured = ReplacementMetadata::capture(source, &metadata)?;
        if let Some(risk) = captured.unverified()
            && !approved(risk)
        {
            return Err(SaveError::MetadataApprovalRequired(risk));
        }
        let target = SaveTarget::Replacement {
            metadata: Box::new(captured),
            digest: Box::new(Sha256::new()),
            opening_modified,
        };
        let sparse = source_is_sparse(&metadata);
        ImageJob::stage(document, path, target, sparse, allow_dense, review)
            .map(|job| SaveStart::Staging(Self(Strategy::Image(Box::new(job)))))
    }

    /// Stage a private recovery copy to a new file. An existing entry is
    /// rejected even if it appears to be unrelated to the open document.
    pub fn begin_copy(
        document: &Document<FileSource>,
        path: &Path,
        allow_dense: bool,
    ) -> Result<Self, SaveError> {
        Self::begin_reviewed_copy(document, path, allow_dense, None)
    }

    /// A separately confirmed recovery copy never replaces the source.
    pub fn begin_reviewed_copy(
        document: &Document<FileSource>,
        path: &Path,
        allow_dense: bool,
        review: Option<SpillReview>,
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
        let (baseline, sparse) = RecoveryBaseline::open(document.source())?;
        ImageJob::stage(
            document,
            path,
            SaveTarget::Copy(baseline),
            sparse,
            allow_dense,
            review,
        )
        .map(|job| Self(Strategy::Image(Box::new(job))))
    }

    pub const fn is_copy(&self) -> bool {
        match &self.0 {
            Strategy::Image(job) => job.is_copy(),
            Strategy::InPlace(_) => false,
        }
    }

    pub const fn progress(&self) -> (u64, u64) {
        match &self.0 {
            Strategy::Image(job) => (job.copied, job.total),
            Strategy::InPlace(job) => job.progress(),
        }
    }

    pub fn checkpoint_progress(&self) -> Option<(u64, u64)> {
        match &self.0 {
            Strategy::Image(job) => job.checkpoint_progress(),
            Strategy::InPlace(job) => (!job.is_sealed()).then(|| job.progress()),
        }
    }

    pub const fn is_staged(&self) -> bool {
        match &self.0 {
            Strategy::Image(job) => job.is_staged(),
            Strategy::InPlace(job) => job.is_sealed(),
        }
    }

    pub fn checkpoint_needs_sync(&self) -> bool {
        match &self.0 {
            Strategy::Image(job) => job.checkpoint_needs_sync(),
            Strategy::InPlace(job) => job.needs_sync(),
        }
    }

    /// Flush and publish the completed checkpoint before the file changes.
    /// The caller can run this on a worker with a shared document reference.
    pub fn sync_checkpoint(&mut self, document: &Document<FileSource>) -> Result<(), SaveError> {
        match &mut self.0 {
            Strategy::Image(job) => job.sync_checkpoint(document),
            Strategy::InPlace(job) => job.seal(document),
        }
    }

    /// Advance a blocking save. Terminal callers split staging and syncing so
    /// the checkpoint flush can run while the terminal continues polling input.
    pub fn step(&mut self, document: &mut Document<FileSource>) -> Result<(), SaveError> {
        self.stage_step(document)?;
        if self.checkpoint_needs_sync() {
            self.sync_checkpoint(document)?;
            self.stage_step(document)?;
        }
        Ok(())
    }

    /// Copy at most one buffer. A completed checkpoint needs a separate sync
    /// before copying any bytes to the complete staging file.
    pub fn stage_step(&mut self, document: &mut Document<FileSource>) -> Result<(), SaveError> {
        match &mut self.0 {
            Strategy::Image(job) => job.stage_step(document),
            Strategy::InPlace(job) => job.stage(document),
        }
    }

    /// Finalize staging and verify the newly published file entry.
    pub fn commit(self, document: &Document<FileSource>) -> Result<SaveCommit, SaveError> {
        self.commit_with_publication(document, &Publication::default(), || {})
    }

    /// Notify the caller once the destination entry is published, before any
    /// post-publication sync or verification. The result still governs adoption.
    pub fn commit_with_publication(
        self,
        document: &Document<FileSource>,
        publication: &Publication,
        published: impl FnOnce(),
    ) -> Result<SaveCommit, SaveError> {
        publication.check_canceled()?;
        match self.0 {
            Strategy::Image(job) => job.commit_with_publication(document, publication, published),
            Strategy::InPlace(job) => job
                .commit(document, publication, published)
                .map(SaveCommit::Replacement),
        }
    }
}

impl ImageJob {
    fn stage(
        document: &Document<FileSource>,
        path: PathBuf,
        target: SaveTarget,
        source_sparse: bool,
        allow_dense: bool,
        review: Option<SpillReview>,
    ) -> Result<Self, SaveError> {
        let revision = document.revision()?;
        check_damage(document, review.as_ref())?;
        let parent = path.parent().ok_or(SaveError::Unsupported(
            "the destination path has no parent directory",
        ))?;
        #[cfg(test)]
        save_io(
            "creating the temporary save file",
            fail_at(Fault::StageCreate),
        )?;
        let temporary = save_io(
            "creating the temporary save file",
            tempfile::Builder::new()
                .prefix(STAGE_PREFIX)
                .rand_bytes(STAGE_RANDOM_BYTES)
                .tempfile_in(parent),
        )?;
        clear_inherited_acl(temporary.as_file())?;
        if let SaveTarget::Replacement { ref metadata, .. } = target {
            metadata.prepare_stage(temporary.as_file())?;
        }
        let sparse = !allow_dense && source_sparse;
        if sparse && !supports_sparse(temporary.as_file())? {
            return Err(SaveError::SparseUnavailable {
                dense_bytes: document.len(),
            });
        }
        let checkpoint = if matches!(target, SaveTarget::Replacement { .. }) {
            Some(SaveCheckpoint::Writing(Box::new(
                checkpoint::Writer::begin(document, &temporary, sparse, review.is_some())?,
            )))
        } else {
            None
        };
        Ok(Self {
            revision,
            review,
            path,
            temporary,
            target,
            checkpoint,
            sparse,
            buffer: vec![0; MAX_READ_BYTES],
            copied: 0,
            total: document.len(),
        })
    }

    const fn is_copy(&self) -> bool {
        matches!(self.target, SaveTarget::Copy(_))
    }

    fn checkpoint_progress(&self) -> Option<(u64, u64)> {
        let Some(SaveCheckpoint::Writing(writer)) = self.checkpoint.as_ref() else {
            return None;
        };
        Some(writer.progress())
    }

    const fn is_staged(&self) -> bool {
        self.copied == self.total
            && (self.is_copy() || matches!(self.checkpoint, Some(SaveCheckpoint::Sealed(_))))
    }

    fn validate(&self, document: &Document<FileSource>) -> Result<(), SaveError> {
        if !self.revision.matches(document) {
            return Err(SaveError::Unsupported(
                "the document changed during save staging. Restart the save.",
            ));
        }
        Ok(())
    }

    fn checkpoint_needs_sync(&self) -> bool {
        matches!(&self.checkpoint, Some(SaveCheckpoint::Writing(writer)) if writer.is_written())
    }

    /// Flush and publish the completed checkpoint before full-image staging.
    /// The caller can run this on a worker with a shared document reference.
    fn sync_checkpoint(&mut self, document: &Document<FileSource>) -> Result<(), SaveError> {
        self.validate(document)?;
        let Some(SaveCheckpoint::Writing(writer)) = self.checkpoint.take_if(
            |state| matches!(state, SaveCheckpoint::Writing(writer) if writer.is_written()),
        ) else {
            return Err(SaveError::Unsupported(
                "no complete edit checkpoint to sync",
            ));
        };
        self.checkpoint = Some(SaveCheckpoint::Sealed(writer.seal(document.source())?));
        #[cfg(test)]
        save_io(
            "starting complete save staging",
            fail_at(Fault::CheckpointSealed),
        )?;
        Ok(())
    }

    /// Copy at most one buffer. A completed checkpoint needs a separate sync
    /// before copying any bytes to the complete staging file.
    fn stage_step(&mut self, document: &mut Document<FileSource>) -> Result<(), SaveError> {
        self.validate(document)?;
        if let Some(SaveCheckpoint::Writing(writer)) = &mut self.checkpoint {
            return writer.step(document, self.review.as_ref(), &mut self.buffer);
        }
        if self.checkpoint.is_none() && !self.is_copy() {
            return Err(SaveError::Unsupported(
                "the edit checkpoint must be restarted",
            ));
        }
        if self.is_staged() {
            return Ok(());
        }
        let offset = FileOffset::new(self.copied);
        let count = match &mut self.target {
            SaveTarget::Replacement { .. } => {
                read_output(document, self.review.as_ref(), offset, &mut self.buffer)?
            }
            SaveTarget::Copy(baseline) => match &self.review {
                Some(review) => {
                    review.read_at_from(document, baseline, offset, &mut self.buffer)?
                }
                None => document.read_at_from(baseline, offset, &mut self.buffer)?,
            },
        };
        if count == 0 {
            return Err(io::Error::new(
                io::ErrorKind::UnexpectedEof,
                "source truncated during save",
            )
            .into());
        }
        let bytes = &self.buffer[..count];
        #[cfg(test)]
        if let Err(error) = fail_at(Fault::PartialWrite) {
            write_chunk(
                self.temporary.as_file_mut(),
                false,
                offset.get(),
                &bytes[..bytes.len().min(3)],
            )?;
            return save_io("writing the temporary save file", Err(error));
        }
        write_chunk(
            self.temporary.as_file_mut(),
            self.sparse,
            offset.get(),
            bytes,
        )?;
        if let SaveTarget::Replacement { digest, .. } = &mut self.target {
            digest.update(bytes);
        }
        self.copied += count as u64;
        #[cfg(test)]
        fail_at(Fault::StageChunkWritten)?;
        Ok(())
    }

    /// Notify the caller once the destination entry is published, before any
    /// post-publication sync or verification. The result still governs adoption.
    fn commit_with_publication(
        self,
        document: &Document<FileSource>,
        publication: &Publication,
        published: impl FnOnce(),
    ) -> Result<SaveCommit, SaveError> {
        publication.check_canceled()?;
        self.validate(document)?;
        if !self.is_staged() {
            return Err(SaveError::Unsupported(
                "the temporary save file has not been fully staged",
            ));
        }
        check_damage(document, self.review.as_ref())?;
        publication.check_canceled()?;
        let Self {
            path,
            temporary,
            target,
            checkpoint,
            sparse,
            total,
            ..
        } = self;
        #[cfg(test)]
        save_io("setting the final file length", fail_at(Fault::StageResize))?;
        finish_staged_length(temporary.as_file(), sparse, total)?;
        #[cfg(windows)]
        let temporary = normalize_temporary_attributes(temporary)?;
        #[cfg(test)]
        save_io("syncing the temporary save file", fail_at(Fault::StageSync))?;
        save_io(
            "syncing the temporary save file",
            temporary.as_file().sync_all(),
        )?;
        publication.check_canceled()?;
        match target {
            SaveTarget::Replacement {
                digest,
                metadata,
                opening_modified,
            } => {
                let Some(SaveCheckpoint::Sealed(checkpoint)) = checkpoint.as_ref() else {
                    return Err(SaveError::Unsupported(
                        "the recovery checkpoint was not sealed",
                    ));
                };
                let pending = PendingReplacement::arm(
                    temporary,
                    document,
                    digest.finalize().into(),
                    Some(checkpoint),
                )?;
                let result = publication
                    .check_canceled()
                    .and_then(|()| pending.apply_metadata(&metadata, sparse))
                    .and_then(|()| publication.check_canceled())
                    .and_then(|()| metadata.verify_source(document.source()))
                    .and_then(|()| {
                        pending.replace(document.source(), |file, from, to, source, watch| {
                            // Windows restores the private staging DACL on refusal.
                            // After publication that would change the user's file.
                            let mut published_error = None;
                            metadata.rename(file, || {
                                #[cfg(test)]
                                if fail_at(Fault::CancelBeforeRename).is_err() {
                                    assert!(publication.cancel());
                                }
                                publication.begin_write()?;
                                match checked_rename::replace(from, to, file, source, watch) {
                                    Err(error)
                                        if error.get_ref().is_some_and(|e| {
                                            e.is::<checked_rename::PublishedOverChange>()
                                        }) =>
                                    {
                                        published_error = Some(error);
                                        Ok(())
                                    }
                                    result => result,
                                }
                            })?;
                            published_error.map_or(Ok(()), Err)
                        })
                    });
                match result {
                    Ok(()) => {}
                    Err(SaveError::Canceled) => {
                        pending.discard()?;
                        return Err(SaveError::Canceled);
                    }
                    Err(error @ SaveError::ReplacedButRefreshFailed(_)) => {
                        // The destination was published and needs inspection.
                        publication.mark_published();
                        published();
                        return Err(error);
                    }
                    Err(error) => return Err(SaveError::RecoveryRetained(Box::new(error))),
                }
                publication.mark_published();
                published();
                let mut saved = pending.finish(path)?;
                saved.regular_mut()?.restore_modified = Some(opening_modified);
                Ok(SaveCommit::Replacement(saved))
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
                let persisted = publication.perform(|| {
                    save_io(
                        "creating the recovery copy without replacing an existing file",
                        temporary
                            .persist_noclobber(&path)
                            .map_err(|error| error.error),
                    )
                })?;
                published();
                super::recovery::sync_directory(&path)
                    .map_err(SaveError::CopyPublishedButRefreshFailed)?;
                let verified = FileSource::from_file(path, persisted)
                    .map_err(SaveError::CopyPublishedButRefreshFailed)?;
                Ok(SaveCommit::Copy(verified.path))
            }
        }
    }
}

pub(super) fn source_is_sparse(metadata: &Metadata) -> bool {
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        metadata.blocks().saturating_mul(512) < metadata.len()
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        metadata.file_attributes() & WINDOWS_SPARSE_FILE != 0
    }
    #[cfg(not(any(unix, windows)))]
    {
        let _ = metadata;
        false
    }
}

pub(super) fn supports_sparse(temporary: &File) -> Result<bool, SaveError> {
    #[cfg(any(unix, windows))]
    const PROBE_BYTES: u64 = 1024 * 1024;
    #[cfg(test)]
    if fail_at(Fault::SparseUnsupported).is_err() {
        return Ok(false);
    }
    #[cfg(unix)]
    {
        // Check the actual staging filesystem before committing to a sparse
        // strategy. Clean up the small probe before writing document bytes.
        save_io("probing sparse allocation", temporary.set_len(PROBE_BYTES))?;
        let sparse = source_is_sparse(&save_io("reading sparse allocation", temporary.metadata())?);
        save_io("clearing the sparse allocation probe", temporary.set_len(0))?;
        Ok(sparse)
    }
    #[cfg(windows)]
    {
        use std::os::windows::io::AsHandle;

        if !save_io(
            "enabling sparse allocation",
            hiewbie_windows_metadata::enable_sparse(temporary.as_handle()),
        )? {
            return Ok(false);
        }
        save_io("probing sparse allocation", temporary.set_len(PROBE_BYTES))?;
        let allocation = hiewbie_windows_metadata::allocated_bytes(temporary.as_handle());
        save_io("clearing the sparse allocation probe", temporary.set_len(0))?;
        match allocation {
            Ok(bytes) => Ok(bytes < PROBE_BYTES),
            Err(error) if error.kind() == io::ErrorKind::Unsupported => Ok(false),
            Err(error) => save_io("verifying sparse allocation", Err(error)),
        }
    }
    #[cfg(not(any(unix, windows)))]
    {
        let _ = temporary;
        Ok(false)
    }
}

pub(super) fn finish_staged_length(file: &File, sparse: bool, total: u64) -> Result<(), SaveError> {
    if sparse && save_io("reading the staged file length", file.metadata())?.len() < total {
        // APFS can allocate the entire zero tail when extending a file with
        // dirty writes. Sync the written extents before extending the hole.
        save_io(
            "syncing sparse extents before setting the final length",
            file.sync_all(),
        )?;
    }
    save_io("setting the final file length", file.set_len(total))
}

pub(super) fn write_chunk(
    output: &mut File,
    sparse: bool,
    offset: u64,
    bytes: &[u8],
) -> Result<(), SaveError> {
    if sparse && bytes.iter().all(|byte| *byte == 0) {
        return Ok(());
    }
    // A short write can move the file cursor without completing this chunk.
    // Each retry starts at the last fully published staging offset.
    save_io(
        "seeking to the staged data",
        output.seek(SeekFrom::Start(offset)),
    )?;
    save_io("writing the temporary save file", output.write_all(bytes))
}
