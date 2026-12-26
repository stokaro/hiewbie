//! Native recovery for the F9 replacement boundary. The durable intent is
//! published before replacement and reconciled against actual files on reopen.

#[cfg(test)]
use super::save_faults::{Fault, fail_at};

use super::checked_rename::{PublishedOverChange, SourceWatch};
use super::save_metadata::ReplacementMetadata;
use super::{
    FileSource, Fingerprint, SaveError, check_temporary_identity, open_regular, resolved_entry,
    save_io,
};
use hiewbie_core::{
    ByteSource, Document, FileOffset, MAX_READ_BYTES,
    patch::{PatchPlan, hex},
};
use same_file::Handle;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    fs::{self, File},
    io::{self, Read, Seek, SeekFrom, Write},
    path::{Path, PathBuf},
};

pub(super) mod checkpoint;
pub(super) mod in_place;
pub(super) mod originals;
pub(super) mod pending;
mod reservation;
mod unfinished;

pub use reservation::{OriginalPlace, ReservedOriginal};
pub(super) use reservation::{
    RESERVE_PREFIX, RESERVE_RANDOM_BYTES, RESERVED_ORIGINAL, RESERVED_STAGE,
};
pub use unfinished::{UnfinishedEdit, UnfinishedState, set_record_aside, unfinished_files};

pub(super) const STAGE_PREFIX: &str = ".hiewbie-save-";
/// Unpublished early checkpoints. Only a published record is recoverable.
pub(super) const CHECKPOINT_PREFIX: &str = ".hiewbie-checkpoint-";
pub(super) const STAGE_RANDOM_BYTES: usize = 12;
const VERSION: u32 = 2;
const MAX_RECORD_BYTES: u64 = 64 * 1024;
const MAX_RANGES: usize = 256;

#[derive(Clone, Copy, Debug, Deserialize, Eq, Hash, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub(super) struct FileId {
    volume: u64,
    index: u64,
}

impl FileId {
    pub(super) fn read(file: &File) -> io::Result<Self> {
        #[cfg(unix)]
        {
            use std::os::unix::fs::MetadataExt;
            let metadata = file.metadata()?;
            Ok(Self {
                volume: metadata.dev(),
                index: metadata.ino(),
            })
        }
        #[cfg(windows)]
        {
            let information = winapi_util::file::information(file)?;
            Ok(Self {
                volume: information.volume_serial_number(),
                index: information.file_index(),
            })
        }
        #[cfg(not(any(unix, windows)))]
        {
            let _ = file;
            Err(io::Error::new(
                io::ErrorKind::Unsupported,
                "file identity unavailable",
            ))
        }
    }
}

/// The volume on which a record's identities are compared.
///
/// A device number need not survive a restart. FreeBSD numbers a UFS disk in
/// the order devfs finds it, Linux assigns device-mapper minors and Btrfs
/// subvolume numbers when they are activated, and macOS numbers APFS volumes
/// as their disks attach. A save creates its stage beside its record, so the
/// stage's recorded volume is the record's. When the record is now on another
/// number, an identity recorded on the old one is compared as the same index
/// on the record's current volume. Every other volume keeps its number, so a
/// file on another volume or Btrfs subvolume never matches a recorded one.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) struct Volume {
    recorded: u64,
    current: u64,
}

impl Volume {
    /// `stage` is the recorded identity of the stage made beside `record`.
    fn of(record: &File, stage: FileId) -> io::Result<Self> {
        Ok(Self {
            recorded: stage.volume,
            current: FileId::read(record)?.volume,
        })
    }

    const fn renumbered(self) -> bool {
        self.recorded != self.current
    }

    const fn file(self, id: FileId) -> FileId {
        if id.volume == self.recorded {
            FileId {
                volume: self.current,
                index: id.index,
            }
        } else {
            id
        }
    }

    fn revision(self, revision: &mut Revision) {
        revision.id = self.file(revision.id);
        revision
            .fingerprint
            .move_device(self.recorded, self.current);
    }

    /// `what` is not the recorded file. Name the volumes if they differ.
    fn mismatch(self, what: &str) -> io::Error {
        let message = if self.renumbered() {
            format!(
                "{what} has a different file identity. The record was written on volume {}, and its directory is now on volume {}; only files on that volume can match",
                self.recorded, self.current
            )
        } else {
            format!("{what} has a different file identity")
        };
        io::Error::new(io::ErrorKind::InvalidData, message)
    }
}

