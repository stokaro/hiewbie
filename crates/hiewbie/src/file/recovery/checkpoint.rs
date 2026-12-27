//! A bounded splice checkpoint sealed before copying the complete save image.

use super::{
    CHECKPOINT_PREFIX, FileId, RecordLock, RecoveryState, Revision, STAGE_PREFIX,
    STAGE_RANDOM_BYTES, Volume, check_entry, invalid, journal_path, sync_directory,
};
use crate::file::{
    FileSource, SaveError, check_temporary_identity, save, save_metadata::clear_inherited_acl,
};
use hiewbie_core::{
    ByteSource, Document, FileOffset, MAX_PENDING_BYTES, MAX_READ_BYTES,
    patch::{MAX_PATCH_RANGES, PatchPlan},
};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    fs,
    io::{self, Read, Seek, SeekFrom},
    path::{Path, PathBuf},
};

pub(super) const MAGIC: [u8; 8] = *b"HIEWCP01";
const MAX_HEADER: usize = 8 * 1024 * 1024;
const DIGEST_LEN: u64 = 32;
type Splice = [[u64; 2]; 2];
/// The offset in the original, the removed length and the new bytes.
type Change = (u64, u64, Vec<u8>);

#[derive(Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Header {
    journal_name: String,
    source: Revision,
    stage_name: String,
    stage_id: FileId,
    target_len: u64,
    ranges: Vec<Splice>,
}

impl Header {
    fn verify(&self, journal: &Path) -> io::Result<u64> {
        if journal.file_name() != Some(std::ffi::OsStr::new(&self.journal_name))
            || !self
                .stage_name
                .strip_prefix(STAGE_PREFIX)
                .is_some_and(|suffix| {
                    suffix.len() == STAGE_RANDOM_BYTES
                        && suffix.bytes().all(|byte| byte.is_ascii_alphanumeric())
                })
            || self.ranges.len() > MAX_PATCH_RANGES
        {
            return Err(invalid("invalid edit checkpoint identity or range count"));
        }
        let mut ends = [0_u64; 2];
        let limits = [self.source.fingerprint.len, self.target_len];
        let mut bytes = 0_u64;
        for &[[source, removed], [target, inserted]] in &self.ranges {
            if source.checked_sub(ends[0]) != target.checked_sub(ends[1]) || source < ends[0] {
                return Err(invalid("invalid unchanged gap in the edit checkpoint"));
            }
            ends = [
                source
                    .checked_add(removed)
                    .filter(|&n| n <= limits[0])
                    .ok_or_else(|| invalid("edit checkpoint range exceeds the original file"))?,
                target
                    .checked_add(inserted)
                    .filter(|&n| n <= limits[1])
                    .ok_or_else(|| invalid("edit checkpoint range exceeds the edited file"))?,
            ];
            bytes = bytes
                .checked_add(inserted)
                .ok_or_else(|| invalid("edit checkpoint length overflow"))?;
        }
        if limits[0] - ends[0] != limits[1] - ends[1] {
            return Err(invalid("invalid unchanged tail in the edit checkpoint"));
        }
        Ok(bytes)
    }
}

pub(in crate::file) struct Writer {
    journal: PathBuf,
    temporary: tempfile::NamedTempFile,
    prefix: Vec<u8>,
    prefix_written: usize,
    ranges: Vec<Splice>,
    range: usize,
    within_range: u64,
    written: u64,
    total: u64,
    digest: Sha256,
    sparse: bool,
}

