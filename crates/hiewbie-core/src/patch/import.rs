//! Read a patch file and apply it to an unchanged document.
//!
//! The file is untrusted input. It is parsed completely, with limits on its size
//! and ranges, before one byte of the document is compared.

use serde::Deserialize;
use sha2::{Digest, Sha256};

use super::{MAX_PATCH_RANGES, hex};
use crate::formats::FileRange;
use crate::{ByteSource, Document, Error, FileOffset, MAX_EDIT_BYTES, MAX_READ_BYTES};

/// The longest patch file. It holds two characters for each new byte.
pub const MAX_PATCH_FILE_BYTES: usize = 64 * 1024 * 1024;

#[derive(Deserialize)]
#[serde(tag = "type", rename_all = "lowercase", deny_unknown_fields)]
enum Record {
    Header {
        format: String,
        version: u64,
        source_length: u64,
        target_length: u64,
        source_sha256: String,
    },
    Range {
        source_offset: u64,
        source_length: u64,
        target_offset: u64,
        target_length: u64,
        source_sha256: String,
    },
    Data {
        target_offset: u64,
        hex: String,
    },
    End {
        ranges: u64,
        target_sha256: String,
    },
}

type Sha256Bytes = [u8; 32];

#[derive(Debug)]
struct Change {
    original: FileRange,
    /// The place of the new bytes in `PatchFile::data`.
    data: std::ops::Range<usize>,
    sha256: Sha256Bytes,
}

/// A complete and consistent patch file.
#[derive(Debug)]
pub struct PatchFile {
    source_len: u64,
    target_len: u64,
    source_sha256: Sha256Bytes,
    target_sha256: Sha256Bytes,
    changes: Vec<Change>,
    data: Vec<u8>,
}

fn bad(line: usize, reason: impl std::fmt::Display) -> Error {
    Error::Analysis(format!("Line {line} of the patch: {reason}"))
}

fn digits(text: &str) -> Option<Vec<u8>> {
    let digit = |byte: u8| match byte {
        b'0'..=b'9' => Some(byte - b'0'),
        b'a'..=b'f' => Some(byte - b'a' + 10),
        _ => None,
    };
    let (pairs, []) = text.as_bytes().as_chunks::<2>() else {
        return None;
    };
    pairs
        .iter()
        .map(|&[high, low]| Some(digit(high)? << 4 | digit(low)?))
        .collect()
}

fn sha256(line: usize, text: &str) -> Result<Sha256Bytes, Error> {
    digits(text)
        .and_then(|bytes| bytes.try_into().ok())
        .ok_or_else(|| bad(line, "a SHA-256 has 64 lowercase hex digits"))
}

