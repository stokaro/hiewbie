//! The values from before saved edits on disk, for Undo after a restart
//! (`save_edit_undo`). One private file belongs to one path. It counts only while
//! the edited file has the length and the bytes of the last save.

use super::pending::storage::{open_private, private_file};
use super::{FileSource, hex, invalid, sync_directory};
use hiewbie_core::{
    ByteSource, Document, Error, FileOffset, MAX_ORIGINAL_BYTES, MAX_ORIGINAL_RANGES,
    MAX_READ_BYTES, SavedEdits, SavedOriginals,
};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    fs,
    io::{self, Read, Write},
    path::{Path, PathBuf},
};

const FORMAT: u32 = 2;
/// The file before a save and the file after it.
const MAX_STATES: usize = 2;
/// The previous values and the first ones.
const KINDS: usize = 2;
/// A checksum, the length of the header and the header.
const MAX_HEADER: usize = MAX_STATES * KINDS * MAX_ORIGINAL_RANGES * 48 + 1024;
const MAX_FILE: usize = 36 + MAX_HEADER + MAX_STATES * KINDS * MAX_ORIGINAL_BYTES;
/// The records of all files together. The oldest ones go first.
const MAX_FOLDER: u64 = 256 * 1024 * 1024;
const DAMAGED: &str = "The stored bytes from before the saved edits are damaged";

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Header {
    version: u32,
    key: String,
    states: Vec<State>,
}

/// One state of the edited file that the older values belong to.
#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct State {
    length: u64,
    /// SHA-256 of the bytes that the edited file has at the previous ranges.
    saved: [u8; 32],
    /// Start and length. The values follow the header, first of these ranges and
    /// then of the next ones.
    previous: Vec<(u64, u64)>,
    first: Vec<(u64, u64)>,
}

/// The store for one edited file.
pub struct OriginalsStore {
    directory: PathBuf,
    path: PathBuf,
    key: String,
}

impl OriginalsStore {
    /// Nothing is created before the first save.
    #[must_use]
    pub fn new(directory: PathBuf, source: &FileSource) -> Self {
        let key = hex(&Sha256::digest(
            source.path().as_os_str().as_encoded_bytes(),
        ));
        Self {
            path: directory.join(format!("{key}.undo")),
            directory,
            key,
        }
    }

    #[must_use]
    pub fn path(&self) -> &Path {
        &self.path
    }

    /// The older values of the file as it is now. A file that another program
    /// changed at these bytes, or in its length, has none.
    pub fn load(&self, document: &mut Document<FileSource>) -> io::Result<SavedEdits> {
        let mut bytes = Vec::new();
        match fs::symlink_metadata(&self.path) {
            Err(error) if error.kind() == io::ErrorKind::NotFound => {
                return Ok(SavedEdits::default());
            }
            Err(error) => return Err(error),
            Ok(_) => open_private(&self.path)?
                .take(MAX_FILE as u64 + 1)
                .read_to_end(&mut bytes)?,
        };
        let states = self.parse(&bytes).ok_or_else(|| invalid(DAMAGED))?;
        for (state, edits) in states.into_iter().rev() {
            if state.length == document.source().len()
                && digest(&edits.previous, |at, out| {
                    document.read_source_at(at, out).map(|_| ())
                })? == state.saved
            {
                return Ok(edits);
            }
        }
        Ok(SavedEdits::default())
    }

    fn parse(&self, bytes: &[u8]) -> Option<Vec<(State, SavedEdits)>> {
        let (sum, rest) = bytes.split_first_chunk::<32>()?;
        if bytes.len() > MAX_FILE || Sha256::digest(rest)[..] != sum[..] {
            return None;
        }
        let (size, rest) = rest.split_first_chunk::<4>()?;
        let size = usize::try_from(u32::from_le_bytes(*size)).ok()?;
        let (header, mut body) = rest.split_at_checked(size)?;
        let header: Header = serde_json::from_slice(header).ok()?;
        if header.version != FORMAT || header.key != self.key || header.states.len() > MAX_STATES {
            return None;
        }
        let mut states = Vec::new();
        for state in header.states {
            let mut values = |ranges: &[(u64, u64)]| {
                let mut kept = SavedOriginals::default();
                for &(start, length) in ranges {
                    let (bytes, rest) = body.split_at_checked(usize::try_from(length).ok()?)?;
                    body = rest;
                    let end = start.checked_add(length)?;
                    if bytes.is_empty() || end > state.length {
                        return None;
                    }
                    kept.push(FileOffset::new(start), bytes).ok()?;
                }
                Some(kept)
            };
            let edits = SavedEdits {
                previous: values(&state.previous)?,
                first: values(&state.first)?,
            };
            states.push((state, edits));
        }
        body.is_empty().then_some(states)
    }

