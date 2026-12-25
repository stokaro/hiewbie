//! The edit of an unfinished save, for review and for another attempt.

use super::{
    CompleteRecovery, FileId, FileSource, Fingerprint, Recovery, RecoveryRecord, RecoveryState,
    Revision, SaveError, check_entry, invalid, journal_path, sync_directory,
};
use crate::file::open_regular;
use hiewbie_core::{
    ByteSource, FileOffset, LiteralReplacement, MAX_EDIT_BYTES, MAX_PENDING_BYTES, MAX_READ_BYTES,
    patch::MAX_PATCH_RANGES,
};
use std::{
    fs, io,
    path::{Path, PathBuf},
};

/// A changed range as `[start, length]` in the original and in the edited file.
pub(super) type Range = [[u64; 2]; 2];

/// Without recorded ranges, both files are compared up to this length.
const MAX_COMPARED_BYTES: u64 = 256 * 1024 * 1024;

/// How the file relates to an edit that a save left behind.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum UnfinishedState {
    /// The file is as it was before the save.
    Ready,
    /// The save stopped while it wrote into the file.
    PartlyWritten,
    /// The save reached the file, and only its cleanup is missing.
    Saved,
    /// Another program changed the file after the edit.
    SourceChanged,
}

/// An edit that an interrupted or refused save left beside its file.
#[derive(Debug)]
pub struct UnfinishedEdit {
    pub state: UnfinishedState,
    /// The edit against the original bytes. `None` when it exceeds the limits
    /// of one pending edit, or does not belong to the file any more.
    pub edits: Option<Vec<LiteralReplacement>>,
    /// The bytes before the edit, where the file no longer has all of them.
    pub originals: Vec<(u64, Vec<u8>)>,
}

impl UnfinishedEdit {
    const fn without_edits(state: UnfinishedState) -> Self {
        Self {
            state,
            edits: None,
            originals: Vec::new(),
        }
    }
}

/// The files that hold an unfinished save of `source`, the record first.
pub fn unfinished_files(source: &Path) -> Result<Vec<PathBuf>, SaveError> {
    let journal = journal_path(source)?;
    let mut files = Vec::new();
    if fs::symlink_metadata(&journal).is_ok() {
        files.push(journal);
    }
    if let Ok(recovery) = Recovery::open(source) {
        files.extend(
            recovery
                .stage()
                .filter(|path| fs::symlink_metadata(path).is_ok()),
        );
    }
    Ok(files)
}

/// Rename a record that cannot be read, so that it does not stop the next
/// save. It can hold the only copy of the original bytes, so it is kept.
pub fn set_record_aside(source: &Path) -> Result<PathBuf, SaveError> {
    let journal = journal_path(source)?;
    if !fs::symlink_metadata(&journal)?.is_file() {
        return Err(invalid("recovery record must be a regular file").into());
    }
    let aside = tempfile::Builder::new()
        .prefix(".hiewbie-unreadable-")
        .suffix(".json")
        .rand_bytes(super::STAGE_RANDOM_BYTES)
        .make_in(
            journal
                .parent()
                .ok_or_else(|| invalid("a recovery record needs a directory"))?,
            |path| {
                // A hard link never replaces an entry of that name.
                fs::hard_link(&journal, path).or_else(|error| {
                    if error.kind() == io::ErrorKind::AlreadyExists || path.exists() {
                        Err(error)
                    } else {
                        fs::rename(&journal, path)
                    }
                })
            },
        )?
        .into_temp_path()
        .keep()
        .map_err(|error| error.error)?;
    match fs::remove_file(&journal) {
        Err(error) if error.kind() != io::ErrorKind::NotFound => return Err(error.into()),
        _ => {}
    }
    sync_directory(&journal)?;
    Ok(aside)
}

/// Pieces that one pending edit accepts, or `None` above its limits.
fn pieces(changes: Vec<(u64, u64, Vec<u8>)>) -> Option<Vec<LiteralReplacement>> {
    let mut total = 0;
    let mut result = Vec::with_capacity(changes.len());
    for (offset, removed, bytes) in changes {
        total += bytes.len();
        if total > MAX_PENDING_BYTES {
            return None;
        }
        let mut push = |offset, removed, bytes: &[u8]| {
            result.push(LiteralReplacement {
                offset: FileOffset::new(offset),
                removed,
                bytes: bytes.to_vec(),
            });
        };
        if bytes.len() <= MAX_EDIT_BYTES {
            push(offset, removed, &bytes);
        } else if removed == bytes.len() as u64 {
            for (index, piece) in bytes.chunks(MAX_EDIT_BYTES).enumerate() {
                let start = offset + (index * MAX_EDIT_BYTES) as u64;
                push(start, piece.len() as u64, piece);
            }
        } else {
            return None;
        }
    }
    Some(result)
}

fn read_exact(source: &mut FileSource, offset: u64, out: &mut [u8]) -> io::Result<()> {
    let mut at = 0;
    for chunk in out.chunks_mut(MAX_READ_BYTES) {
        if source.read_at(FileOffset::new(offset + at), chunk)? != chunk.len() {
            return Err(invalid("the file ended before the recorded range"));
        }
        at += chunk.len() as u64;
    }
    Ok(())
}

