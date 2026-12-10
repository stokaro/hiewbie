//! Bounded readers for the candidate archives a release verifies.
//!
//! Candidate assets come from CI artifacts or a published release, so the
//! readers treat them as untrusted: every path must stay inside the archive,
//! only regular files are accepted, and the expanded size is capped.

use std::collections::BTreeMap;
use std::io::Read;

use flate2::{
    Crc,
    read::{DeflateDecoder, GzDecoder},
};

use crate::Result;

/// The most uncompressed bytes one candidate archive may expand to.
const MAX_EXPANDED: u64 = 512 * 1024 * 1024;
const MAX_ENTRIES: usize = 8192;
const MAX_FAT_ARCHITECTURES: u32 = 8;

#[derive(Debug, PartialEq, Eq)]
pub struct Entry {
    pub mode: u32,
    pub bytes: Vec<u8>,
}

pub type Entries = BTreeMap<String, Entry>;

#[derive(Default)]
struct Builder {
    entries: Entries,
    expanded: u64,
}

impl Builder {
    fn reserve(&mut self, size: u64) -> Result<()> {
        self.expanded = self
            .expanded
            .checked_add(size)
            .filter(|total| *total <= MAX_EXPANDED)
            .ok_or("archive expands beyond the release verification limit")?;
        if self.entries.len() >= MAX_ENTRIES {
            return Err("archive has too many entries".into());
        }
        Ok(())
    }

    fn insert(&mut self, name: String, entry: Entry) -> Result<()> {
        check_name(&name)?;
        if self.entries.insert(name.clone(), entry).is_some() {
            return Err(format!("archive repeats {name}").into());
        }
        Ok(())
    }
}

fn check_name(name: &str) -> Result<()> {
    if name.is_empty()
        || name.starts_with('/')
        || name.contains('\\')
        || name
            .split('/')
            .any(|part| part.is_empty() || part == "." || part == "..")
    {
        return Err(format!("unsafe archive path {name:?}").into());
    }
    Ok(())
}

fn read_limited(reader: impl Read, size: u64) -> Result<Vec<u8>> {
    let mut bytes = Vec::with_capacity(usize::try_from(size.min(1 << 20))?);
    reader
        .take(size.saturating_add(1))
        .read_to_end(&mut bytes)?;
    if bytes.len() as u64 != size {
        return Err("archive entry size differs from its header".into());
    }
    Ok(bytes)
}

/// Read a gzip-compressed tar archive of regular files.
pub fn read_tar_gz(bytes: &[u8]) -> Result<Entries> {
    let mut builder = Builder::default();
    let mut archive = tar::Archive::new(GzDecoder::new(bytes));
    for entry in archive.entries()? {
        let entry = entry?;
        let header = entry.header();
        if !header.entry_type().is_file() {
            return Err("archive contains an entry that is not a regular file".into());
        }
        let size = header.size()?;
        let mode = header.mode()? & 0o7777;
        let name = String::from_utf8(entry.path_bytes().into_owned())
            .map_err(|_| "archive path is not UTF-8")?;
        builder.reserve(size)?;
        let bytes = read_limited(entry, size)?;
        builder.insert(name, Entry { mode, bytes })?;
    }
    Ok(builder.entries)
}

fn field(bytes: &[u8], at: usize, width: usize) -> Result<u64> {
    let slice = at
        .checked_add(width)
        .and_then(|end| bytes.get(at..end))
        .ok_or("truncated ZIP structure")?;
    Ok(slice
        .iter()
        .rev()
        .fold(0, |value, byte| (value << 8) | u64::from(*byte)))
}

fn index(value: u64) -> Result<usize> {
    Ok(usize::try_from(value)?)
}

const ZIP_END: u64 = 0x0605_4b50;
const ZIP_CENTRAL: u64 = 0x0201_4b50;
const ZIP_LOCAL: u64 = 0x0403_4b50;
const ZIP_ENCRYPTED: u64 = 1;
const ZIP_STORED: u64 = 0;
const ZIP_DEFLATE: u64 = 8;
const ZIP_UNIX: u64 = 3;
/// A size of all ones defers to a ZIP64 extra field.
const ZIP64: u64 = 0xFFFF_FFFF;
const FILE_TYPE: u32 = 0o170_000;
const REGULAR_FILE: u32 = 0o100_000;

