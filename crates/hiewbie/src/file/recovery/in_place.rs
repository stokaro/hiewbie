//! A save that overwrites only the changed bytes of a large file.
//!
//! The record holds the original and the intended bytes of every changed
//! range. It is synced before the first write, so an interrupted save can be
//! taken back or completed in a copy.

use super::checkpoint::{self, ActiveCheckpoint};
use super::{
    CHECKPOINT_PREFIX, ChangedRange, FileId, InPlaceReport, RangeState, RecordLock, RecoveryState,
    Revision, STAGE_RANDOM_BYTES, Volume, check_entry, invalid, journal_path, sync_directory,
};
use crate::file::{
    FileSource, Fingerprint, Publication, SaveError, open_regular, save, save_io,
    save_metadata::clear_inherited_acl,
};
use hiewbie_core::{
    ByteSource, Document, DocumentRevision, FileOffset, MAX_READ_BYTES,
    patch::{MAX_PATCH_RANGES, PatchPlan},
};
use same_file::Handle;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    fs::{self, File, Metadata},
    io::{self, Read, Seek, SeekFrom, Write},
    path::{Path, PathBuf},
    time::SystemTime,
};

#[cfg(test)]
use crate::file::save_faults::{Fault, fail_at};

#[cfg(test)]
mod tests;

pub(super) const MAGIC: [u8; 8] = *b"HIEWIP01";
/// Smaller files are replaced. Their complete copy costs little, and the path
/// never names a partly written file.
pub(in crate::file) const MIN_FILE_BYTES: u64 = 32 * 1024 * 1024;
/// Both images of the changed bytes are kept in memory and in the record.
const MAX_CHANGED_BYTES: u64 = 4 * 1024 * 1024;
const MAX_HEADER: usize = 4 * 1024 * 1024;
const PREFIX_LEN: usize = MAGIC.len() + 4;
const DIGEST_LEN: usize = 32;
const MAX_RECORD: u64 = (PREFIX_LEN + MAX_HEADER + DIGEST_LEN) as u64 + 2 * MAX_CHANGED_BYTES;

#[derive(Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Header {
    journal_name: String,
    /// The record is beside the file, so its volume is the file's volume.
    record_id: FileId,
    source: Revision,
    /// The start and length of each changed range.
    ranges: Vec<[u64; 2]>,
}

impl Header {
    fn verify(&self, journal: &Path) -> io::Result<u64> {
        if journal.file_name() != Some(std::ffi::OsStr::new(&self.journal_name))
            || self.ranges.len() > MAX_PATCH_RANGES
        {
            return Err(invalid("invalid in-place save identity or range count"));
        }
        let mut end = 0;
        let mut bytes = 0_u64;
        for &[start, len] in &self.ranges {
            if start < end || len == 0 {
                return Err(invalid("invalid in-place save range"));
            }
            end = start
                .checked_add(len)
                .filter(|&end| end <= self.source.fingerprint.len)
                .ok_or_else(|| invalid("in-place save range exceeds the file"))?;
            bytes += len;
            if bytes > MAX_CHANGED_BYTES {
                return Err(invalid("in-place save record exceeds its byte limit"));
            }
        }
        Ok(bytes)
    }
}

struct Change {
    offset: u64,
    original: Vec<u8>,
    intended: Vec<u8>,
}

fn read_exact_at(file: &mut File, offset: u64, out: &mut [u8]) -> io::Result<()> {
    file.seek(SeekFrom::Start(offset))?;
    file.read_exact(out)
}

fn write_all_at(file: &mut File, offset: u64, bytes: &[u8]) -> io::Result<()> {
    file.seek(SeekFrom::Start(offset))?;
    file.write_all(bytes)
}

/// Open the file for writing without following a path that was replaced.
fn open_writer(path: &Path) -> io::Result<File> {
    let mut options = File::options();
    options.read(true).write(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.custom_flags(libc::O_NONBLOCK | libc::O_NOFOLLOW);
    }
    options.open(path)
}