/// Whether `length` bytes at both offsets are the same.
fn same_bytes(
    (first, first_offset): (&mut FileSource, u64),
    (second, second_offset): (&mut FileSource, u64),
    length: u64,
) -> io::Result<bool> {
    let mut left = vec![0; MAX_READ_BYTES];
    let mut right = vec![0; MAX_READ_BYTES];
    let mut at = 0;
    while at < length {
        let count = (length - at).min(MAX_READ_BYTES as u64) as usize;
        read_exact(first, first_offset + at, &mut left[..count])?;
        read_exact(second, second_offset + at, &mut right[..count])?;
        if left[..count] != right[..count] {
            return Ok(false);
        }
        at += count as u64;
    }
    Ok(true)
}

/// The ranges in which two files differ. Files of different lengths differ in
/// one range between their common start and their common end.
fn compare(original: &mut FileSource, edited: &mut FileSource) -> io::Result<Option<Vec<Range>>> {
    let lengths = [original.len(), edited.len()];
    if lengths[0].max(lengths[1]) > MAX_COMPARED_BYTES {
        return Ok(None);
    }
    let mut left = vec![0; MAX_READ_BYTES];
    let mut right = vec![0; MAX_READ_BYTES];
    let common = lengths[0].min(lengths[1]);
    let same_length = lengths[0] == lengths[1];
    let mut ranges: Vec<Range> = Vec::new();
    let mut offset = 0;
    'scan: while offset < common {
        let count = (common - offset).min(MAX_READ_BYTES as u64) as usize;
        read_exact(original, offset, &mut left[..count])?;
        read_exact(edited, offset, &mut right[..count])?;
        for index in (0..count).filter(|&index| left[index] != right[index]) {
            let at = offset + index as u64;
            if !same_length {
                offset = at;
                break 'scan;
            }
            if let Some([[start, length], edited]) = ranges.last_mut()
                && *start + *length == at
            {
                *length += 1;
                edited[1] += 1;
            } else if ranges.len() == MAX_PATCH_RANGES {
                return Ok(None);
            } else {
                ranges.push([[at, 1]; 2]);
            }
        }
        offset += count as u64;
    }
    if same_length {
        return Ok(Some(ranges));
    }
    let start = offset;
    let mut tail = 0;
    while tail < common - start {
        let count = (common - start - tail).min(MAX_READ_BYTES as u64) as usize;
        let taken = tail + count as u64;
        read_exact(original, lengths[0] - taken, &mut left[..count])?;
        read_exact(edited, lengths[1] - taken, &mut right[..count])?;
        let same = left[..count]
            .iter()
            .rev()
            .zip(right[..count].iter().rev())
            .take_while(|(old, new)| old == new)
            .count();
        tail += same as u64;
        if same != count {
            break;
        }
    }
    Ok(Some(vec![[
        [start, lengths[0] - start - tail],
        [start, lengths[1] - start - tail],
    ]]))
}

/// How far the opened file still is the recorded revision.
#[derive(Clone, Copy, Eq, PartialEq)]
enum Match {
    Exact,
    /// Only the change time moved on, as after an exchange that was taken
    /// back. The unchanged bytes have to be compared before the edit is used.
    Moved,
    Other,
}

impl Revision {
    fn compare(&self, source: &FileSource) -> io::Result<Match> {
        if self.matches(source)? {
            return Ok(Match::Exact);
        }
        let file = source.regular()?.handle.as_file();
        let current = Fingerprint::read(&file.metadata()?)?;
        Ok(
            if self.id == FileId::read(file)? && self.fingerprint.matches_relinked(&current, 0) {
                Match::Moved
            } else {
                Match::Other
            },
        )
    }
}

impl CompleteRecovery {
    fn stage_path(&self) -> PathBuf {
        self.journal.with_file_name(&self.record.staged_name)
    }

    fn changed_ranges(
        &self,
        original: &mut FileSource,
        edited: &mut FileSource,
    ) -> io::Result<Option<Vec<Range>>> {
        match &self.record.ranges {
            Some(ranges) => Ok(Some(ranges.clone())),
            None => compare(original, edited),
        }
    }

    fn review(&self) -> Result<UnfinishedEdit, SaveError> {
        let (staged, mut edited) = self.payload()?;
        if !staged {
            return Ok(UnfinishedEdit::without_edits(UnfinishedState::Saved));
        }
        let mut original = FileSource::open(&self.original)?;
        if self.record.source.compare(&original)? == Match::Other {
            return Ok(UnfinishedEdit::without_edits(
                UnfinishedState::SourceChanged,
            ));
        }
        if edited.len() != self.record.staged_len {
            return Err(invalid("recovery data length does not match the record").into());
        }
        let mut edits = UnfinishedEdit::without_edits(UnfinishedState::Ready);
        let Some(ranges) = self.changed_ranges(&mut original, &mut edited)? else {
            return Ok(edits);
        };
        let total = ranges
            .iter()
            .fold(0_u64, |total, range| total.saturating_add(range[1][1]));
        if total > MAX_PENDING_BYTES as u64 {
            return Ok(edits);
        }
        let mut changes = Vec::with_capacity(ranges.len());
        for [[offset, removed], [start, length]] in ranges {
            let mut bytes = vec![0; length as usize];
            read_exact(&mut edited, start, &mut bytes)?;
            changes.push((offset, removed, bytes));
        }
        edits.edits = pieces(changes);
        Ok(edits)
    }

