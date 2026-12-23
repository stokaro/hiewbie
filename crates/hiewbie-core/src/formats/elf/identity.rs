//! How an ELF file was linked, and what its notes say about its origin.

use super::dynamic::{DT_NEEDED, DynamicMetadata};
use super::sections::SectionFacts;
use crate::formats::{Endian, Executable, FormatError, MAX_FORMAT_READ_BYTES, Reader, u32_at};
use crate::{ByteSource, Document};

const MAX_NOTES: usize = 256;
/// More of one note section or segment stays unread.
const MAX_NOTE_BYTES: u64 = 256 * 1024;
const MAX_INTERPRETER_BYTES: u64 = 4096;

const ET_REL: u64 = 1;
const ET_EXEC: u64 = 2;
const ET_DYN: u64 = 3;
const PT_DYNAMIC: u32 = 2;
const PT_INTERP: u32 = 3;
const PT_NOTE: u32 = 4;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum Linking {
    Dynamic,
    Static,
    /// A program that relocates itself and needs no other file.
    StaticPie,
    /// The file has no program headers that could tell.
    Unknown,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) enum Note {
    BuildId(Vec<u8>),
    GoBuildId(String),
    /// The system and its lowest version, such as `GNU/Linux 3.2.0`.
    System(String),
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct Identity {
    /// Absent for an object file.
    pub linking: Option<Linking>,
    pub interpreter: Option<String>,
    pub notes: Vec<Note>,
    pub sections: Sections,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum Sections {
    /// The file has no section headers.
    None,
    /// The section headers cannot be read.
    Unavailable,
    Read {
        symbols: bool,
        debug_info: bool,
    },
}

impl Executable {
    /// Reads the linking details of an object file, a program or a library.
    pub(crate) fn elf_identity<S: ByteSource>(
        &self,
        document: &mut Document<S>,
    ) -> Result<Option<Identity>, FormatError> {
        let Some(kind @ (ET_REL | ET_EXEC | ET_DYN)) = self.header_value("ELF.Type") else {
            return Ok(None);
        };
        let mut reader = self.detail_reader(document)?;
        let mut identity = Identity {
            linking: (kind != ET_REL).then(|| self.linking()),
            interpreter: None,
            notes: Vec::new(),
            sections: match &self.elf_section_facts {
                Some(facts) => Sections::Read {
                    symbols: facts.symbol_table,
                    debug_info: facts.debug_info,
                },
                None if self.header_value("ELF.SectionHeaderCount") == Some(0) => Sections::None,
                None => Sections::Unavailable,
            },
        };
        if kind != ET_REL
            && let Some(program) = self.elf_programs.iter().find(|row| row.kind == PT_INTERP)
        {
            let length = program.file_size.min(MAX_INTERPRETER_BYTES);
            identity.interpreter = Some(match bytes(&mut reader, program.offset, length)? {
                Some(name) if name.first().is_some_and(|&byte| byte != 0) => text(&name),
                _ => "*empty*".into(),
            });
        }
        let mut notes = Notes {
            endian: self.endian,
            left: MAX_NOTES,
            found: Vec::new(),
        };
        if let Some(SectionFacts { notes: ranges, .. }) = &self.elf_section_facts {
            for &(offset, size) in ranges {
                notes.read(&mut reader, offset, size, 4)?;
            }
        } else {
            for program in self.elf_programs.iter().filter(|row| row.kind == PT_NOTE) {
                let alignment = if program.alignment == 8 { 8 } else { 4 };
                notes.read(&mut reader, program.offset, program.file_size, alignment)?;
            }
        }
        identity.notes = notes.found;
        Ok(Some(identity))
    }

    fn linking(&self) -> Linking {
        if self.elf_programs.is_empty() {
            return Linking::Unknown;
        }
        if !self.elf_programs.iter().any(|row| row.kind == PT_DYNAMIC) {
            return Linking::Static;
        }
        let needs_others = self.elf_programs.iter().any(|row| row.kind == PT_INTERP)
            || matches!(&self.elf_dynamic, Some(DynamicMetadata::Table(table))
                if table.tags.iter().any(|tag| tag.kind == DT_NEEDED));
        if self.is_elf_program() && !needs_others {
            Linking::StaticPie
        } else {
            Linking::Dynamic
        }
    }
}

impl Identity {
    /// The end of the line that describes an ELF file, as `file` words it.
    pub(crate) fn describe(&self) -> String {
        let linking = match self.linking {
            None => "",
            Some(Linking::Dynamic) => ", dynamically linked",
            Some(Linking::Static) => ", statically linked",
            Some(Linking::StaticPie) => ", static-pie linked",
            Some(Linking::Unknown) => ", no program header",
        };
        let interpreter = self.interpreter.as_ref();
        let interpreter =
            interpreter.map_or_else(String::new, |name| format!(", interpreter {name}"));
        let notes = self.notes.iter().map(Note::describe).collect::<String>();
        match self.sections {
            // The notes come from the program headers then, which are read first.
            Sections::None => format!("{notes}{linking}{interpreter}, no section header"),
            Sections::Unavailable => format!("{notes}{linking}{interpreter}"),
            Sections::Read {
                symbols,
                debug_info,
            } => {
                let debug = if debug_info { ", with debug_info" } else { "" };
                let stripped = if symbols || debug_info {
                    ", not stripped"
                } else {
                    ", stripped"
                };
                format!("{linking}{interpreter}{notes}{debug}{stripped}")
            }
        }
    }
}

impl Note {
    fn describe(&self) -> String {
        match self {
            Self::BuildId(id) => format!(", BuildID[{}]={}", hash_name(id), hex(id)),
            Self::GoBuildId(id) => format!(", Go BuildID={id}"),
            Self::System(name) => format!(", for {name}"),
        }
    }
}

fn hash_name(id: &[u8]) -> &'static str {
    match id.len() {
        8 => "xxHash",
        16 => "md5/uuid",
        20 => "sha1",
        _ => "unknown",
    }
}

pub(crate) fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}