impl From<FileId> for hiewbie_core::annotations::sidecar::FileIdentity {
    fn from(id: FileId) -> Self {
        Self {
            volume: id.volume,
            index: id.index,
        }
    }
}

#[derive(Clone, Debug, Deserialize, Serialize, Eq, PartialEq)]
#[serde(deny_unknown_fields)]
struct Revision {
    id: FileId,
    fingerprint: Fingerprint,
    #[cfg(windows)]
    #[serde(default)]
    change_time: Option<i64>,
}

impl Revision {
    fn capture(source: &FileSource) -> io::Result<Self> {
        let source = source.regular()?;
        Ok(Self {
            id: FileId::read(source.handle.as_file())?,
            fingerprint: source.fingerprint.clone(),
            #[cfg(windows)]
            change_time: source.change_time,
        })
    }

    fn matches(&self, source: &FileSource) -> io::Result<bool> {
        let source = source.regular()?;
        // Older Windows recovery records lack change time. They still
        // authenticate the staged bytes, but cannot prove the named file
        // stayed unchanged when a writer restored its last-write time.
        #[cfg(windows)]
        if self.change_time.is_none() || self.change_time != source.change_time {
            return Ok(false);
        }
        Ok(self.fingerprint == source.fingerprint
            && self.id == FileId::read(source.handle.as_file())?)
    }
}

#[derive(Debug, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
enum Phase {
    // Keep the version 1/2 spelling. This phase seals the logical bytes.
    #[serde(rename = "ready_to_replace")]
    DefaultStreamReady,
}

#[derive(Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Record {
    version: u32,
    phase: Phase,
    journal_name: String,
    source: Revision,
    staged_name: String,
    staged_id: FileId,
    staged_len: u64,
    staged_digest: [u8; 32],
    // Each pair contains the source and staged [start, length] ranges.
    // Null means that only the complete replacement extent was retained.
    ranges: Option<Vec<[[u64; 2]; 2]>>,
}

impl Record {
    fn relocate(&mut self, volume: Volume) {
        self.staged_id = volume.file(self.staged_id);
        volume.revision(&mut self.source);
    }

    fn validate(&self, journal: &Path) -> io::Result<()> {
        let name_valid = self
            .staged_name
            .strip_prefix(STAGE_PREFIX)
            .is_some_and(|suffix| {
                suffix.len() == STAGE_RANDOM_BYTES
                    && suffix.bytes().all(|byte| byte.is_ascii_alphanumeric())
            });
        let ranges_valid = self.ranges.as_ref().is_none_or(|ranges| {
            if ranges.len() > MAX_RANGES {
                return false;
            }
            let mut ends = [0, 0];
            let limit = [self.source.fingerprint.len, self.staged_len];
            for range in ranges {
                for (index, &[start, len]) in range.iter().enumerate() {
                    let Some(end) = start.checked_add(len) else {
                        return false;
                    };
                    if start < ends[index] || end > limit[index] {
                        return false;
                    }
                    ends[index] = end;
                }
            }
            true
        });
        if !matches!(self.version, 1 | VERSION)
            || journal.file_name() != Some(std::ffi::OsStr::new(&self.journal_name))
            || !name_valid
            || !ranges_valid
        {
            return Err(invalid("invalid or unsupported recovery record"));
        }
        Ok(())
    }
}

fn invalid(message: &'static str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, message)
}

fn journal_path(source: &Path) -> Result<PathBuf, SaveError> {
    let absolute = std::path::absolute(source)?;
    let entry = if fs::symlink_metadata(&absolute).is_ok_and(|metadata| metadata.is_file()) {
        fs::canonicalize(&absolute)?
    } else {
        resolved_entry(&absolute)?
    };
    let name = entry.file_name().ok_or(SaveError::Unsupported(
        "a recovery source needs a file name",
    ))?;
    #[cfg(windows)]
    let normalized = name.to_string_lossy().to_uppercase();
    #[cfg(windows)]
    let name = std::ffi::OsStr::new(&normalized);
    let key = hex(&Sha256::digest(name.as_encoded_bytes()));
    Ok(entry.with_file_name(format!(".hiewbie-recovery-{key}.json")))
}