impl PatchFile {
    /// Read the [format](https://github.com/stokaro/hiewbie/blob/main/docs/patch-format.md)
    /// of version 1.
    pub fn parse(input: &[u8]) -> Result<Self, Error> {
        if input.len() > MAX_PATCH_FILE_BYTES {
            return Err(Error::LimitExceeded {
                resource: "patch file bytes",
                limit: MAX_PATCH_FILE_BYTES,
            });
        }
        let mut lines = input.split_inclusive(|&byte| byte == b'\n').enumerate();
        let mut next = || -> Result<(usize, Record), Error> {
            let (index, line) = lines
                .next()
                .ok_or_else(|| Error::Analysis("The patch ends before its last record".into()))?;
            let line_number = index + 1;
            let Some(line) = line.strip_suffix(b"\n") else {
                return Err(bad(line_number, "the line has no end"));
            };
            serde_json::from_slice(line)
                .map(|record| (line_number, record))
                .map_err(|error| bad(line_number, error))
        };
        let (line, header) = next()?;
        let Record::Header {
            format,
            version,
            source_length,
            target_length,
            source_sha256,
        } = header
        else {
            return Err(bad(line, "the first record is the header"));
        };
        if format != "hiewbie-patch" || version != 1 {
            return Err(bad(line, "this is not a hiewbie patch of version 1"));
        }
        let mut patch = Self {
            source_len: source_length,
            target_len: target_length,
            source_sha256: sha256(line, &source_sha256)?,
            target_sha256: [0; 32],
            changes: Vec::new(),
            data: Vec::new(),
        };
        // The end of the last range in both files, and what it still needs.
        let (mut source, mut target, mut missing) = (0_u64, 0_u64, 0_u64);
        loop {
            let (line, record) = next()?;
            match record {
                Record::Data { target_offset, hex } => {
                    let bytes = digits(&hex)
                        .filter(|bytes| !bytes.is_empty() && bytes.len() <= MAX_READ_BYTES)
                        .ok_or_else(|| {
                            bad(line, "a data record has 1 to 65536 bytes in lowercase hex")
                        })?;
                    let length = bytes.len() as u64;
                    if length > missing || target_offset != target - missing {
                        return Err(bad(line, "the data does not continue its range"));
                    }
                    missing -= length;
                    patch.data.extend(bytes);
                    if let Some(change) = patch.changes.last_mut() {
                        change.data.end = patch.data.len();
                    }
                }
                _ if missing != 0 => return Err(bad(line, "the range before has too little data")),
                Record::Range {
                    source_offset,
                    source_length,
                    target_offset,
                    target_length,
                    source_sha256,
                } => {
                    if patch.changes.len() == MAX_PATCH_RANGES {
                        return Err(Error::LimitExceeded {
                            resource: "patch ranges",
                            limit: MAX_PATCH_RANGES,
                        });
                    }
                    let start = source_offset
                        .checked_sub(source)
                        .and_then(|gap| target.checked_add(gap));
                    if start != Some(target_offset) || source_length == 0 && target_length == 0 {
                        return Err(bad(line, "the range is empty or not at its place"));
                    }
                    let end = |start: u64, length: u64, limit: u64| {
                        start.checked_add(length).filter(|&end| end <= limit)
                    };
                    let (Some(source_end), Some(target_end)) = (
                        end(source_offset, source_length, patch.source_len),
                        end(target_offset, target_length, patch.target_len),
                    ) else {
                        return Err(bad(line, "the range ends behind the file"));
                    };
                    (source, target, missing) = (source_end, target_end, target_length);
                    patch.changes.push(Change {
                        original: FileRange {
                            offset: FileOffset::new(source_offset),
                            len: source_length,
                        },
                        data: patch.data.len()..patch.data.len(),
                        sha256: sha256(line, &source_sha256)?,
                    });
                }
                Record::End {
                    ranges,
                    target_sha256,
                } => {
                    if ranges != patch.changes.len() as u64 {
                        return Err(bad(line, "the number of ranges is wrong"));
                    }
                    if patch.source_len - source != patch.target_len.wrapping_sub(target) {
                        return Err(bad(line, "the lengths of the files do not fit the ranges"));
                    }
                    patch.target_sha256 = sha256(line, &target_sha256)?;
                    break;
                }
                Record::Header { .. } => return Err(bad(line, "a second header")),
            }
        }
        if lines.next().is_some() {
            return Err(Error::Analysis(
                "The patch goes on after its last record".into(),
            ));
        }
        Ok(patch)
    }

    /// The number of changes.
    #[must_use]
    pub fn ranges(&self) -> usize {
        self.changes.len()
    }

    #[must_use]
    pub const fn source_len(&self) -> u64 {
        self.source_len
    }

    #[must_use]
    pub const fn target_len(&self) -> u64 {
        self.target_len
    }

    /// The bytes to replace in the original file, and the new ones.
    fn replacements(&self) -> impl DoubleEndedIterator<Item = (FileRange, &[u8])> {
        self.changes
            .iter()
            .map(|change| (change.original, &self.data[change.data.clone()]))
    }
}

/// How the document agrees with the file that the patch was made from.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum PatchMatch {
    /// It is the same file, and the result is the file of the patch.
    Exact,
    /// The bytes that the patch replaces are the same. Others differ.
    RangesOnly,
}

/// The comparison of a document with a patch, in bounded steps. It changes
/// nothing.
pub struct PatchCheck {
    patch: PatchFile,
    /// The change whose original bytes are read now, and how far.
    change: usize,
    read: u64,
    range: Sha256,
    source: Sha256,
    target: Sha256,
    /// How far the complete file is read, and up to where the patch replaces it.
    at: u64,
    replaced: u64,
    next: usize,
    done: u128,
    buffer: Vec<u8>,
}

impl PatchCheck {
    /// The document must have no pending changes, because the places of a patch
    /// belong to the saved file.
    pub fn new<S: ByteSource>(patch: PatchFile, document: &Document<S>) -> Result<Self, Error> {
        if document.is_dirty() {
            return Err(Error::Analysis(
                "Save or discard the pending changes before you apply a patch".into(),
            ));
        }
        if patch.source_len != document.len() {
            return Err(Error::Analysis(format!(
                "The patch is for a file of {} bytes. This one has {}.",
                patch.source_len,
                document.len()
            )));
        }
        Ok(Self {
            patch,
            change: 0,
            read: 0,
            range: Sha256::new(),
            source: Sha256::new(),
            target: Sha256::new(),
            at: 0,
            replaced: 0,
            next: 0,
            done: 0,
            buffer: vec![0; MAX_READ_BYTES],
        })
    }