/// The bytes that the file stores of a range, or `None` when it stores none.
fn bytes<S: ByteSource>(
    reader: &mut Reader<'_, S>,
    offset: u64,
    length: u64,
) -> Result<Option<Vec<u8>>, FormatError> {
    let length = length.min(reader.slice.len.saturating_sub(offset));
    let left = (MAX_FORMAT_READ_BYTES - reader.read_bytes) as u64;
    let mut bytes = vec![0; length.min(left) as usize];
    if bytes.is_empty() {
        return Ok(None);
    }
    reader.read_into(offset, &mut bytes)?;
    Ok(Some(bytes))
}

/// The text up to the first NUL byte.
fn text(bytes: &[u8]) -> String {
    let end = bytes.iter().position(|&byte| byte == 0);
    String::from_utf8_lossy(&bytes[..end.unwrap_or(bytes.len())]).into_owned()
}

struct Notes {
    endian: Endian,
    left: usize,
    found: Vec<Note>,
}

impl Notes {
    fn read<S: ByteSource>(
        &mut self,
        reader: &mut Reader<'_, S>,
        offset: u64,
        length: u64,
        alignment: usize,
    ) -> Result<(), FormatError> {
        let Some(bytes) = bytes(reader, offset, length.min(MAX_NOTE_BYTES))? else {
            return Ok(());
        };
        let word = |at: usize| u32_at(&bytes, at, self.endian);
        let mut at = 0;
        // Name size, description size and type, then the two parts.
        while self.left != 0 && bytes.len() - at >= 12 {
            self.left -= 1;
            let (name, length, kind) = (word(at) as usize, word(at + 4) as usize, word(at + 8));
            if name == 0 && length == 0 {
                break;
            }
            let start = at + 12;
            let Some(content) = start
                .checked_add(name)
                .and_then(|end| end.checked_next_multiple_of(alignment))
            else {
                break;
            };
            let Some(end) = content
                .checked_add(length)
                .filter(|&end| end <= bytes.len())
            else {
                break;
            };
            let name = bytes[start..start + name].split(|&byte| byte == 0).next();
            let note = self.interpret(name.unwrap_or_default(), kind, &bytes[content..end]);
            if let Some(note) = note
                && !self
                    .found
                    .iter()
                    .any(|found| std::mem::discriminant(found) == std::mem::discriminant(&note))
            {
                self.found.push(note);
            }
            match end.checked_next_multiple_of(alignment) {
                Some(next) if next <= bytes.len() => at = next,
                _ => break,
            }
        }
        Ok(())
    }