/// Check for an interrupted save without reading its record or hashing the file.
pub fn recovery_pending(source: &Path) -> Result<bool, SaveError> {
    match fs::symlink_metadata(journal_path(source)?) {
        Ok(_) => Ok(true),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(false),
        Err(error) => save_io("looking for a recovery record", Err(error)),
    }
}

pub(super) fn require_new_record(path: &Path) -> Result<(), SaveError> {
    if recovery_pending(path)? {
        return Err(SaveError::Unsupported(
            "an interrupted save needs review. Use hiewbie --recovery FILE",
        ));
    }
    Ok(())
}

struct RecordLock(File);

impl RecordLock {
    fn acquire(file: File) -> io::Result<Self> {
        file.try_lock().map_err(|error| match error {
            std::fs::TryLockError::WouldBlock => {
                io::Error::new(io::ErrorKind::WouldBlock, "the save is still running")
            }
            std::fs::TryLockError::Error(error) => error,
        })?;
        Ok(Self(file))
    }
}

impl Drop for RecordLock {
    fn drop(&mut self) {
        // A concurrent fork can keep the open description alive until exec.
        // Release the lock before closing our handle so recovery can start now.
        let _ = self.0.unlock();
    }
}

pub(super) fn sync_directory(path: &Path) -> io::Result<()> {
    #[cfg(unix)]
    if let Some(parent) = path.parent() {
        File::open(parent)?.sync_all()?;
    }
    #[cfg(not(unix))]
    let _ = path;
    Ok(())
}

pub(super) fn check_entry(path: &Path, handle: &File) -> io::Result<()> {
    if !fs::symlink_metadata(path)?.is_file() {
        return Err(invalid("recovery requires a regular file entry"));
    }
    if Handle::from_file(handle.try_clone()?)? != Handle::from_file(open_regular(path)?)? {
        return Err(invalid("a recovery file entry changed"));
    }
    Ok(())
}

/// Owns the recovery-record lock across the original file replacement.
pub(super) struct PendingReplacement {
    journal: PathBuf,
    record_file: RecordLock,
    stage: PathBuf,
    staged_file: File,
}

impl PendingReplacement {
    pub(super) fn arm(
        temporary: tempfile::NamedTempFile,
        document: &Document<FileSource>,
        digest: [u8; 32],
        checkpoint: Option<&checkpoint::ActiveCheckpoint>,
    ) -> Result<Self, SaveError> {
        let source = document.source();
        let journal = journal_path(source.path())?;
        let parent = journal.parent().ok_or(SaveError::Unsupported(
            "a recovery record needs a directory",
        ))?;
        let stage = temporary.path().to_path_buf();
        let staged_name = stage
            .file_name()
            .and_then(|name| name.to_str())
            .ok_or(SaveError::Unsupported(
                "the generated recovery stage name is invalid",
            ))?
            .to_owned();
        let ranges = PatchPlan::new(document).ok().and_then(|plan| {
            (plan.ranges().len() <= MAX_RANGES).then(|| {
                plan.ranges()
                    .iter()
                    .map(|range| {
                        [
                            [range.original.offset.get(), range.original.len],
                            [range.current.offset.get(), range.current.len],
                        ]
                    })
                    .collect()
            })
        });
        let record = Record {
            version: VERSION,
            phase: Phase::DefaultStreamReady,
            journal_name: journal
                .file_name()
                .and_then(|name| name.to_str())
                .ok_or(SaveError::Unsupported(
                    "the generated recovery record name is invalid",
                ))?
                .to_owned(),
            source: Revision::capture(source)?,
            staged_name,
            staged_id: FileId::read(temporary.as_file())?,
            staged_len: document.len(),
            staged_digest: digest,
            ranges,
        };
        record.validate(&journal)?;
        let mut record_file = save_io(
            "creating a private recovery record",
            tempfile::NamedTempFile::new_in(parent),
        )?;
        super::save_metadata::clear_inherited_acl(record_file.as_file())?;
        serde_json::to_writer(&mut record_file, &record).map_err(io::Error::other)?;
        record_file.write_all(b"\n")?;
        #[cfg(windows)]
        let record_file = super::normalize_temporary_attributes(record_file)?;
        #[cfg(test)]
        save_io("syncing the recovery record", fail_at(Fault::RecordSync))?;
        save_io(
            "syncing the recovery record",
            record_file.as_file().sync_all(),
        )?;
        let lock_handle = save_io(
            "duplicating the recovery record handle",
            record_file.as_file().try_clone(),
        )?;
        let locked_record = save_io(
            "locking the recovery record",
            RecordLock::acquire(lock_handle),
        )?;
        save_io(
            "checking temporary file identity",
            check_temporary_identity(&temporary),
        )?;
        save_io(
            "checking recovery record identity",
            check_temporary_identity(&record_file),
        )?;
        save_io(
            "publishing the recovery record",
            if let Some(checkpoint) = checkpoint {
                (|| {
                    checkpoint.check_path(&journal)?;
                    fs::rename(record_file.path(), &journal)?;
                    let (_, mut old_name) = record_file.into_parts();
                    old_name.disable_cleanup(true);
                    Ok(())
                })()
            } else {
                record_file
                    .persist_noclobber(&journal)
                    .map(|_| ())
                    .map_err(|error| error.error)
            },
        )?;
        // Recovery now owns the staged entry, even if rename returns an error.
        let (staged_file, mut cleanup) = temporary.into_parts();
        cleanup.disable_cleanup(true);
        let sync = || -> io::Result<()> {
            #[cfg(test)]
            fail_at(Fault::DirectorySync)?;
            sync_directory(&journal)
        };
        save_io("syncing the recovery directory", sync())
            .map_err(|error| SaveError::RecoveryRetained(Box::new(error)))?;
        Ok(Self {
            journal,
            record_file: locked_record,
            stage,
            staged_file,
        })
    }

