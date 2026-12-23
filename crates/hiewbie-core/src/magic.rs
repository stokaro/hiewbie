//! One line that says what a file is.
//!
//! The answer comes from the rules of the `file(1)` magic database, which is
//! compiled into the library, so it does not depend on the host. `data/magic`
//! records the revision of the database. The order of the tests is that of
//! `file`: archives and data formats with their own test, the rules for
//! binary files, then the rules for text and the text encoding.

mod der;
pub(crate) mod format;
mod matcher;
mod pattern;
mod rules;
mod text;

#[cfg(test)]
mod tests;

use std::sync::OnceLock;

use serde::de::IgnoredAny;

use crate::document::{ByteSource, Document, MAX_READ_BYTES};
use crate::formats::{self, Executable};
use crate::offset::FileOffset;
use matcher::{Input, Matcher, Mode};
use rules::Database;
use text::Text;

pub use matcher::Limit;

/// Bytes at the start of the file that stay in memory.
const HEAD: usize = 256 * 1024;
/// The smallest read after the head.
const BLOCK: usize = 4096;
/// Bytes read from one file.
const MAX_READ: u64 = 64 * 1024 * 1024;
/// A larger file is not parsed as JSON.
const MAX_JSON: u64 = 4 * 1024 * 1024;

/// What a file is, as far as its content shows.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct FileType {
    /// One line in printable ASCII, such as `PNG image data, 1 x 1`.
    pub description: String,
    /// Why the examination ended early. The description is partial then.
    pub limit: Option<Limit>,
}

/// Describes the content of a document, with its pending edits.
pub fn identify<S: ByteSource>(document: &mut Document<S>) -> FileType {
    static DATABASE: OnceLock<Database> = OnceLock::new();
    let database =
        DATABASE.get_or_init(|| Database::parse(include_str!("../../../data/magic/magic.txt")).0);
    let mut input = match DocumentInput::open(document) {
        Ok(input) => input,
        Err(limit) => return FileType::new("data".into(), Some(limit)),
    };
    match input.length {
        0 => return FileType::new("empty".into(), None),
        1 => return FileType::new("very short file (no magic)".into(), None),
        _ => {}
    }
    let sample = input.head[..input.head.len().min(text::SAMPLE)].to_vec();
    let text = Text::detect(&sample);
    match input.known_format(text.as_ref()) {
        Ok(Some(description)) => return FileType::new(description, None),
        Ok(None) => {}
        Err(limit) => return FileType::new("data".into(), Some(limit)),
    }
    let elf = input.elf();
    let mode = Mode {
        text_rules: false,
        looks_like_text: text.is_some(),
        executable: elf.as_ref().is_some_and(Executable::is_elf_program),
    };
    let (mut description, limit) = Matcher::new(database, &mut input, mode).run();
    if let Some(elf) = elf
        && description.starts_with("ELF ")
        && let Ok(Some(identity)) = elf.elf_identity(input.document)
    {
        description.push_str(&matcher::printable(identity.describe().as_bytes()));
    }
    if !description.is_empty() || limit.is_some() {
        let description = if description.is_empty() {
            "data".into()
        } else {
            description
        };
        return FileType::new(description, limit);
    }
    let Some(text) = text.or_else(|| input.padded_text(&sample)) else {
        return FileType::new("data".into(), None);
    };
    let decoded = text.to_utf8();
    let mode = Mode {
        text_rules: true,
        looks_like_text: true,
        executable: false,
    };
    let (found, limit) = Matcher::new(database, &mut decoded.as_slice(), mode).run();
    FileType::new(text.describe(&found), limit)
}

impl FileType {
    const fn new(description: String, limit: Option<Limit>) -> Self {
        Self { description, limit }
    }
}

/// Reads ranges of a document. The head stays in memory, and so does the last
/// range after it, because rules read the same place many times.
struct DocumentInput<'a, S: ByteSource> {
    document: &'a mut Document<S>,
    length: u64,
    head: Vec<u8>,
    block: Vec<u8>,
    block_start: u64,
    total: u64,
}

impl<'a, S: ByteSource> DocumentInput<'a, S> {
    fn open(document: &'a mut Document<S>) -> Result<Self, Limit> {
        let length = document.len();
        let mut input = Self {
            document,
            length,
            head: Vec::new(),
            block: Vec::new(),
            block_start: 0,
            total: 0,
        };
        input.head = input.fill(0, HEAD)?;
        Ok(input)
    }

    fn fill(&mut self, offset: u64, length: usize) -> Result<Vec<u8>, Limit> {
        let rest = self.length.saturating_sub(offset);
        let length = usize::try_from(rest).map_or(length, |rest| length.min(rest));
        self.total += length as u64;
        if self.total > MAX_READ {
            return Err(Limit::Work);
        }
        let mut bytes = vec![0; length];
        let mut done = 0;
        while done < length {
            let at = FileOffset::new(offset + done as u64);
            let end = length.min(done + MAX_READ_BYTES);
            match self.document.read_at(at, &mut bytes[done..end]) {
                Ok(0) => return Err(Limit::Read("the file ends early".into())),
                Ok(count) => done += count,
                Err(error) => return Err(Limit::Read(error.to_string())),
            }
        }
        Ok(bytes)
    }