impl Writer {
    pub(in crate::file) fn begin(
        document: &Document<FileSource>,
        stage: &tempfile::NamedTempFile,
        sparse: bool,
        reviewed: bool,
    ) -> Result<Self, SaveError> {
        let journal = journal_path(document.source().path())?;
        let directory = journal
            .parent()
            .ok_or_else(|| invalid("missing checkpoint directory"))?;
        let name = |path: &Path| -> io::Result<String> {
            path.file_name()
                .and_then(|s| s.to_str())
                .map(str::to_owned)
                .ok_or_else(|| invalid("invalid generated recovery file name"))
        };
        // A reviewed partial output can differ from every ordinary document
        // read. Use the complete reviewed image for crash recovery too.
        let plan = if reviewed {
            None
        } else {
            PatchPlan::new(document).ok()
        };
        let ranges = plan.map_or_else(
            || vec![[[0, document.source().len()], [0, document.len()]]],
            |plan| {
                plan.ranges()
                    .iter()
                    .map(|range| {
                        [
                            [range.original.offset.get(), range.original.len],
                            [range.current.offset.get(), range.current.len],
                        ]
                    })
                    .collect()
            },
        );
        let header = Header {
            journal_name: name(&journal)?,
            source: Revision::capture(document.source())?,
            stage_name: name(stage.path())?,
            stage_id: FileId::read(stage.as_file())?,
            target_len: document.len(),
            ranges,
        };
        let total = header.verify(&journal)?;
        let mut prefix = MAGIC.to_vec();
        prefix.extend_from_slice(&[0; 4]);
        serde_json::to_writer(&mut prefix, &header).map_err(io::Error::other)?;
        let length = prefix.len() - MAGIC.len() - 4;
        if length > MAX_HEADER {
            return Err(invalid("edit checkpoint header exceeds its byte limit").into());
        }
        prefix[MAGIC.len()..MAGIC.len() + 4].copy_from_slice(&(length as u32).to_le_bytes());
        (prefix.len() as u64)
            .checked_add(total)
            .and_then(|len| len.checked_add(DIGEST_LEN))
            .ok_or_else(|| invalid("edit checkpoint file length overflow"))?;
        // A stop before publication leaves this scratch file and the partial
        // stage. Neither is a recovery record; the prefix identifies them.
        let temporary = tempfile::Builder::new()
            .prefix(CHECKPOINT_PREFIX)
            .rand_bytes(STAGE_RANDOM_BYTES)
            .tempfile_in(directory)?;
        clear_inherited_acl(temporary.as_file())?;
        if sparse && !save::supports_sparse(temporary.as_file())? {
            return Err(SaveError::SparseUnavailable {
                dense_bytes: document.len().saturating_add(total),
            });
        }
        Ok(Self {
            journal,
            temporary,
            prefix,
            prefix_written: 0,
            ranges: header.ranges,
            range: 0,
            within_range: 0,
            written: 0,
            total,
            digest: Sha256::new(),
            sparse,
        })
    }

    pub(in crate::file) const fn progress(&self) -> (u64, u64) {
        (
            self.prefix_written as u64 + self.written,
            self.prefix.len() as u64 + self.total,
        )
    }

    pub(in crate::file) const fn is_written(&self) -> bool {
        self.prefix_written == self.prefix.len() && self.written == self.total
    }

    /// Write at most one buffer of header and replacement data.
    pub(in crate::file) fn step(
        &mut self,
        document: &mut Document<FileSource>,
        review: Option<&hiewbie_core::SpillReview>,
        buffer: &mut [u8],
    ) -> Result<(), SaveError> {
        let header_count = (self.prefix.len() - self.prefix_written).min(buffer.len());
        let old = self.prefix_written;
        let header = &self.prefix[old..old + header_count];
        if !header.is_empty() {
            save::write_chunk(self.temporary.as_file_mut(), false, old as u64, header)?;
            self.digest.update(header);
            self.prefix_written += header_count;
        }
        let mut budget = buffer.len() - header_count;
        while let Some([_, [offset, len]]) = self.ranges.get(self.range).copied() {
            if self.within_range == len {
                self.range += 1;
                self.within_range = 0;
                continue;
            }
            if budget == 0 {
                return Ok(());
            }
            let count = (len - self.within_range).min(budget as u64) as usize;
            let bytes = &mut buffer[..count];
            if save::read_output(
                document,
                review,
                FileOffset::new(offset + self.within_range),
                bytes,
            )? != count
            {
                return Err(invalid("could not read the full pending edit range").into());
            }
            save::write_chunk(
                self.temporary.as_file_mut(),
                self.sparse,
                self.prefix.len() as u64 + self.written,
                bytes,
            )?;
            self.digest.update(bytes);
            self.within_range += count as u64;
            self.written += count as u64;
            budget -= count;
        }
        Ok(())
    }