    pub(super) fn apply_metadata(
        &self,
        metadata: &ReplacementMetadata,
        sparse: bool,
    ) -> Result<(), SaveError> {
        save_io(
            "checking the staged recovery data before applying metadata",
            check_entry(&self.stage, &self.staged_file),
        )?;
        save_io(
            "checking the published recovery record before applying metadata",
            check_entry(&self.journal, &self.record_file.0),
        )?;
        #[cfg(test)]
        save_io(
            "applying replacement metadata",
            fail_at(Fault::MetadataApply),
        )?;
        metadata.apply(&self.staged_file, &self.stage, sparse)?;
        #[cfg(test)]
        save_io("syncing replacement metadata", fail_at(Fault::MetadataSync))?;
        save_io("syncing replacement metadata", self.staged_file.sync_all())
    }

    pub(super) fn replace(
        &self,
        source: &FileSource,
        rename: impl FnOnce(&File, &Path, &Path, &File, &SourceWatch) -> io::Result<()>,
    ) -> Result<(), SaveError> {
        let opened = source.regular()?.handle.as_file();
        // Watch first: the policy check below then covers every earlier change.
        let watch = save_io("locking the original file", SourceWatch::arm(opened))?;
        source.check_save_policy()?;
        save_io(
            "checking the staged recovery data",
            check_entry(&self.stage, &self.staged_file),
        )?;
        save_io(
            "checking the published recovery record",
            check_entry(&self.journal, &self.record_file.0),
        )?;
        #[cfg(test)]
        save_io("replacing the original file", fail_at(Fault::Replace))?;
        let result = rename(
            &self.staged_file,
            &self.stage,
            source.path(),
            opened,
            &watch,
        );
        if let Err(ref error) = result {
            let cause = error.get_ref();
            if matches!(
                cause.and_then(|cause| cause.downcast_ref::<SaveError>()),
                Some(SaveError::Canceled)
            ) {
                return Err(SaveError::Canceled);
            }
            if cause.is_some_and(|cause| cause.is::<PublishedOverChange>()) {
                return Err(SaveError::ReplacedButRefreshFailed(result.unwrap_err()));
            }
        }
        save_io("replacing the original file", result)
    }

    pub(super) fn discard(self) -> Result<(), SaveError> {
        save_io(
            "discarding the canceled save",
            (|| {
                check_entry(&self.stage, &self.staged_file)?;
                check_entry(&self.journal, &self.record_file.0)?;
                fs::remove_file(&self.journal)?;
                check_entry(&self.stage, &self.staged_file)?;
                fs::remove_file(&self.stage)?;
                sync_directory(&self.journal)
            })(),
        )
    }