    /// Formats that `file` tests with code instead of rules.
    fn known_format(&mut self, text: Option<&Text>) -> Result<Option<String>, Limit> {
        if let Some(kind) = tar(&self.head) {
            return Ok(Some(kind.into()));
        }
        let first = self
            .head
            .iter()
            .find(|byte| !matches!(byte, b' ' | b'\t' | b'\r' | b'\n'));
        if matches!(first, Some(b'{' | b'[')) && self.length <= MAX_JSON {
            let length = usize::try_from(self.length).unwrap_or(0);
            if let Some(kind) = json(self.read(0, length)?) {
                return Ok(Some(kind.into()));
            }
        }
        Ok(text
            .filter(|_| is_csv(&self.head, self.head.len() as u64 == self.length))
            .map(|text| format!("CSV {} text", text.encoding)))
    }

    /// Text that zeros fill up to the end of a short file.
    fn padded_text(&self, sample: &[u8]) -> Option<Text> {
        if sample.len() as u64 != self.length {
            return None;
        }
        let end = sample.iter().rposition(|&byte| byte != 0)? + 1;
        if end < 2 {
            return None;
        }
        // An odd length would cut the last character of UTF-16 text.
        Text::detect(&sample[..end.next_multiple_of(2).min(sample.len())])
            .or_else(|| Text::detect(&sample[..end]))
    }

    /// The ELF file, if this is one. The rules read its header; whether a
    /// shared object is a program, and how it was linked, is in its tables.
    fn elf(&mut self) -> Option<Executable> {
        self.head
            .starts_with(b"\x7fELF")
            .then(|| formats::inspect(self.document, None).ok().flatten())
            .flatten()
    }
}

impl<S: ByteSource> Input for DocumentInput<'_, S> {
    fn len(&self) -> u64 {
        self.length
    }

    fn read(&mut self, offset: u64, length: usize) -> Result<&[u8], Limit> {
        let within = |start: u64, bytes: &[u8]| {
            let at = usize::try_from(offset.checked_sub(start)?).ok()?;
            let rest = self.length - offset.min(self.length);
            let length = usize::try_from(rest).map_or(length, |rest| length.min(rest));
            let end = at.checked_add(length)?;
            (end <= bytes.len()).then_some(at..end)
        };
        if let Some(range) = within(0, &self.head) {
            return Ok(&self.head[range]);
        }
        if let Some(range) = within(self.block_start, &self.block) {
            return Ok(&self.block[range]);
        }
        self.block = self.fill(offset, length.max(BLOCK))?;
        self.block_start = offset;
        let end = length.min(self.block.len());
        Ok(&self.block[..end])
    }
}

/// A tar header has a checksum, which is a stronger test than its magic.
fn tar(head: &[u8]) -> Option<&'static str> {
    const CHECKSUM: std::ops::Range<usize> = 148..156;
    let header = head.first_chunk::<512>()?;
    let name = header[..100].split(|&byte| byte == 0).next()?;
    // The rules describe a Gentoo package in more detail.
    if name.len() < 100 && name.len() > 7 && name.ends_with(b"/gpkg-1") {
        return None;
    }
    let field = header[CHECKSUM].trim_ascii_start();
    let digits = field
        .iter()
        .take_while(|byte| matches!(byte, b'0'..=b'7'))
        .count();
    let ends_well = field
        .get(digits)
        .is_none_or(|&byte| byte == 0 || rules::is_space(byte));
    if field.is_empty() || !ends_well {
        return None;
    }
    let stored = field[..digits]
        .iter()
        .fold(0_u32, |sum, digit| sum << 3 | u32::from(digit - b'0'));
    let sum = header
        .iter()
        .enumerate()
        .map(|(at, &byte)| u32::from(if CHECKSUM.contains(&at) { b' ' } else { byte }))
        .sum::<u32>();
    (sum == stored).then_some(match &header[257..265] {
        b"ustar  \0" => "POSIX tar archive (GNU)",
        magic if magic.starts_with(b"ustar\0") => "POSIX tar archive",
        _ => "tar archive",
    })
}

/// One JSON object or array, or several of the same kind.
fn json(bytes: &[u8]) -> Option<&'static str> {
    let mut values = serde_json::Deserializer::from_slice(bytes).into_iter::<IgnoredAny>();
    values.next()?.ok()?;
    let rest = bytes[values.byte_offset()..].trim_ascii_start();
    if rest.is_empty() {
        return Some("JSON text data");
    }
    let same = rest.first() == bytes.trim_ascii_start().first();
    (same && values.next()?.is_ok()).then_some("New Line Delimited JSON text data")
}

/// At least two lines with the same number of commas. Ten lines decide.
fn is_csv(bytes: &[u8], complete: bool) -> bool {
    const LINES: usize = 10;
    let (mut commas, mut expected, mut lines) = (0_usize, 0, 0);
    let mut bytes = bytes.iter().peekable();
    while let Some(byte) = bytes.next() {
        match byte {
            b'"' => {
                // Up to the closing quote; two quotes stand for one.
                while let Some(byte) = bytes.next() {
                    if *byte == b'"' && bytes.next_if(|next| **next == b'"').is_none() {
                        break;
                    }
                }
            }
            b',' => commas += 1,
            b'\n' => {
                lines += 1;
                if lines == LINES {
                    return expected > 1 && expected == commas;
                }
                if expected == 0 {
                    if commas == 0 {
                        return false;
                    }
                    expected = commas;
                } else if expected != commas {
                    return false;
                }
                commas = 0;
            }
            _ => {}
        }
    }
    complete && expected >= 1 && lines >= 2
}