/// Whether the file system leaves a file alone that is only opened for writing.
///
/// A stacked file system such as overlayfs then copies the file from a lower
/// layer, with a new creation and change time. The editor would take the copy
/// for the work of another program and refuse every later save of the edits.
/// FUSE has file systems of both kinds, so only known ones are in the list.
#[cfg(target_os = "linux")]
fn survives_opening(file: &File) -> bool {
    // From linux/magic.h and the headers of ZFS and bcachefs.
    const EXT: u32 = 0xef53;
    const XFS: u32 = 0x5846_5342;
    const BTRFS: u32 = 0x9123_683e;
    const F2FS: u32 = 0xf2f5_2010;
    const ZFS: u32 = 0x2fc1_2fc1;
    const BCACHEFS: u32 = 0xca45_1a4e;
    const TMPFS: u32 = 0x0102_1994;
    const MSDOS: u32 = 0x4d44;
    const EXFAT: u32 = 0x2011_bab0;
    const NTFS3: u32 = 0x7366_746e;
    const NFS: u32 = 0x6969;
    const CIFS: u32 = 0xff53_4d42;
    const SMB2: u32 = 0xfe53_4d42;

    rustix::fs::fstatfs(file).is_ok_and(|system| {
        // The type is signed on some machines and has 32 bits on others.
        matches!(
            system.f_type as u32,
            EXT | XFS
                | BTRFS
                | F2FS
                | ZFS
                | BCACHEFS
                | TMPFS
                | MSDOS
                | EXFAT
                | NTFS3
                | NFS
                | CIFS
                | SMB2
        )
    })
}

#[cfg(not(target_os = "linux"))]
const fn survives_opening(_: &File) -> bool {
    true
}

/// Writing clears these on the file, while a replacement keeps or refuses them.
fn loses_metadata(file: &File, metadata: &Metadata) -> io::Result<bool> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        if metadata.mode() & 0o6000 != 0 {
            return Ok(true);
        }
    }
    #[cfg(target_os = "macos")]
    {
        use std::os::macos::fs::MetadataExt;
        // Opening such a file for writing is enough to decompress it.
        if metadata.st_flags() & libc::UF_COMPRESSED != 0 {
            return Ok(true);
        }
    }
    #[cfg(target_os = "linux")]
    {
        use rustix::{fs::fgetxattr, io::Errno};
        for name in ["security.capability", "security.ima", "security.evm"] {
            match fgetxattr(file, name, &mut [0_u8; 1][..]) {
                Ok(_) | Err(Errno::RANGE) => return Ok(true),
                Err(Errno::NODATA | Errno::OPNOTSUPP) => {}
                Err(error) => return Err(error.into()),
            }
        }
    }
    let _ = (file, metadata);
    Ok(false)
}

/// Whether a new file cannot stand for this one: it has several names, or the
/// user cannot make a file with its owner and group.
fn must_stay(source: &FileSource, metadata: &Metadata) -> io::Result<bool> {
    #[cfg(unix)]
    {
        use rustix::process::{getegid, geteuid, getgroups};
        use std::os::unix::fs::MetadataExt;
        let user = geteuid();
        if metadata.uid() != user.as_raw() {
            return Ok(true);
        }
        // Where a new file gets its group from, and whether the user can change it.
        let group = metadata.gid();
        let parent = source
            .path()
            .parent()
            .filter(|path| !path.as_os_str().is_empty());
        let directory = fs::metadata(parent.unwrap_or(Path::new(".")))?;
        let inherits = !cfg!(target_os = "linux") || directory.mode() & 0o2000 != 0;
        if !(inherits && group == directory.gid())
            && !user.is_root()
            && group != getegid().as_raw()
            && !getgroups()?.iter().any(|known| known.as_raw() == group)
        {
            return Ok(true);
        }
    }
    let _ = metadata;
    Ok(source.link_count()? != 1)
}

/// Whether an edit that keeps the length can be written into this file.
pub(in crate::file) fn accepts(source: &FileSource, metadata: &Metadata) -> bool {
    writer(source, metadata).is_ok_and(|writer| writer.is_some())
}

fn writer(source: &FileSource, metadata: &Metadata) -> Result<Option<File>, SaveError> {
    let opened = &source.regular()?.handle;
    let reader = opened.as_file();
    if !survives_opening(reader) || loses_metadata(reader, metadata)? {
        return Ok(None);
    }
    let Ok(writer) = open_writer(source.path()) else {
        return Ok(None);
    };
    Ok((Handle::from_file(writer.try_clone()?)? == *opened).then_some(writer))
}

enum State {
    Planned,
    Written {
        record: tempfile::NamedTempFile,
        changes: Vec<Change>,
    },
    Sealed {
        record: ActiveCheckpoint,
        changes: Vec<Change>,
    },
}

/// An in-place save from its plan to the verified file.
pub(in crate::file) struct Job {
    revision: DocumentRevision,
    path: PathBuf,
    journal: PathBuf,
    writer: File,
    opening_modified: SystemTime,
    ranges: Vec<[u64; 2]>,
    changed: u64,
    state: State,
}