    pub(super) fn finish(self, path: PathBuf) -> Result<FileSource, SaveError> {
        // A filesystem can settle metadata from rename while syncing the new
        // file or its parent. Capture the new source fingerprint after both.
        #[cfg(test)]
        fail_at(Fault::ReplacedSync).map_err(SaveError::ReplacedButRefreshFailed)?;
        self.staged_file
            .sync_all()
            .and_then(|()| sync_directory(&self.journal))
            .map_err(SaveError::ReplacedButRefreshFailed)?;
        #[cfg(test)]
        fail_at(Fault::Reopen).map_err(SaveError::ReplacedButRefreshFailed)?;
        let reopen = || -> io::Result<FileSource> {
            let reader = open_regular(&path)?;
            if FileId::read(&reader)? != FileId::read(&self.staged_file)? {
                return Err(invalid(
                    "the replacement path no longer names the staged file",
                ));
            }
            // Capture the document revision through a verified read-only
            // handle after the descriptor used for writing has been closed.
            drop(self.staged_file);
            FileSource::from_file(path, reader)
        };
        let verified = reopen().map_err(SaveError::ReplacedButRefreshFailed)?;
        #[cfg(test)]
        fail_at(Fault::Cleanup).map_err(SaveError::ReplacedButRecoveryCleanupFailed)?;
        check_entry(&self.journal, &self.record_file.0)
            .and_then(|()| fs::remove_file(&self.journal))
            // Without this sync, a power cut can restore the record of a
            // completed save.
            .and_then(|()| sync_directory(&self.journal))
            .map_err(SaveError::ReplacedButRecoveryCleanupFailed)?;
        Ok(verified)
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum RecoveryState {
    Prepared,
    Committed,
    SourceChanged,
    CheckpointReady,
    CheckpointSourceChanged,
    /// An in-place save stopped between its first and its last write.
    PartlyWritten,
}

/// What a changed range of an interrupted in-place save holds.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum RangeState {
    Original,
    New,
    /// Some bytes are the original ones and some the new ones.
    Mixed,
    /// Another program wrote a byte that is neither.
    Foreign,
}

/// A changed range, as the start and the end, and its state.
pub type ChangedRange = (u64, u64, RangeState);

/// What the file of an interrupted in-place save holds.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct InPlaceReport {
    /// `None` when the path names another file or one of another length.
    pub ranges: Option<Vec<ChangedRange>>,
    /// The metadata of the file is the recorded one, so nobody wrote to it.
    pub original_revision: bool,
}

enum RecoveryRecord {
    Complete(CompleteRecovery),
    Checkpoint(checkpoint::Checkpoint),
    InPlace(in_place::Record),
}

/// A checked interrupted-save record. The lock prevents recovery from racing
/// another hiewbie process that is still committing or clearing the record.
pub struct Recovery(RecoveryRecord);

struct CompleteRecovery {
    original: PathBuf,
    journal: PathBuf,
    record_file: RecordLock,
    /// Identities already moved to `volume.current`.
    record: Record,
    volume: Volume,
}

impl Recovery {
    pub fn open(source: &Path) -> Result<Self, SaveError> {
        let original = resolved_entry(&std::path::absolute(source)?)?;
        let journal = journal_path(&original)?;
        if !fs::symlink_metadata(&journal)?.is_file() {
            return Err(invalid("recovery record must be a regular file").into());
        }
        let mut record_file = save_io(
            "locking the recovery record",
            RecordLock::acquire(open_regular(&journal)?),
        )?;
        check_entry(&journal, &record_file.0)?;
        let mut magic = [0; checkpoint::MAGIC.len()];
        let prefix = record_file.0.read_exact(&mut magic);
        if let Err(error) = prefix
            && error.kind() != io::ErrorKind::UnexpectedEof
        {
            return Err(error.into());
        }
        record_file.0.seek(SeekFrom::Start(0))?;
        if magic == checkpoint::MAGIC {
            let record = checkpoint::Checkpoint::open(original, journal, record_file)?;
            return Ok(Self(RecoveryRecord::Checkpoint(record)));
        }
        if magic == in_place::MAGIC {
            let record = in_place::Record::open(original, journal, record_file)?;
            return Ok(Self(RecoveryRecord::InPlace(record)));
        }
        let record = CompleteRecovery::open(original, journal, record_file)?;
        Ok(Self(RecoveryRecord::Complete(record)))
    }