    /// Bytes read and bytes to read.
    #[must_use]
    pub fn progress(&self) -> (u128, u128) {
        let ranges: u128 = self
            .patch
            .changes
            .iter()
            .map(|change| u128::from(change.original.len))
            .sum();
        (self.done, ranges + u128::from(self.patch.source_len))
    }

    fn read<S: ByteSource>(
        &mut self,
        document: &mut Document<S>,
        offset: u64,
        length: u64,
    ) -> Result<usize, Error> {
        let length = length.min(MAX_READ_BYTES as u64) as usize;
        let count = document.read_at(FileOffset::new(offset), &mut self.buffer[..length])?;
        if count == 0 {
            return Err(std::io::Error::from(std::io::ErrorKind::UnexpectedEof).into());
        }
        self.done += count as u128;
        Ok(count)
    }

    /// Read at most 64 KiB. The bytes that the patch replaces come first, so that
    /// a wrong file is refused at once.
    pub fn step<S: ByteSource>(
        &mut self,
        document: &mut Document<S>,
    ) -> Result<Option<PatchMatch>, Error> {
        if let Some(change) = self.patch.changes.get(self.change) {
            let (original, expected) = (change.original, change.sha256);
            if self.read < original.len {
                let at = original.offset.get() + self.read;
                let count = self.read(document, at, original.len - self.read)?;
                self.range.update(&self.buffer[..count]);
                self.read += count as u64;
            }
            if self.read == original.len {
                if self.range.finalize_reset().as_slice() != expected {
                    return Err(Error::Analysis(format!(
                        "The {} bytes at {:X}h are not the ones that the patch replaces",
                        original.len,
                        original.offset.get()
                    )));
                }
                self.change += 1;
                self.read = 0;
            }
            return Ok(None);
        }
        // One pass over the file gives the hash of the original and of the result.
        while self.at >= self.replaced
            && let Some(change) = self.patch.changes.get(self.next)
            && change.original.offset.get() == self.at
        {
            self.target.update(&self.patch.data[change.data.clone()]);
            self.replaced = self.at + change.original.len;
            self.next += 1;
        }
        let replaced = self.at < self.replaced;
        let end = if replaced {
            self.replaced
        } else {
            let next = self.patch.changes.get(self.next);
            next.map_or(self.patch.source_len, |change| change.original.offset.get())
        };
        if self.at < end {
            let count = self.read(document, self.at, end - self.at)?;
            self.source.update(&self.buffer[..count]);
            if !replaced {
                self.target.update(&self.buffer[..count]);
            }
            self.at += count as u64;
            return Ok(None);
        }
        if self.source.finalize_reset().as_slice() != self.patch.source_sha256 {
            return Ok(Some(PatchMatch::RangesOnly));
        }
        if self.target.finalize_reset().as_slice() != self.patch.target_sha256 {
            return Err(Error::Analysis(format!(
                "The patch is damaged: its result does not have the SHA-256 {}",
                hex(&self.patch.target_sha256)
            )));
        }
        Ok(Some(PatchMatch::Exact))
    }

    /// The patch, after the last step.
    #[must_use]
    pub fn into_patch(self) -> PatchFile {
        self.patch
    }
}

impl<S: ByteSource> Document<S> {
    /// Make the changes of a checked patch as one step of Undo. Nothing changes
    /// after an error.
    pub(crate) fn apply_patch(&mut self, patch: &PatchFile) -> Result<(), Error> {
        const JOIN: usize = 1024;
        let first = self.edit_count();
        let mut result = Ok(());
        // From the end, so that the places of the other changes stay valid.
        'changes: for (original, bytes) in patch.replacements().rev() {
            let start = original.offset.get();
            let same = original.len == bytes.len() as u64;
            // The whole length goes with the first part, and the others follow it.
            let mut removed = original.len;
            for (index, part) in bytes.chunks(MAX_EDIT_BYTES).enumerate() {
                let at = FileOffset::new(start + (index * MAX_EDIT_BYTES) as u64);
                result = if same {
                    self.overwrite(at, part)
                } else {
                    self.replace_literal(at, std::mem::take(&mut removed), part)
                };
                if result.is_err() {
                    break 'changes;
                }
            }
            if bytes.is_empty() {
                result = self.delete(original.offset, original.len);
                if result.is_err() {
                    break;
                }
            }
            if self.edit_count() >= first + JOIN {
                self.join_edits(first);
            }
        }
        if let Err(error) = result {
            while self.edit_count() > first {
                self.undo()?;
            }
            self.forget_undone();
            return Err(error);
        }
        self.join_edits(first);
        Ok(())
    }
}

#[cfg(test)]
#[path = "import_tests.rs"]
mod tests;