impl Job {
    /// `None` means that the save has to replace the complete file: it is small
    /// and a new file can stand for it, its length changes, too many bytes
    /// change, the file system can copy it when it is opened for writing, or
    /// the host does not let this file be written, as Linux and Windows do for
    /// a running program.
    pub(in crate::file) fn begin(
        document: &Document<FileSource>,
        metadata: &Metadata,
        opening_modified: SystemTime,
    ) -> Result<Option<Self>, SaveError> {
        let source = document.source();
        if document.has_structural_edits()
            || source.len() < MIN_FILE_BYTES && !must_stay(source, metadata)?
        {
            return Ok(None);
        }
        let Ok(plan) = PatchPlan::new(document) else {
            return Ok(None);
        };
        let mut changed = 0_u64;
        let mut ranges = Vec::with_capacity(plan.ranges().len());
        for range in plan.ranges() {
            if range.original != range.current {
                return Ok(None);
            }
            changed = changed.saturating_add(range.original.len);
            ranges.push([range.original.offset.get(), range.original.len]);
        }
        if changed > MAX_CHANGED_BYTES {
            return Ok(None);
        }
        let Some(writer) = writer(source, metadata)? else {
            return Ok(None);
        };
        Ok(Some(Self {
            revision: document.revision()?,
            path: source.path().to_path_buf(),
            journal: journal_path(source.path())?,
            writer,
            opening_modified,
            ranges,
            changed,
            state: State::Planned,
        }))
    }

    pub(in crate::file) const fn progress(&self) -> (u64, u64) {
        match self.state {
            State::Planned => (0, self.changed),
            State::Written { .. } | State::Sealed { .. } => (self.changed, self.changed),
        }
    }

    pub(in crate::file) const fn needs_sync(&self) -> bool {
        matches!(self.state, State::Written { .. })
    }

    pub(in crate::file) const fn is_sealed(&self) -> bool {
        matches!(self.state, State::Sealed { .. })
    }

    fn validate(&self, document: &Document<FileSource>) -> Result<(), SaveError> {
        if !self.revision.matches(document) {
            return Err(SaveError::Unsupported(
                "the document changed during save staging. Restart the save.",
            ));
        }
        Ok(())
    }

    /// Read both images of the changed ranges and write the record.
    pub(in crate::file) fn stage(
        &mut self,
        document: &mut Document<FileSource>,
    ) -> Result<(), SaveError> {
        self.validate(document)?;
        if !matches!(self.state, State::Planned) {
            return Ok(());
        }
        let mut changes = Vec::with_capacity(self.ranges.len());
        for &[offset, len] in &self.ranges {
            let mut original = vec![0; len as usize];
            save_io(
                "reading the original bytes",
                read_exact_at(&mut self.writer, offset, &mut original),
            )?;
            let mut intended = vec![0; len as usize];
            let mut at = offset;
            for chunk in intended.chunks_mut(MAX_READ_BYTES) {
                if document.read_at(FileOffset::new(at), chunk)? != chunk.len() {
                    return Err(invalid("could not read the full pending edit range").into());
                }
                at += chunk.len() as u64;
            }
            changes.push(Change {
                offset,
                original,
                intended,
            });
        }
        // The bytes read above belong to the revision that the editor opened.
        document.source().check_write_policy()?;
        let record = self.write_record(document.source(), &changes)?;
        self.state = State::Written { record, changes };
        Ok(())
    }

    fn write_record(
        &self,
        source: &FileSource,
        changes: &[Change],
    ) -> Result<tempfile::NamedTempFile, SaveError> {
        let directory = self
            .journal
            .parent()
            .ok_or_else(|| invalid("missing recovery record directory"))?;
        let mut record = save_io(
            "creating the recovery record",
            tempfile::Builder::new()
                .prefix(CHECKPOINT_PREFIX)
                .rand_bytes(STAGE_RANDOM_BYTES)
                .tempfile_in(directory),
        )?;
        clear_inherited_acl(record.as_file())?;
        let header = Header {
            journal_name: self
                .journal
                .file_name()
                .and_then(|name| name.to_str())
                .ok_or_else(|| invalid("invalid generated recovery file name"))?
                .to_owned(),
            record_id: FileId::read(record.as_file())?,
            source: Revision::capture(source)?,
            ranges: self.ranges.clone(),
        };
        header.verify(&self.journal)?;
        let mut data = MAGIC.to_vec();
        data.extend_from_slice(&[0; 4]);
        serde_json::to_writer(&mut data, &header).map_err(io::Error::other)?;
        let length = data.len() - PREFIX_LEN;
        if length > MAX_HEADER {
            return Err(invalid("in-place save header exceeds its byte limit").into());
        }
        data[MAGIC.len()..PREFIX_LEN].copy_from_slice(&(length as u32).to_le_bytes());
        for change in changes {
            data.extend_from_slice(&change.original);
            data.extend_from_slice(&change.intended);
        }
        let digest = Sha256::digest(&data);
        data.extend_from_slice(&digest);
        save_io("writing the recovery record", record.write_all(&data))?;
        Ok(record)
    }