    pub const fn lengths(&self) -> (u64, u64) {
        match &self.0 {
            RecoveryRecord::Complete(record) => record.lengths(),
            RecoveryRecord::Checkpoint(record) => record.lengths(),
            RecoveryRecord::InPlace(record) => record.lengths(),
        }
    }

    pub fn state(&self) -> Result<RecoveryState, SaveError> {
        match &self.0 {
            RecoveryRecord::Complete(record) => record.state(),
            RecoveryRecord::Checkpoint(record) => record.state(),
            RecoveryRecord::InPlace(record) => record.state(),
        }
    }

    /// Publish verified bytes only to a new output entry.
    pub fn copy(&self, output: &Path) -> Result<RecoveryState, SaveError> {
        let output = resolved_entry(&std::path::absolute(output)?)?;
        match &self.0 {
            RecoveryRecord::Complete(record) => record.copy(&output),
            RecoveryRecord::Checkpoint(record) => record.copy(&output),
            RecoveryRecord::InPlace(record) => record.copy(&output),
        }
    }

    /// Clear a checked record at the user's explicit request. For a
    /// committed record this also removes what an interrupted fallback
    /// publication left beside the saved file. A reserved original whose path
    /// is empty must be restored first.
    pub fn clear(self) -> Result<RecoveryState, SaveError> {
        match self.0 {
            RecoveryRecord::Complete(record) => record.clear(),
            RecoveryRecord::Checkpoint(record) => record.clear(),
            RecoveryRecord::InPlace(record) => record.clear(),
        }
    }

    /// The original file that an interrupted fallback publication set aside,
    /// if its reservation is still there and matches the record.
    pub fn reserved_original(&self) -> Result<Option<ReservedOriginal>, SaveError> {
        match &self.0 {
            RecoveryRecord::Complete(record) => record.reserved_original(),
            RecoveryRecord::Checkpoint(_) | RecoveryRecord::InPlace(_) => Ok(None),
        }
    }

    /// The state of each changed range, if the save wrote into the file itself.
    pub fn in_place_report(&self) -> Result<Option<InPlaceReport>, SaveError> {
        match &self.0 {
            RecoveryRecord::Complete(_) | RecoveryRecord::Checkpoint(_) => Ok(None),
            RecoveryRecord::InPlace(record) => record.report().map(Some),
        }
    }

    /// Move the reserved original back to its empty path and remove the
    /// reservation, or put the original bytes back into a file that an
    /// in-place save changed. The record and the stage stay for copy or Clear.
    pub fn restore_original(&self) -> Result<(), SaveError> {
        match &self.0 {
            RecoveryRecord::Complete(record) => record.restore_original(),
            RecoveryRecord::Checkpoint(_) => Err(reservation::no_reserved_original().into()),
            RecoveryRecord::InPlace(record) => record.restore(),
        }
    }

    #[cfg(test)]
    fn completed(&self) -> &CompleteRecovery {
        let RecoveryRecord::Complete(record) = &self.0 else {
            panic!("expected a complete recovery record");
        };
        record
    }
}

impl CompleteRecovery {
    fn open(
        original: PathBuf,
        journal: PathBuf,
        mut record_file: RecordLock,
    ) -> Result<Self, SaveError> {
        let mut data = Vec::new();
        Read::by_ref(&mut record_file.0)
            .take(MAX_RECORD_BYTES + 1)
            .read_to_end(&mut data)?;
        if data.len() as u64 > MAX_RECORD_BYTES {
            return Err(invalid("recovery record exceeds its size limit").into());
        }
        let mut record: Record = serde_json::from_slice(&data).map_err(io::Error::other)?;
        record.validate(&journal)?;
        let volume = Volume::of(&record_file.0, record.staged_id)?;
        record.relocate(volume);
        Ok(Self {
            original,
            journal,
            record_file,
            record,
            volume,
        })
    }

    pub const fn lengths(&self) -> (u64, u64) {
        (self.record.source.fingerprint.len, self.record.staged_len)
    }