    pub(in crate::file) fn seal(self, source: &FileSource) -> Result<ActiveCheckpoint, SaveError> {
        if !self.is_written() {
            return Err(invalid("edit checkpoint is incomplete").into());
        }
        let Self {
            journal,
            mut temporary,
            prefix,
            total,
            digest,
            ..
        } = self;
        save::write_chunk(
            temporary.as_file_mut(),
            false,
            prefix.len() as u64 + total,
            &digest.finalize(),
        )?;
        publish_record(temporary, &journal, source)
    }
}

/// Sync a complete record, lock it and give it the name that recovery reads.
pub(super) fn publish_record(
    temporary: tempfile::NamedTempFile,
    journal: &Path,
    source: &FileSource,
) -> Result<ActiveCheckpoint, SaveError> {
    source.check_write_policy()?;
    #[cfg(windows)]
    let temporary = crate::file::normalize_temporary_attributes(temporary)?;
    #[cfg(test)]
    crate::file::save_faults::fail_at(crate::file::save_faults::Fault::CheckpointSync)?;
    temporary.as_file().sync_all()?;
    check_temporary_identity(&temporary)?;
    let lock = RecordLock::acquire(temporary.as_file().try_clone()?)?;
    #[cfg(test)]
    crate::file::save_faults::fail_at(crate::file::save_faults::Fault::CheckpointPublish)?;
    temporary
        .persist_noclobber(journal)
        .map_err(|err| err.error)?;
    let active = ActiveCheckpoint {
        journal: journal.to_path_buf(),
        lock,
        retained: false,
    };
    sync_directory(&active.journal)?;
    Ok(active)
}

pub(in crate::file) struct ActiveCheckpoint {
    journal: PathBuf,
    lock: RecordLock,
    /// The save has started to change the file, so the record must stay.
    retained: bool,
}

impl ActiveCheckpoint {
    pub(super) fn check(&self) -> io::Result<()> {
        check_entry(&self.journal, &self.lock.0)
    }

    pub(super) const fn retain(&mut self) {
        self.retained = true;
    }

    /// Remove the record of a completed save.
    pub(super) fn remove(mut self) -> io::Result<()> {
        self.retained = true;
        self.check()?;
        fs::remove_file(&self.journal)?;
        sync_directory(&self.journal)
    }

    pub(super) fn check_path(&self, path: &Path) -> io::Result<()> {
        if self.journal != path {
            return Err(invalid("the checkpoint belongs to a different path"));
        }
        check_entry(path, &self.lock.0)
    }
}

impl Drop for ActiveCheckpoint {
    fn drop(&mut self) {
        if !self.retained && self.check().is_ok() && fs::remove_file(&self.journal).is_ok() {
            let _ = sync_directory(&self.journal);
        }
    }
}

pub(super) struct Checkpoint {
    journal: PathBuf,
    original: PathBuf,
    lock: RecordLock,
    /// Identities already moved to `volume.current`.
    header: Header,
    volume: Volume,
    payload_start: u64,
    needs_original: bool,
    digest: Sha256,
}

enum Span<'a> {
    Original { source: u64, target: u64, len: u64 },
    Edit { target: u64, bytes: &'a [u8] },
}