/// Read a single-disk ZIP archive without ZIP64 through its central directory.
pub fn read_zip(bytes: &[u8]) -> Result<Entries> {
    let earliest = bytes.len().saturating_sub(22 + usize::from(u16::MAX));
    let end = (earliest..=bytes.len().saturating_sub(22))
        .rev()
        .find(|&at| field(bytes, at, 4).is_ok_and(|signature| signature == ZIP_END))
        .ok_or("ZIP archive has no end of central directory record")?;
    let count = field(bytes, end + 10, 2)?;
    if field(bytes, end + 4, 4)? != 0 || field(bytes, end + 8, 2)? != count {
        return Err("multi-disk ZIP archives are not release assets".into());
    }
    let comment = index(field(bytes, end + 20, 2)?)?;
    if end + 22 + comment != bytes.len() {
        return Err("ZIP archive has data after its end record".into());
    }
    let mut builder = Builder::default();
    let mut at = index(field(bytes, end + 16, 4)?)?;
    for _ in 0..count {
        if field(bytes, at, 4)? != ZIP_CENTRAL {
            return Err("corrupt ZIP central directory".into());
        }
        let made_by = field(bytes, at + 4, 2)? >> 8;
        let flags = field(bytes, at + 8, 2)?;
        let method = field(bytes, at + 10, 2)?;
        let crc = field(bytes, at + 16, 4)?;
        let compressed = field(bytes, at + 20, 4)?;
        let size = field(bytes, at + 24, 4)?;
        let name_length = index(field(bytes, at + 28, 2)?)?;
        let extra_length = index(field(bytes, at + 30, 2)?)?;
        let comment_length = index(field(bytes, at + 32, 2)?)?;
        let external = u32::try_from(field(bytes, at + 38, 4)? >> 16)?;
        let local = index(field(bytes, at + 42, 4)?)?;
        let name = bytes
            .get(at + 46..at + 46 + name_length)
            .ok_or("truncated ZIP central directory")?;
        let name = String::from_utf8(name.to_vec()).map_err(|_| "ZIP path is not UTF-8")?;
        at += 46 + name_length + extra_length + comment_length;
        if flags & ZIP_ENCRYPTED != 0 || compressed == ZIP64 || size == ZIP64 {
            return Err(format!("ZIP entry {name} is encrypted or ZIP64").into());
        }
        let file_type = if made_by == ZIP_UNIX {
            external & FILE_TYPE
        } else {
            0
        };
        if let Some(directory) = name.strip_suffix('/') {
            if size != 0 || !matches!(file_type, 0 | 0o040_000) {
                return Err(format!("ZIP directory {directory} carries data").into());
            }
            continue;
        }
        if !matches!(file_type, 0 | REGULAR_FILE) {
            return Err(format!("ZIP entry {name} is not a regular file").into());
        }
        let mode = if made_by == ZIP_UNIX && external & 0o7777 != 0 {
            external & 0o7777
        } else {
            0o644
        };
        if field(bytes, local, 4)? != ZIP_LOCAL {
            return Err(format!("ZIP entry {name} has no local header").into());
        }
        let start = local
            + 30
            + index(field(bytes, local + 26, 2)?)?
            + index(field(bytes, local + 28, 2)?)?;
        let data = start
            .checked_add(index(compressed)?)
            .and_then(|stop| bytes.get(start..stop))
            .ok_or_else(|| format!("ZIP entry {name} is truncated"))?;
        builder.reserve(size)?;
        let content = match method {
            ZIP_STORED if compressed == size => data.to_vec(),
            ZIP_DEFLATE => read_limited(DeflateDecoder::new(data), size)?,
            _ => return Err(format!("ZIP entry {name} uses an unsupported method").into()),
        };
        let mut check = Crc::new();
        check.update(&content);
        if u64::from(check.sum()) != crc {
            return Err(format!("ZIP entry {name} fails its CRC").into());
        }
        builder.insert(
            name,
            Entry {
                mode,
                bytes: content,
            },
        )?;
    }
    Ok(builder.entries)
}

/// The architecture slices of a 32-bit fat Mach-O file as (CPU type, bytes).
pub fn fat_slices(bytes: &[u8]) -> Result<Vec<(u32, &[u8])>> {
    let big = |at: usize| -> Result<u32> {
        let slice = bytes
            .get(at..at + 4)
            .ok_or("truncated universal Mach-O header")?;
        Ok(u32::from_be_bytes(slice.try_into()?))
    };
    if big(0)? != 0xCAFE_BABE {
        return Err("universal executable is not a fat Mach-O file".into());
    }
    let count = big(4)?;
    if count == 0 || count > MAX_FAT_ARCHITECTURES {
        return Err("universal executable has an implausible architecture count".into());
    }
    let count = index(u64::from(count))?;
    let header_end = 8 + count * 20;
    let mut slices = Vec::new();
    for slot in 0..count {
        let at = 8 + slot * 20;
        let cpu = big(at)?;
        let offset = index(u64::from(big(at + 8)?))?;
        let size = index(u64::from(big(at + 12)?))?;
        let slice = offset
            .checked_add(size)
            .filter(|_| offset >= header_end)
            .and_then(|end| bytes.get(offset..end))
            .ok_or("universal executable slice lies outside the file")?;
        slices.push((cpu, slice));
    }
    Ok(slices)
}