    pub fn state(&self) -> Result<RecoveryState, SaveError> {
        let (staged, mut payload) = self.payload()?;
        self.verify_payload(&mut payload, |_, _| Ok(()))?;
        self.reconciled_state(staged, &payload)
    }

    fn payload(&self) -> Result<(bool, FileSource), SaveError> {
        check_entry(&self.journal, &self.record_file.0)?;
        if let Ok(source) = FileSource::open(&self.original)
            && FileId::read(source.regular()?.handle.as_file())? == self.record.staged_id
        {
            check_entry(&self.original, source.regular()?.handle.as_file())?;
            return Ok((false, source));
        }
        let stage = self.journal.with_file_name(&self.record.staged_name);
        let source = save_io("opening the staged recovery data", FileSource::open(&stage))?;
        let file = source.regular()?.handle.as_file();
        check_entry(&stage, file)?;
        if FileId::read(file)? != self.record.staged_id {
            return Err(self.volume.mismatch("the staged recovery data").into());
        }
        Ok((true, source))
    }

    fn reconciled_state(
        &self,
        staged: bool,
        payload: &FileSource,
    ) -> Result<RecoveryState, SaveError> {
        payload.check_unchanged()?;
        if !staged {
            return Ok(RecoveryState::Committed);
        }
        if let Ok(source) = FileSource::open(&self.original)
            && self.record.source.matches(&source)?
        {
            return Ok(RecoveryState::Prepared);
        }
        Ok(RecoveryState::SourceChanged)
    }

    fn verify_payload(
        &self,
        payload: &mut FileSource,
        mut consume: impl FnMut(u64, &[u8]) -> Result<(), SaveError>,
    ) -> Result<(), SaveError> {
        if payload.len() != self.record.staged_len {
            return Err(invalid("recovery data length does not match the record").into());
        }
        let mut buffer = vec![0; MAX_READ_BYTES];
        let mut digest = Sha256::new();
        let mut offset = 0;
        while offset < payload.len() {
            let count = payload.read_at(FileOffset::new(offset), &mut buffer)?;
            if count == 0 {
                return Err(invalid("recovery data ended before its declared length").into());
            }
            let bytes = &buffer[..count];
            digest.update(bytes);
            consume(offset, bytes)?;
            offset += count as u64;
        }
        let actual: [u8; 32] = digest.finalize().into();
        if actual != self.record.staged_digest {
            return Err(invalid("recovery data does not match its recorded digest").into());
        }
        payload.check_unchanged()?;
        Ok(())
    }

    fn copy(&self, output: &Path) -> Result<RecoveryState, SaveError> {
        let (staged, mut payload) = self.payload()?;
        let (mut temporary, sparse) = open_recovery_output(
            output,
            &[&self.original, &self.journal],
            super::save::source_is_sparse(&payload.regular()?.handle.as_file().metadata()?),
            payload.len(),
        )?;
        self.verify_payload(&mut payload, |offset, bytes| {
            super::save::write_chunk(temporary.as_file_mut(), sparse, offset, bytes)
        })?;
        publish_recovery_output(temporary, output, sparse, payload.len(), || {
            self.reconciled_state(staged, &payload)
        })
    }

    fn reservation(&self) -> Result<Option<reservation::Reservation>, SaveError> {
        check_entry(&self.journal, &self.record_file.0)?;
        save_io(
            "checking the reservation of the interrupted save",
            reservation::find(&self.original, &self.record),
        )
    }

    fn reserved_original(&self) -> Result<Option<ReservedOriginal>, SaveError> {
        let Some(reservation) = self.reservation()? else {
            return Ok(None);
        };
        Ok(reservation.original(&self.original)?)
    }

    fn restore_original(&self) -> Result<(), SaveError> {
        let reservation = self
            .reservation()?
            .ok_or_else(reservation::no_reserved_original)?;
        Ok(reservation.restore(&self.original)?)
    }

    /// Clear a checked record at the user's explicit request.
    pub fn clear(self) -> Result<RecoveryState, SaveError> {
        let (staged, mut payload) = self.payload()?;
        self.verify_payload(&mut payload, |_, _| Ok(()))?;
        self.remove(staged, &payload)
    }