impl Checkpoint {
    pub(super) fn open(
        original: PathBuf,
        journal: PathBuf,
        mut lock: RecordLock,
    ) -> Result<Self, SaveError> {
        let mut magic = [0; MAGIC.len()];
        lock.0.read_exact(&mut magic)?;
        if magic != MAGIC {
            return Err(invalid("unsupported edit checkpoint header").into());
        }
        let mut length_bytes = [0; 4];
        lock.0.read_exact(&mut length_bytes)?;
        let length = u32::from_le_bytes(length_bytes) as usize;
        if length > MAX_HEADER {
            return Err(invalid("edit checkpoint header exceeds its byte limit").into());
        }
        let mut encoded = vec![0; length];
        lock.0.read_exact(&mut encoded)?;
        let mut header: Header = serde_json::from_slice(&encoded).map_err(io::Error::other)?;
        let stored_bytes = header.verify(&journal)?;
        // The digest covers the stored header, not these moved identities.
        let volume = Volume::of(&lock.0, header.stage_id)?;
        header.stage_id = volume.file(header.stage_id);
        volume.revision(&mut header.source);
        let payload_start = (MAGIC.len() + length_bytes.len() + length) as u64;
        let expected_len = payload_start
            .checked_add(stored_bytes)
            .and_then(|size| size.checked_add(DIGEST_LEN))
            .ok_or_else(|| invalid("edit checkpoint file length overflow"))?;
        if lock.0.metadata()?.len() != expected_len {
            return Err(invalid("edit checkpoint file length does not match its header").into());
        }
        let mut digest = Sha256::new_with_prefix(magic);
        digest.update(length_bytes);
        digest.update(encoded);
        let needs_original = stored_bytes != header.target_len;
        Ok(Self {
            journal,
            original,
            lock,
            header,
            volume,
            payload_start,
            needs_original,
            digest,
        })
    }

    pub(super) const fn lengths(&self) -> (u64, u64) {
        (self.header.source.fingerprint.len, self.header.target_len)
    }

    fn original(&self) -> Result<Option<FileSource>, SaveError> {
        match FileSource::open(&self.original) {
            Ok(source) if self.header.source.matches(&source)? => Ok(Some(source)),
            _ => Ok(None),
        }
    }