    /// Check the complete edited file, and every byte outside the edit when
    /// the metadata alone cannot prove that the original is the same.
    fn verify(&self) -> Result<(), SaveError> {
        let (staged, mut edited) = self.payload()?;
        self.verify_payload(&mut edited, |_, _| Ok(()))?;
        let mut original = FileSource::open(&self.original)?;
        if staged && self.record.source.compare(&original)? == Match::Moved {
            let ranges = self
                .changed_ranges(&mut original, &mut edited)?
                .unwrap_or_default();
            let end = [[original.len(), 0], [edited.len(), 0]];
            let mut from = [0, 0];
            for [[start, removed], [target, inserted]] in ranges.into_iter().chain([end]) {
                let gap = start.checked_sub(from[0]);
                if gap != target.checked_sub(from[1])
                    || !same_bytes(
                        (&mut original, from[0]),
                        (&mut edited, from[1]),
                        gap.ok_or_else(|| invalid("invalid recovery ranges"))?,
                    )?
                {
                    return Err(SaveError::Unsupported(
                        "another program changed the file after this edit",
                    ));
                }
                from = [start + removed, target + inserted];
            }
        }
        Ok(())
    }

    fn erase(self) -> Result<(), SaveError> {
        match self.payload() {
            Ok((staged, edited)) => self.remove(staged, &edited).map(drop),
            // The edited copy is gone, or its name belongs to another file
            // now. The record alone is of no use.
            Err(_) => {
                check_entry(&self.journal, &self.record_file.0)?;
                fs::remove_file(&self.journal)?;
                sync_directory(&self.journal)?;
                Ok(())
            }
        }
    }
}

impl Recovery {
    /// The temporary file of the save, which can be missing.
    fn stage(&self) -> impl Iterator<Item = PathBuf> {
        match &self.0 {
            RecoveryRecord::Complete(record) => Some(record.stage_path()),
            RecoveryRecord::Checkpoint(record) => Some(record.stage_path()),
            RecoveryRecord::InPlace(_) => None,
        }
        .into_iter()
    }

    /// Read what the edit changed. This does not check the complete edited
    /// file; see [`Self::verify_edit`].
    pub fn review(&self) -> Result<UnfinishedEdit, SaveError> {
        match &self.0 {
            RecoveryRecord::Complete(record) => record.review(),
            RecoveryRecord::Checkpoint(record) => Ok(match record.changes()? {
                None => UnfinishedEdit::without_edits(UnfinishedState::SourceChanged),
                Some(changes) => UnfinishedEdit {
                    edits: changes.and_then(pieces),
                    ..UnfinishedEdit::without_edits(UnfinishedState::Ready)
                },
            }),
            RecoveryRecord::InPlace(record) => {
                let state = match record.state()? {
                    RecoveryState::Prepared => UnfinishedState::Ready,
                    RecoveryState::Committed => UnfinishedState::Saved,
                    RecoveryState::PartlyWritten => UnfinishedState::PartlyWritten,
                    _ => UnfinishedState::SourceChanged,
                };
                let mut edit = UnfinishedEdit::without_edits(state);
                if matches!(
                    state,
                    UnfinishedState::Ready | UnfinishedState::PartlyWritten
                ) {
                    edit.edits = pieces(record.changes());
                    edit.originals = record.originals();
                }
                Ok(edit)
            }
        }
    }

    /// Check everything that [`Self::review`] took from the record's word.
    pub fn verify_edit(&self) -> Result<(), SaveError> {
        match &self.0 {
            RecoveryRecord::Complete(record) => record.verify(),
            // Both are read as a whole, with their digest, in `review`.
            RecoveryRecord::Checkpoint(_) | RecoveryRecord::InPlace(_) => Ok(()),
        }
    }

    /// Remove the record and the edited copy without reading them. Files that
    /// do not belong to this save stay.
    pub fn erase(self) -> Result<(), SaveError> {
        match self.0 {
            RecoveryRecord::Complete(record) => record.erase(),
            RecoveryRecord::Checkpoint(record) => record.erase(),
            RecoveryRecord::InPlace(record) => record.clear().map(drop),
        }
    }
}

/// Whether `path` is missing or is the file that `id` names.
pub(super) fn remove_stage(path: &Path, id: FileId) -> io::Result<bool> {
    match open_regular(path) {
        Ok(file) => {
            check_entry(path, &file)?;
            if FileId::read(&file)? != id {
                return Ok(false);
            }
            fs::remove_file(path)?;
            Ok(true)
        }
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(true),
        Err(error) => Err(error),
    }
}

#[cfg(test)]
mod tests;