    /// Record the older values before the pending edits of `document` replace the
    /// file. The record fits the file before and after the save, so an
    /// interrupted save loses nothing.
    pub fn before_save(&self, document: &mut Document<FileSource>) -> io::Result<SavedEdits> {
        let next = document.saved_edits_after_save().map_err(core_error)?;
        let now = document.saved_edits().cloned().unwrap_or_default();
        let length = document.source().len();
        let saved = digest(&now.previous, |at, out| {
            document.read_source_at(at, out).map(|_| ())
        })?;
        let after = digest(&next.previous, |at, out| {
            document.read_at(at, out).map(|_| ())
        })?;
        self.write(&[(length, saved, &now), (document.len(), after, &next)])?;
        Ok(next)
    }

    /// Record the older values of the saved file.
    pub fn after_save(&self, document: &mut Document<FileSource>) -> io::Result<()> {
        let edits = document.saved_edits().cloned().unwrap_or_default();
        if edits.is_empty() {
            return self.clear();
        }
        let saved = digest(&edits.previous, |at, out| {
            document.read_source_at(at, out).map(|_| ())
        })?;
        self.write(&[(document.source().len(), saved, &edits)])
    }

    /// Forget the saved edits of this file.
    pub fn clear(&self) -> io::Result<()> {
        match fs::remove_file(&self.path) {
            Err(error) if error.kind() != io::ErrorKind::NotFound => Err(error),
            _ => Ok(()),
        }
    }

    /// Delete the oldest records of other files while all of them take more than
    /// `limit` bytes. A record that cannot be read or deleted stays.
    fn trim(&self, limit: u64) {
        let Ok(entries) = fs::read_dir(&self.directory) else {
            return;
        };
        let mut records: Vec<_> = entries
            .filter_map(Result::ok)
            .map(|entry| entry.path())
            .filter(|path| {
                path.extension()
                    .is_some_and(|extension| extension == "undo")
            })
            .filter_map(|path| {
                let metadata = fs::symlink_metadata(&path).ok()?;
                metadata
                    .is_file()
                    .then(|| Some((metadata.modified().ok()?, metadata.len(), path)))?
            })
            .collect();
        records.sort_unstable();
        let mut total: u64 = records.iter().map(|(_, length, _)| length).sum();
        for (_, length, path) in records {
            if total <= limit {
                break;
            }
            if path != self.path && fs::remove_file(&path).is_ok() {
                total -= length;
            }
        }
    }

    fn write(&self, states: &[(u64, [u8; 32], &SavedEdits)]) -> io::Result<()> {
        let ranges = |values: &SavedOriginals| {
            values
                .ranges()
                .map(|(start, bytes)| (start.get(), bytes.len() as u64))
                .collect()
        };
        let header = Header {
            version: FORMAT,
            key: self.key.clone(),
            states: states
                .iter()
                .map(|(length, saved, edits)| State {
                    length: *length,
                    saved: *saved,
                    previous: ranges(&edits.previous),
                    first: ranges(&edits.first),
                })
                .collect(),
        };
        let header = serde_json::to_vec(&header)?;
        let size = u32::try_from(header.len()).map_err(io::Error::other)?;
        let parts = || {
            let bodies = states
                .iter()
                .flat_map(|(_, _, edits)| [&edits.previous, &edits.first])
                .flat_map(|values| values.ranges().map(|(_, bytes)| bytes));
            [header.as_slice()].into_iter().chain(bodies)
        };
        let mut sum = Sha256::new();
        sum.update(size.to_le_bytes());
        parts().for_each(|part| sum.update(part));

        let _private = crate::file::spill::create(&self.directory)?;
        let mut file = private_file(&self.directory, ".undo-")?;
        {
            let mut output = io::BufWriter::new(file.as_file_mut());
            output.write_all(&sum.finalize())?;
            output.write_all(&size.to_le_bytes())?;
            for part in parts() {
                output.write_all(part)?;
            }
            output.flush()?;
        }
        file.as_file().sync_all()?;
        file.persist(&self.path).map_err(|error| error.error)?;
        self.trim(MAX_FOLDER);
        sync_directory(&self.path)
    }
}

/// SHA-256 of the bytes that `read` gives for the ranges.
fn digest(
    values: &SavedOriginals,
    mut read: impl FnMut(FileOffset, &mut [u8]) -> Result<(), Error>,
) -> io::Result<[u8; 32]> {
    let mut sum = Sha256::new();
    let mut buffer = vec![0; MAX_READ_BYTES];
    for (start, bytes) in values.ranges() {
        let mut at = start.get();
        for part in bytes.chunks(MAX_READ_BYTES) {
            let out = &mut buffer[..part.len()];
            read(FileOffset::new(at), out).map_err(core_error)?;
            sum.update(&*out);
            at += part.len() as u64;
        }
    }
    Ok(sum.finalize().into())
}

fn core_error(error: Error) -> io::Error {
    match error {
        Error::Io(error) => error,
        error => io::Error::other(error.to_string()),
    }
}

#[cfg(test)]
#[path = "originals_tests.rs"]
mod tests;