    fn visit(
        &self,
        mut consume: impl FnMut(Span<'_>) -> Result<(), SaveError>,
    ) -> Result<(), SaveError> {
        check_entry(&self.journal, &self.lock.0)?;
        let mut reader = &self.lock.0;
        reader.seek(SeekFrom::Start(self.payload_start))?;
        let mut digest = self.digest.clone();
        let mut buf = vec![0; MAX_READ_BYTES];
        let [mut source, mut target] = [0, 0];
        for &[[start, removed], [edited, inserted]] in &self.header.ranges {
            consume(Span::Original {
                source,
                target,
                len: start - source,
            })?;
            let mut at = 0;
            while at < inserted {
                let count = (inserted - at).min(MAX_READ_BYTES as u64) as usize;
                let bytes = &mut buf[..count];
                reader.read_exact(bytes)?;
                digest.update(&*bytes);
                consume(Span::Edit {
                    target: edited + at,
                    bytes,
                })?;
                at += count as u64;
            }
            source = start + removed;
            target = edited + inserted;
        }
        consume(Span::Original {
            source,
            target,
            len: self.header.target_len - target,
        })?;
        let mut expected = [0; DIGEST_LEN as usize];
        reader.read_exact(&mut expected)?;
        let actual: [u8; DIGEST_LEN as usize] = digest.finalize().into();
        if actual != expected || reader.read(&mut buf[..1])? != 0 {
            return Err(invalid("edit checkpoint digest or length does not match").into());
        }
        check_entry(&self.journal, &self.lock.0)?;
        Ok(())
    }

    pub(super) fn state(&self) -> Result<RecoveryState, SaveError> {
        self.visit(|_| Ok(()))?;
        Ok(if !self.needs_original || self.original()?.is_some() {
            RecoveryState::CheckpointReady
        } else {
            RecoveryState::CheckpointSourceChanged
        })
    }

    pub(super) fn copy(&self, output: &Path) -> Result<RecoveryState, SaveError> {
        let mut original = if self.needs_original {
            Some(self.original()?.ok_or(SaveError::Unsupported(
                "the source revision changed; the checkpoint cannot reconstruct the complete file",
            ))?)
        } else {
            None
        };
        let sparse_source = match &original {
            Some(source) => source.regular()?.handle.as_file(),
            None => &self.lock.0,
        };
        let stage = self.stage_path();
        let (mut temporary, sparse) = super::open_recovery_output(
            output,
            &[&self.original, &self.journal, &stage],
            save::source_is_sparse(&sparse_source.metadata()?),
            self.header.target_len,
        )?;
        let mut buffer = vec![0; MAX_READ_BYTES];
        self.visit(|span| match span {
            Span::Original {
                source,
                target,
                len,
            } => {
                if len == 0 {
                    return Ok(());
                }
                let original = original.as_mut().ok_or_else(|| {
                    invalid("edit checkpoint is missing part of the logical output")
                })?;
                let mut at = 0;
                while at < len {
                    let count = (len - at).min(MAX_READ_BYTES as u64) as usize;
                    let bytes = &mut buffer[..count];
                    if original.read_at(FileOffset::new(source + at), bytes)? != count {
                        return Err(
                            invalid("the original range ended during checkpoint recovery").into(),
                        );
                    }
                    save::write_chunk(temporary.as_file_mut(), sparse, target + at, bytes)?;
                    at += count as u64;
                }
                Ok(())
            }
            Span::Edit { target, bytes } => {
                save::write_chunk(temporary.as_file_mut(), sparse, target, bytes)
            }
        })?;
        super::publish_recovery_output(temporary, output, sparse, self.header.target_len, || {
            if let Some(ref original) = original {
                original.check_unchanged()?;
                #[cfg(windows)]
                {
                    let regular = original.regular()?;
                    crate::file::verify_windows_change_time(
                        regular.handle.as_file(),
                        regular.change_time,
                    )?;
                }
            }
            check_entry(&self.journal, &self.lock.0)?;
            Ok(RecoveryState::CheckpointReady)
        })
    }

    pub(super) fn stage_path(&self) -> PathBuf {
        self.journal.with_file_name(&self.header.stage_name)
    }

    /// The changes as offset, removed length and new bytes. The outer `None`
    /// means that the original changed, the inner one that they exceed the
    /// limit of a pending edit.
    pub(super) fn changes(&self) -> Result<Option<Option<Vec<Change>>>, SaveError> {
        if self.original()?.is_none() {
            return Ok(None);
        }
        let total = self
            .header
            .ranges
            .iter()
            .fold(0_u64, |total, range| total.saturating_add(range[1][1]));
        if total > MAX_PENDING_BYTES as u64 {
            return Ok(Some(None));
        }
        let mut changes = self
            .header
            .ranges
            .iter()
            .map(|&[[offset, removed], [_, inserted]]| {
                (offset, removed, Vec::with_capacity(inserted as usize))
            })
            .collect::<Vec<_>>();
        let ranges = &self.header.ranges;
        self.visit(|span| {
            if let Span::Edit { target, bytes } = span {
                let index = ranges.partition_point(|range| range[1][0] <= target) - 1;
                changes[index].2.extend_from_slice(bytes);
            }
            Ok(())
        })?;
        Ok(Some(Some(changes)))
    }

    pub(super) fn erase(self) -> Result<(), SaveError> {
        super::unfinished::remove_stage(&self.stage_path(), self.header.stage_id)?;
        self.remove_record()
    }

    pub(super) fn clear(self) -> Result<RecoveryState, SaveError> {
        let state = self.state()?;
        if !super::unfinished::remove_stage(&self.stage_path(), self.header.stage_id)? {
            return Err(self.volume.mismatch("the interrupted staging file").into());
        }
        self.remove_record()?;
        Ok(state)
    }

    fn remove_record(&self) -> Result<(), SaveError> {
        check_entry(&self.journal, &self.lock.0)?;
        fs::remove_file(&self.journal)?;
        sync_directory(&self.journal)?;
        Ok(())
    }
}