    /// Remove the record and what the save left beside the file.
    fn remove(self, staged: bool, payload: &FileSource) -> Result<RecoveryState, SaveError> {
        let state = self.reconciled_state(staged, payload)?;
        let reservation = self.reservation()?;
        let saved = payload.regular()?.handle.as_file();
        let stage = self.journal.with_file_name(&self.record.staged_name);
        if staged {
            check_entry(&stage, saved)?;
            if let Some(reservation) = &reservation
                && reservation.holds_only_original()
                && let Some(original) = reservation.original(&self.original)?
                && original.place == OriginalPlace::Reserved
            {
                return Err(io::Error::new(
                    io::ErrorKind::Unsupported,
                    format!(
                        "the original file is still in {} and its path is empty. Move it back with --restore-original before clearing",
                        original.path.display()
                    ),
                )
                .into());
            }
            // The stage link in the reservation goes with the stage. An
            // original that another file displaced stays for inspection.
            if let Some(reservation) = reservation {
                let keep_original = reservation.holds_only_original();
                reservation.remove(keep_original)?;
            }
            // Remove the record first: a record without its stage could
            // neither be verified nor cleared.
            fs::remove_file(&self.journal)?;
            fs::remove_file(stage)?;
        } else {
            // The save was published. Finish its cleanup as a completed save
            // would, and keep the record until nothing else remains. The
            // fallback keeps the stage name as a second link to the saved
            // file until it removes its reservation. An exchange can leave
            // the previous file under that name, which stays for inspection.
            match fs::symlink_metadata(&stage) {
                Ok(_) => match check_entry(&stage, saved) {
                    Ok(()) => fs::remove_file(&stage)?,
                    Err(error) if reservation.is_some() => {
                        return Err(io::Error::new(
                            error.kind(),
                            format!(
                                "{} is not the saved file ({error}). Inspect it before clearing",
                                stage.display()
                            ),
                        )
                        .into());
                    }
                    Err(_) => {}
                },
                Err(error) if error.kind() == io::ErrorKind::NotFound => {}
                Err(error) => return Err(error.into()),
            }
            if let Some(reservation) = reservation {
                reservation.remove(false)?;
            }
            fs::remove_file(&self.journal)?;
        }
        sync_directory(&self.journal)?;
        Ok(state)
    }
}

fn open_recovery_output(
    output: &Path,
    reserved: &[&Path],
    sparse: bool,
    len: u64,
) -> Result<(tempfile::NamedTempFile, bool), SaveError> {
    if reserved.contains(&output) {
        return Err(SaveError::Unsupported(
            "choose a separate recovery output path",
        ));
    }
    match fs::symlink_metadata(output) {
        Ok(_) => return Err(SaveError::Unsupported("the recovery output already exists")),
        Err(error) if error.kind() == io::ErrorKind::NotFound => {}
        Err(error) => return Err(error.into()),
    }
    let parent = output.parent().ok_or(SaveError::Unsupported(
        "a recovery output needs a directory",
    ))?;
    let temporary = tempfile::NamedTempFile::new_in(parent)?;
    super::save_metadata::clear_inherited_acl(temporary.as_file())?;
    if sparse && !super::save::supports_sparse(temporary.as_file())? {
        return Err(SaveError::SparseUnavailable { dense_bytes: len });
    }
    Ok((temporary, sparse))
}

fn publish_recovery_output<T>(
    temporary: tempfile::NamedTempFile,
    output: &Path,
    sparse: bool,
    len: u64,
    before_publish: impl FnOnce() -> Result<T, SaveError>,
) -> Result<T, SaveError> {
    super::save::finish_staged_length(temporary.as_file(), sparse, len)?;
    #[cfg(windows)]
    let temporary = super::normalize_temporary_attributes(temporary)?;
    temporary.as_file().sync_all()?;
    check_temporary_identity(&temporary)?;
    let state = before_publish()?;
    let persisted = save_io(
        "publishing the recovery copy without replacement",
        temporary
            .persist_noclobber(output)
            .map_err(|error| error.error),
    )?;
    // The copy's contents are synced; its new entry needs the directory sync.
    sync_directory(output).map_err(SaveError::CopyPublishedButRefreshFailed)?;
    FileSource::from_file(output.to_owned(), persisted)
        .map(|_| state)
        .map_err(SaveError::CopyPublishedButRefreshFailed)
}

#[cfg(test)]
mod tests;
