//! A short list of facts about an executable: what it is, where it starts,
//! what it needs and who built it.
//!
//! The facts come from the format readers. A damaged file gives the facts
//! that its header still holds, and a note that says what is wrong.

mod dos;
mod elf;
mod macho;
mod pe;

#[cfg(test)]
mod tests;

use std::fmt;

use crate::document::{ByteSource, Document};
use crate::file_text;
use crate::formats::linear::SCOPE_NOTE as LINEAR_SCOPE_NOTE;
use crate::formats::macho::relocations::SCOPE_NOTE as MACHO_SCOPE_NOTE;
use crate::formats::{self, BinaryFormat, Executable, FileRange, FormatError, Machine};
use crate::magic;

/// The names in one list. More of them do not help a reader.
const MAX_NAMES: usize = 1000;
const MAX_NOTES: usize = 32;

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Summary {
    /// In a fixed order. A fact that the format does not have is absent.
    pub facts: Vec<Fact>,
    /// Damage, and parts that could not be read.
    pub notes: Vec<String>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Fact {
    /// A stable name for programs, such as `image_base`.
    pub key: &'static str,
    /// A name for people, such as `Image base`.
    pub label: &'static str,
    pub value: Value,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum Value {
    Text(String),
    Number(u64),
    Range(FileRange),
    List(Vec<String>),
}

impl fmt::Display for Value {
    fn fmt(&self, out: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Text(text) => out.write_str(text),
            Self::Number(number) => number.fmt(out),
            Self::Range(range) => write!(out, "0x{:X}, {} bytes", range.offset.get(), range.len),
            Self::List(names) => out.write_str(&names.join(", ")),
        }
    }
}

/// The labeled rows of a window about a file: its type, and the facts and notes about
/// an executable. The text can hold any character of the file.
pub fn rows<S: ByteSource>(document: &mut Document<S>) -> Vec<(&'static str, String)> {
    let magic::FileType { description, limit } = magic::identify(document);
    let mut rows = vec![("Type", description)];
    rows.extend(limit.map(|limit| ("Partial", limit.to_string())));
    if let Some(Summary { facts, notes }) = summarize(document) {
        rows.extend(
            facts
                .into_iter()
                .map(|fact| (fact.label, fact.value.to_string())),
        );
        rows.extend(notes.into_iter().map(|note| ("Note", note)));
    }
    rows
}

/// Lists the facts about an executable document. `None` for other files.
///
/// Of a universal Mach-O file, the first member is described.
pub fn summarize<S: ByteSource>(document: &mut Document<S>) -> Option<Summary> {
    let mut summary = Summary {
        facts: Vec::new(),
        notes: Vec::new(),
    };
    let problem = match formats::inspect(document, None) {
        Ok(None) => return None,
        Ok(Some(image)) => match &image.rejected_header {
            Some(problem) => problem.clone(),
            None => {
                summary.describe(document, &image);
                return Some(summary);
            }
        },
        Err(error) => error.to_string(),
    };
    summary.notes.push(problem.clone());
    if let Ok(Some(image)) = formats::inspect_header(document, &problem) {
        summary.describe(document, &image);
    }
    Some(summary)
}

impl Summary {
    fn add(&mut self, key: &'static str, label: &'static str, value: Value) {
        self.facts.push(Fact { key, label, value });
    }

    /// An empty text is no fact.
    fn text(&mut self, key: &'static str, label: &'static str, text: impl Into<String>) {
        let text = text.into();
        if !text.is_empty() {
            self.add(key, label, Value::Text(text));
        }
    }

    fn number(&mut self, key: &'static str, label: &'static str, number: Option<u64>) {
        if let Some(number) = number {
            self.add(key, label, Value::Number(number));
        }
    }

    fn address(&mut self, key: &'static str, label: &'static str, address: Option<u64>) {
        if let Some(address) = address {
            self.text(key, label, format!("0x{address:X}"));
        }
    }

    /// The code behind a function descriptor, below the entry point.
    fn code_entry(&mut self, image: &Executable) {
        if let Some(Ok(code)) = image.entry_descriptor() {
            self.address("code_entry", "Code entry", Some(code.get()));
        }
    }

    fn list(&mut self, key: &'static str, label: &'static str, mut names: Vec<String>) {
        names.retain(|name| !name.is_empty());
        if names.len() > MAX_NAMES {
            let count = names.len();
            self.note(format!("{label}: the first {MAX_NAMES} of {count} names"));
            names.truncate(MAX_NAMES);
        }
        if !names.is_empty() {
            self.add(key, label, Value::List(names));
        }
    }

    fn note(&mut self, text: impl Into<String>) {
        match self.notes.len() {
            0..MAX_NOTES => self.notes.push(text.into()),
            MAX_NOTES => self.notes.push("There are more notes.".into()),
            _ => {}
        }
    }

    /// The value of a part, or a note when the part cannot be read.
    fn part<T>(&mut self, name: &str, read: Result<T, FormatError>) -> Option<T> {
        read.map_err(|error| self.note(format!("{name}: {error}")))
            .ok()
    }

    fn describe<S: ByteSource>(&mut self, document: &mut Document<S>, image: &Executable) {
        if let Some(index) = image.selected_slice
            && !image.slices.is_empty()
        {
            macho::members(self, image, index);
        }
        self.text("format", "Format", image.format.to_string());
        let kind = match image.format {
            BinaryFormat::Pe32 | BinaryFormat::Pe64 => pe::kind(image),
            BinaryFormat::Elf32 | BinaryFormat::Elf64 => elf::kind(image),
            BinaryFormat::MachO32 | BinaryFormat::MachO64 => macho::kind(image),
            BinaryFormat::Ne | BinaryFormat::Le | BinaryFormat::Lx => dos::kind(image),
            BinaryFormat::Coff32 | BinaryFormat::Coff64 => Some("object file".into()),
            _ => None,
        };
        if let Some(kind) = kind {
            self.text("kind", "Kind", kind);
        }
        self.text(
            "machine",
            "Machine",
            match image.machine {
                Machine::Other(value) => format!("0x{value:X}"),
                machine => machine.to_string(),
            },
        );
        if image.bitness != 0 {
            self.number("bits", "Bits", Some(image.bitness.into()));
        }
        self.text(
            "byte_order",
            "Byte order",
            format!("{}-endian", image.endian),
        );
        match image.format {
            BinaryFormat::Pe32 | BinaryFormat::Pe64 => pe::describe(self, document, image),
            BinaryFormat::Te32 | BinaryFormat::Te64 | BinaryFormat::TeUnknown => {
                pe::describe_te(self, document, image);
            }
            BinaryFormat::Coff32 | BinaryFormat::Coff64 => pe::describe_object(self, image),
            BinaryFormat::Elf32 | BinaryFormat::Elf64 => elf::describe(self, document, image),
            BinaryFormat::MachO32 | BinaryFormat::MachO64 => {
                macho::describe(self, document, image);
            }
            BinaryFormat::Mz => dos::describe(self, image),
            BinaryFormat::Ne => dos::describe_ne(self, image),
            BinaryFormat::Le | BinaryFormat::Lx => dos::describe_linear(self, image),
            BinaryFormat::Nlm | BinaryFormat::Dsk | BinaryFormat::Lan => {
                dos::describe_netware(self, image);
            }
            BinaryFormat::Com => {
                self.address("entry", "Entry", image.entry.map(|entry| entry.get()));
            }
        }
        // A tolerant reading maps nothing, so it cannot tell what is left over.
        if image.inspection.is_none() {
            self.overlay(image);
        }
        self.damage(image);
    }

    fn overlay(&mut self, image: &Executable) {
        let layout = image.file_layout().ok();
        if let Some(range) = layout.and_then(|layout| layout.overlay()) {
            self.add("overlay", "Overlay", Value::Range(range));
        }
    }

    /// Notes of the reader that report a problem.
    fn damage(&mut self, image: &Executable) {
        // The notes of these readers explain the view and its addresses.
        if matches!(
            image.format,
            BinaryFormat::Te32
                | BinaryFormat::Te64
                | BinaryFormat::TeUnknown
                | BinaryFormat::Nlm
                | BinaryFormat::Dsk
                | BinaryFormat::Lan
        ) {
            return;
        }
        for note in &image.notes {
            // A long table that is cut in the structure list has no effect here.
            if ![LINEAR_SCOPE_NOTE, MACHO_SCOPE_NOTE].contains(&note.as_str())
                && !note.contains("structure record limit")
            {
                self.note(note);
            }
        }
    }
}

/// The bytes of a range, up to `limit`. `None` when they cannot be read.
fn read<S: ByteSource>(
    document: &mut Document<S>,
    range: FileRange,
    limit: usize,
) -> Option<Vec<u8>> {
    let mut bytes = vec![0; usize::try_from(range.len).unwrap_or(limit).min(limit)];
    let count = document.read_at(range.offset, &mut bytes).ok()?;
    (count == bytes.len()).then_some(bytes)
}

/// The text before the first zero byte.
fn c_string(bytes: &[u8]) -> String {
    let end = bytes.iter().position(|&byte| byte == 0);
    file_text(&bytes[..end.unwrap_or(bytes.len())])
}

/// Seconds since 1970 as a date and time in UTC.
fn utc(seconds: u32) -> String {
    let (days, time) = (seconds / 86_400, seconds % 86_400);
    let (year, month, day) = crate::magic::format::civil(days.into());
    format!(
        "{year}-{:02}-{day:02} {:02}:{:02}:{:02} UTC",
        month + 1,
        time / 3600,
        time / 60 % 60,
        time % 60
    )
}