    fn interpret(&self, name: &[u8], kind: u32, content: &[u8]) -> Option<Note> {
        let word = |index: usize| u32_at(content, index * 4, self.endian);
        let version = |text: String| Some(Note::System(text));
        match (name, kind, content.len()) {
            (b"GNU", 3, 4..=20) => Some(Note::BuildId(content.to_vec())),
            (b"Go", 4, 1..=127) => Some(Note::GoBuildId(text(content))),
            (b"GNU", 1, 16) => {
                let system = match word(0) {
                    0 => "Linux",
                    1 => "Hurd",
                    2 => "Solaris",
                    3 => "kFreeBSD",
                    4 => "kNetBSD",
                    _ => "<unknown>",
                };
                version(format!("GNU/{system} {}.{}.{}", word(1), word(2), word(3)))
            }
            (b"FreeBSD", 1, 4) => version(format!("FreeBSD {}", freebsd(word(0)))),
            (b"NetBSD", 1, 4) => version(format!("NetBSD{}", netbsd(word(0)))),
            (b"OpenBSD", 1, 4) => version("OpenBSD".into()),
            (b"DragonFly", 1, 4) => {
                let value = word(0);
                version(format!(
                    "DragonFly {}.{}.{}",
                    value / 100_000,
                    value / 10_000 % 10,
                    value % 10_000
                ))
            }
            (b"Android", 1, 4..) => {
                let mut system = format!("Android {}", word(0));
                // Later NDK versions add their release and build number, 64
                // bytes each.
                if let Some(kit) = content.get(4..132) {
                    let (release, build) = kit.split_at(64);
                    system.push_str(&format!(
                        ", built by NDK {} ({})",
                        text(release),
                        text(build)
                    ));
                }
                version(system)
            }
            _ => None,
        }
    }
}

/// The release that a `__FreeBSD_version` number stands for. The number itself
/// follows in parentheses for a development branch, which has no release.
fn freebsd(value: u32) -> String {
    let digit = |unit: u32| value / unit % 10;
    let major = value / 100_000;
    let (release, patch, development) = match value {
        460_002 => return "4.6.2".into(),
        // Mmp000, and Mmpxxx between releases.
        0..460_100 => (
            format!("{major}.{}", digit(10_000)),
            digit(1_000),
            !value.is_multiple_of(1_000) || value.is_multiple_of(100_000),
        ),
        // Mmi0p0: the third digit counts on from the minor version.
        460_100..500_000 => (
            format!("{major}.{}", digit(10_000) + digit(1_000)),
            digit(10),
            digit(100) != 0,
        ),
        // Mmm0p0, with two digits for the major version from 10 on.
        _ => (
            format!("{major}.{}", value / 1_000 % 100),
            digit(10),
            digit(100) != 0 || value % 100_000 / 100 == 0,
        ),
    };
    let early = value < 460_100;
    match (patch, development) {
        (0, false) => release,
        (_, false) => format!("{release}.{patch}"),
        (1.., true) if early => format!("{release}.{patch} ({value})"),
        (_, true) => format!("{release} ({value})"),
    }
}

/// The release that a `__NetBSD_Version__` number stands for: MMmmrrpp00.
/// Older files hold a constant that names no release.
fn netbsd(value: u32) -> String {
    if value <= 100_000_000 {
        return String::new();
    }
    let part = |unit: u32| value / unit % 100;
    let (major, minor) = (value / 100_000_000, part(1_000_000));
    let (revision, patch) = (part(10_000), part(100));
    let mut release = format!(" {major}.{minor}");
    // The letters of the development versions ended with NetBSD 9.
    if major >= 9 {
        let patch = revision * 100 + patch;
        if patch != 0 {
            release.push_str(&format!(".{patch}"));
        }
    } else if revision != 0 {
        let letters = (revision - 1) / 26;
        release.extend(std::iter::repeat_n('Z', letters as usize));
        release.push(char::from(b'A' + ((revision - 1) % 26) as u8));
    } else if patch != 0 {
        release.push_str(&format!(".{patch}"));
    }
    release
}