    /// Sync and publish the record. The file is still untouched.
    pub(in crate::file) fn seal(
        &mut self,
        document: &Document<FileSource>,
    ) -> Result<(), SaveError> {
        self.validate(document)?;
        let State::Written { record, changes } = std::mem::replace(&mut self.state, State::Planned)
        else {
            return Err(SaveError::Unsupported("no complete save record to sync"));
        };
        let record = checkpoint::publish_record(record, &self.journal, document.source())?;
        self.state = State::Sealed { record, changes };
        Ok(())
    }

    /// Overwrite the changed ranges, sync them and read them back. An error
    /// after the first write keeps the record for review.
    pub(in crate::file) fn commit(
        self,
        document: &Document<FileSource>,
        publication: &Publication,
        published: impl FnOnce(),
    ) -> Result<FileSource, SaveError> {
        self.validate(document)?;
        let Self {
            path,
            mut writer,
            opening_modified,
            state,
            ..
        } = self;
        let State::Sealed {
            mut record,
            changes,
        } = state
        else {
            return Err(SaveError::Unsupported("the recovery record was not sealed"));
        };
        // Other handles of this program and others then fail on Windows.
        #[cfg(windows)]
        match writer.try_lock() {
            Ok(()) => {}
            Err(fs::TryLockError::WouldBlock) => {
                return Err(io::Error::new(
                    io::ErrorKind::WouldBlock,
                    "another program holds a lock on the original file",
                )
                .into());
            }
            Err(fs::TryLockError::Error(error)) => return Err(error.into()),
        }
        document.source().check_write_policy()?;
        record.check()?;
        for change in &changes {
            if !holds(&mut writer, change.offset, &change.original)? {
                return Err(SaveError::Unsupported(
                    "the original bytes changed on disk; reopen the file",
                ));
            }
        }
        publication.begin_write().map_err(|error| {
            if publication.check_canceled().is_err() {
                SaveError::Canceled
            } else {
                error.into()
            }
        })?;
        record.retain();
        save_io(
            "writing the changed bytes",
            write_changes(&mut writer, &changes, |change| &change.intended),
        )
        .map_err(|error| SaveError::RecoveryRetained(Box::new(error)))?;
        publication.mark_published();
        published();
        let reopen = || -> io::Result<FileSource> {
            #[cfg(test)]
            fail_at(Fault::Reopen)?;
            let written = Handle::from_file(writer.try_clone()?)?;
            // Windows can settle the modification time when the writer closes.
            #[cfg(windows)]
            writer.unlock()?;
            drop(writer);
            let reader = open_regular(&path)?;
            if Handle::from_file(reader.try_clone()?)? != written {
                return Err(invalid("the path no longer names the saved file"));
            }
            drop(written);
            FileSource::from_file(path, reader)
        };
        let mut saved = reopen().map_err(SaveError::ReplacedButRefreshFailed)?;
        saved.regular_mut()?.restore_modified = Some(opening_modified);
        #[cfg(test)]
        fail_at(Fault::Cleanup).map_err(SaveError::ReplacedButRecoveryCleanupFailed)?;
        record
            .remove()
            .map_err(SaveError::ReplacedButRecoveryCleanupFailed)?;
        Ok(saved)
    }
}

fn holds(file: &mut File, offset: u64, expected: &[u8]) -> io::Result<bool> {
    let mut actual = vec![0; expected.len()];
    read_exact_at(file, offset, &mut actual)?;
    Ok(actual == expected)
}

/// Write one image of every range, sync, and read it back.
fn write_changes(
    file: &mut File,
    changes: &[Change],
    image: impl Fn(&Change) -> &[u8],
) -> io::Result<()> {
    for (index, change) in changes.iter().enumerate() {
        #[cfg(test)]
        if index == 1 {
            fail_at(Fault::InPlaceWrite)?;
        }
        #[cfg(not(test))]
        let _ = index;
        write_all_at(file, change.offset, image(change))?;
    }
    #[cfg(test)]
    fail_at(Fault::InPlaceSync)?;
    file.sync_all()?;
    for change in changes {
        if !holds(file, change.offset, image(change))? {
            return Err(invalid("the written bytes do not read back"));
        }
    }
    Ok(())
}

/// The record of an interrupted in-place save.
pub(super) struct Record {
    original: PathBuf,
    journal: PathBuf,
    lock: RecordLock,
    /// Identities already moved to the record's current volume.
    header: Header,
    volume: Volume,
    changes: Vec<Change>,
}

impl Record {
    pub(super) fn open(
        original: PathBuf,
        journal: PathBuf,
        mut lock: RecordLock,
    ) -> Result<Self, SaveError> {
        let mut data = Vec::new();
        Read::by_ref(&mut lock.0)
            .take(MAX_RECORD + 1)
            .read_to_end(&mut data)?;
        if data.len() as u64 > MAX_RECORD || data.len() < PREFIX_LEN + DIGEST_LEN {
            return Err(invalid("in-place save record has an invalid length").into());
        }
        let (body, digest) = data.split_at(data.len() - DIGEST_LEN);
        if !body.starts_with(&MAGIC) || Sha256::digest(body)[..] != *digest {
            return Err(invalid("in-place save record does not match its digest").into());
        }
        let mut length = [0; 4];
        length.copy_from_slice(&body[MAGIC.len()..PREFIX_LEN]);
        let length = u32::from_le_bytes(length) as usize;
        let payload = &body[PREFIX_LEN..];
        if length > MAX_HEADER || length > payload.len() {
            return Err(invalid("in-place save header exceeds its byte limit").into());
        }
        let (encoded, mut payload) = payload.split_at(length);
        let mut header: Header = serde_json::from_slice(encoded).map_err(io::Error::other)?;
        let changed = header.verify(&journal)?;
        if payload.len() as u64 != 2 * changed {
            return Err(invalid("in-place save record length does not match its header").into());
        }
        let mut changes = Vec::with_capacity(header.ranges.len());
        for &[offset, len] in &header.ranges {
            let (original, rest) = payload.split_at(len as usize);
            let (intended, rest) = rest.split_at(len as usize);
            payload = rest;
            changes.push(Change {
                offset,
                original: original.to_vec(),
                intended: intended.to_vec(),
            });
        }
        // The digest covers the stored header, not these moved identities.
        let volume = Volume::of(&lock.0, header.record_id)?;
        header.record_id = volume.file(header.record_id);
        volume.revision(&mut header.source);
        if FileId::read(&lock.0)? != header.record_id {
            return Err(volume.mismatch("the in-place save record").into());
        }
        Ok(Self {
            original,
            journal,
            lock,
            header,
            volume,
            changes,
        })
    }

    pub(super) const fn lengths(&self) -> (u64, u64) {
        let len = self.header.source.fingerprint.len;
        (len, len)
    }

    /// The recorded file, if the path still names it with the same length.
    fn is_target(&self, file: &File) -> io::Result<bool> {
        Ok(FileId::read(file)? == self.header.source.id
            && file.metadata()?.len() == self.header.source.fingerprint.len)
    }

    /// What each changed range holds.
    fn ranges(&self, file: &mut File) -> io::Result<Vec<ChangedRange>> {
        let mut ranges = Vec::with_capacity(self.changes.len());
        for change in &self.changes {
            let mut actual = vec![0; change.original.len()];
            read_exact_at(file, change.offset, &mut actual)?;
            let known = actual
                .iter()
                .zip(change.original.iter().zip(&change.intended))
                .all(|(byte, (old, new))| byte == old || byte == new);
            let state = if actual == change.intended {
                RangeState::New
            } else if actual == change.original {
                RangeState::Original
            } else if known {
                RangeState::Mixed
            } else {
                RangeState::Foreign
            };
            let end = change.offset + change.original.len() as u64;
            ranges.push((change.offset, end, state));
        }
        Ok(ranges)
    }

    /// The changes as offset, removed length and new bytes.
    pub(super) fn changes(&self) -> Vec<(u64, u64, Vec<u8>)> {
        self.changes
            .iter()
            .map(|change| {
                let length = change.original.len() as u64;
                (change.offset, length, change.intended.clone())
            })
            .collect()
    }

    pub(super) fn originals(&self) -> Vec<(u64, Vec<u8>)> {
        self.changes
            .iter()
            .map(|change| (change.offset, change.original.clone()))
            .collect()
    }

    /// Every byte of a changed range has to be the original or the intended
    /// one. Another program wrote anything else.
    fn placed(&self, file: &mut File) -> io::Result<RecoveryState> {
        let ranges = self.ranges(file)?;
        let all = |wanted| ranges.iter().all(|&(_, _, state)| state == wanted);
        Ok(
            if ranges
                .iter()
                .any(|&(_, _, state)| state == RangeState::Foreign)
            {
                RecoveryState::SourceChanged
            } else if all(RangeState::New) {
                RecoveryState::Committed
            } else if all(RangeState::Original) {
                RecoveryState::Prepared
            } else {
                RecoveryState::PartlyWritten
            },
        )
    }

    pub(super) fn report(&self) -> Result<InPlaceReport, SaveError> {
        check_entry(&self.journal, &self.lock.0)?;
        let missing = InPlaceReport {
            ranges: None,
            original_revision: false,
        };
        let Ok(mut file) = open_regular(&self.original) else {
            return Ok(missing);
        };
        if !self.is_target(&file)? {
            return Ok(missing);
        }
        let current = Fingerprint::read(&file.metadata()?)?;
        Ok(InPlaceReport {
            ranges: Some(self.ranges(&mut file)?),
            original_revision: current == self.header.source.fingerprint,
        })
    }

    pub(super) fn state(&self) -> Result<RecoveryState, SaveError> {
        check_entry(&self.journal, &self.lock.0)?;
        let Ok(mut file) = open_regular(&self.original) else {
            return Ok(RecoveryState::SourceChanged);
        };
        if !self.is_target(&file)? {
            return Ok(RecoveryState::SourceChanged);
        }
        Ok(self.placed(&mut file)?)
    }

    /// Write the complete file with the intended bytes to a new entry.
    pub(super) fn copy(&self, output: &Path) -> Result<RecoveryState, SaveError> {
        let state = self.state()?;
        if state == RecoveryState::SourceChanged {
            return Err(SaveError::Unsupported(
                "the source revision changed; the record cannot reconstruct the complete file",
            ));
        }
        let mut source = FileSource::open(&self.original)?;
        let len = source.len();
        let (mut temporary, sparse) = super::open_recovery_output(
            output,
            &[&self.original, &self.journal],
            save::source_is_sparse(&source.regular()?.handle.as_file().metadata()?),
            len,
        )?;
        let mut buffer = vec![0; MAX_READ_BYTES];
        let mut offset = 0;
        while offset < len {
            let count = source.read_at(FileOffset::new(offset), &mut buffer)?;
            if count == 0 {
                return Err(invalid("the original file ended during recovery").into());
            }
            save::write_chunk(temporary.as_file_mut(), sparse, offset, &buffer[..count])?;
            offset += count as u64;
        }
        for change in &self.changes {
            save::write_chunk(
                temporary.as_file_mut(),
                false,
                change.offset,
                &change.intended,
            )?;
        }
        super::publish_recovery_output(temporary, output, sparse, len, || {
            source.check_unchanged()?;
            check_entry(&self.journal, &self.lock.0)?;
            Ok(state)
        })
    }

    /// Put the original bytes back. The record stays for a copy or Clear.
    pub(super) fn restore(&self) -> Result<(), SaveError> {
        check_entry(&self.journal, &self.lock.0)?;
        let mut file = save_io("opening the file for writing", open_writer(&self.original))?;
        if !self.is_target(&file)? {
            return Err(self
                .volume
                .mismatch("the file of the interrupted save")
                .into());
        }
        if self.placed(&mut file)? == RecoveryState::SourceChanged {
            return Err(SaveError::Unsupported(
                "another program changed the bytes of the interrupted save",
            ));
        }
        save_io(
            "writing the original bytes back",
            write_changes(&mut file, &self.changes, |change| &change.original),
        )
    }

    pub(super) fn clear(self) -> Result<RecoveryState, SaveError> {
        let state = self.state()?;
        if state == RecoveryState::PartlyWritten {
            return Err(SaveError::Unsupported(
                "the save stopped inside the file. Put the original bytes back with --restore-original before clearing",
            ));
        }
        check_entry(&self.journal, &self.lock.0)?;
        fs::remove_file(&self.journal)?;
        sync_directory(&self.journal)?;
        Ok(state)
    }
}
