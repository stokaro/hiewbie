//! The alerts that HIEW 8.63 shows while it opens a damaged file, before its
//! first screen (UX register HDR-08 and the open alerts after it).
//!
//! Each condition is HIEW's, measured on files that were cut or changed one
//! field at a time; `docs/reference/hiew-8.63.md` records the measurements.
//! HIEW reads a byte past the end of the file as zero for these checks, and
//! so do they. A configuration that was not measured shows no alert, and a
//! walk that would need more than [`MAX_FORMAT_ENTRIES`] table entries stops
//! there without one.

use super::{FormatError, MAX_FORMAT_ENTRIES, Reader, dos, macho, pe};
use crate::ByteSource;

/// One alert of HIEW 8.63 on opening a file.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OpenAlert {
    /// The progress window that HIEW leaves above the alert, such as
    /// `Preparing resource...`.
    pub progress: Option<&'static str>,
    /// The alert's text, as HIEW spells it.
    pub message: String,
    /// What the alert is about, so that the parser's own message about it
    /// can follow on the status row.
    pub subject: OpenAlertSubject,
}

/// The part of a file that an [`OpenAlert`] is about.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OpenAlertSubject {
    /// The executable header and the tables that strict parsing checks.
    Header,
    /// The PE import directory.
    Import,
    /// The PE resource directory.
    Resource,
    /// The PE TLS directory.
    Tls,
    /// The ELF symbol and string tables.
    Symbols,
    /// The ELF section header table.
    Sections,
}

impl OpenAlert {
    fn new(subject: OpenAlertSubject, message: impl Into<String>) -> Self {
        Self {
            progress: None,
            message: message.into(),
            subject,
        }
    }

    fn during(
        subject: OpenAlertSubject,
        progress: &'static str,
        message: impl Into<String>,
    ) -> Self {
        Self {
            progress: Some(progress),
            message: message.into(),
            subject,
        }
    }
}

const PREPARING_IMPORT: &str = "Preparing import...";
const PREPARING_RESOURCE: &str = "Preparing resource...";

/// HIEW refuses a table whose buffer, with two spare bytes, would take more
/// than 16 MiB. Its 32-bit sum wraps.
const MEMORY_LIMIT: u32 = 0x100_0000;

fn needs_too_much(size: u32) -> bool {
    size.wrapping_add(2) > MEMORY_LIMIT
}

/// The thunks that one PE import check reads at most.
const MAX_THUNKS: usize = 4 * MAX_FORMAT_ENTRIES;

/// The little-endian value of `len` bytes at `at` of `bytes`, as HIEW reads
/// them: a byte past the end of the file is zero.
fn value(bytes: &[Option<u8>], at: usize, len: usize) -> u64 {
    bytes
        .get(at..at.saturating_add(len))
        .unwrap_or_default()
        .iter()
        .rev()
        .fold(0, |value, byte| (value << 8) | u64::from(byte.unwrap_or(0)))
}

fn read<S: ByteSource>(
    reader: &mut Reader<'_, S>,
    offset: u64,
    len: usize,
) -> Result<u64, FormatError> {
    Ok(value(&reader.stored(offset, len)?, 0, len))
}

fn word(value: u64) -> u32 {
    u32::try_from(value & 0xffff_ffff).unwrap_or(u32::MAX)
}

pub(super) fn alerts<S: ByteSource>(
    reader: &mut Reader<'_, S>,
) -> Result<Vec<OpenAlert>, FormatError> {
    match reader.magic()? {
        [b'M', b'Z', ..] | [b'Z', b'M', ..] => dos_alerts(reader),
        [0x7f, b'E', b'L', b'F'] => elf_alerts(reader),
        [0xce, 0xfa, 0xed, 0xfe] => thin_macho_alerts(reader, 0, 0x1c),
        [0xcf, 0xfa, 0xed, 0xfe] => thin_macho_alerts(reader, 0, 0x20),
        [0xca, 0xfe, 0xba, 0xbe] => universal_alerts(reader),
        _ => Ok(Vec::new()),
    }
}

fn dos_alerts<S: ByteSource>(reader: &mut Reader<'_, S>) -> Result<Vec<OpenAlert>, FormatError> {
    if reader.slice.len < 64 {
        return Ok(Vec::new());
    }
    let header = read(reader, 60, 4)?;
    if read(reader, header, 4)? == u64::from(u32::from_le_bytes(*b"PE\0\0")) {
        return pe_alerts(reader, header);
    }
    match dos::segmented_header(reader)? {
        Some((header, signature)) if &signature == b"NE" => ne_alerts(reader, header),
        _ => Ok(Vec::new()),
    }
}

fn pe_alerts<S: ByteSource>(
    reader: &mut Reader<'_, S>,
    header: u64,
) -> Result<Vec<OpenAlert>, FormatError> {
    let optional = header + 24;
    let magic = read(reader, optional, 2)?;
    if !matches!(magic, 0x10b | 0x20b) {
        // HIEW reads the file as MZ after this alert, and checks nothing else.
        return Ok(vec![OpenAlert::new(
            OpenAlertSubject::Header,
            format!("Unknow header magic: {magic:04X}"),
        )]);
    }
    let mut alerts = Vec::new();
    if pe::sections_count_strange(reader)? {
        alerts.push(OpenAlert::new(
            OpenAlertSubject::Header,
            pe::SECTIONS_COUNT_STRANGE,
        ));
    }
    let Some(image) = PeImage::read(reader, header, magic == 0x20b)? else {
        return Ok(alerts);
    };
    if image.imports_invalid(reader)? {
        alerts.push(OpenAlert::during(
            OpenAlertSubject::Import,
            PREPARING_IMPORT,
            "Import: Invalid data",
        ));
    }
    let resources = image.resource_errors(reader)?;
    for message in &resources.alerts {
        alerts.push(OpenAlert::during(
            OpenAlertSubject::Resource,
            PREPARING_RESOURCE,
            *message,
        ));
    }
    if resources.errors > 1 && resources.complete {
        alerts.push(OpenAlert::during(
            OpenAlertSubject::Resource,
            PREPARING_RESOURCE,
            format!("Read errors: {}", resources.errors),
        ));
    }
    if image.tls_unmapped() {
        alerts.push(OpenAlert::new(OpenAlertSubject::Tls, "Tls: Read error"));
    }
    Ok(alerts)
}

/// The parts of a PE that HIEW's open checks read: how it maps an RVA to the
/// file, and the data directories.
struct PeImage {
    wide: bool,
    len: u64,
    header_size: u32,
    /// `FileAlignment`; HIEW takes 200h for zero.
    alignment: u32,
    /// Each section's RVA, `SizeOfRawData` and `PointerToRawData`.
    sections: Vec<(u32, u32, u32)>,
    /// The RVA and size of each directory that `NumberOfRvaAndSizes` declares.
    directories: Vec<(u32, u32)>,
}

struct ResourceErrors {
    /// `Read error` at the first read error and `??? Extra level` at the
    /// first directory below the third level, in the order of the walk.
    alerts: Vec<&'static str>,
    errors: u32,
    /// Whether the walk read the whole tree within its bound.
    complete: bool,
}

impl PeImage {
    fn read<S: ByteSource>(
        reader: &mut Reader<'_, S>,
        header: u64,
        wide: bool,
    ) -> Result<Option<Self>, FormatError> {
        let coff = reader.stored(header + 4, 20)?;
        let count = value(&coff, 2, 2);
        let optional = header + 24;
        // Not measured: more sections than one walk reads.
        if count > MAX_FORMAT_ENTRIES as u64 {
            return Ok(None);
        }
        let fields = reader.stored(optional, if wide { 112 } else { 96 })?;
        let alignment = match word(value(&fields, 36, 4)) {
            0 => 0x200,
            alignment => alignment,
        };
        let declared = value(&fields, if wide { 108 } else { 92 }, 4).min(16);
        let table = optional + value(&coff, 16, 2);
        let rows = reader.stored(table, usize::try_from(count * 40).unwrap_or(0))?;
        let sections = rows
            .chunks(40)
            .map(|row| {
                (
                    word(value(row, 12, 4)),
                    word(value(row, 16, 4)),
                    word(value(row, 20, 4)),
                )
            })
            .collect();
        let start = optional + if wide { 112 } else { 96 };
        let entries = reader.stored(start, usize::try_from(declared * 8).unwrap_or(0))?;
        let directories = entries
            .chunks(8)
            .map(|entry| (word(value(entry, 0, 4)), word(value(entry, 4, 4))))
            .collect();
        Ok(Some(Self {
            wide,
            len: reader.slice.len,
            header_size: word(value(&fields, 60, 4)),
            alignment,
            sections,
            directories,
        }))
    }

    fn directory(&self, index: usize) -> Option<(u32, u32)> {
        self.directories.get(index).copied()
    }

    /// The file offset of `rva` as HIEW maps it, or `None` when it maps
    /// past the end of the file or to no section. An RVA below
    /// `SizeOfHeaders` is its own offset. Otherwise the last section in the
    /// table that starts at or below the RVA holds it when the RVA is inside
    /// the section's raw size rounded up to `FileAlignment`; the virtual size
    /// plays no part, and the raw pointer is rounded down.
    fn file_offset(&self, rva: u32) -> Option<u64> {
        let offset = if rva < self.header_size {
            u64::from(rva)
        } else {
            let &(start, size, raw) = self
                .sections
                .iter()
                .rev()
                .find(|(start, ..)| *start <= rva)?;
            let mask = !(self.alignment - 1);
            let extent = size.wrapping_add(self.alignment - 1) & mask;
            let delta = rva - start;
            if delta >= extent {
                return None;
            }
            u64::from(raw & mask) + u64::from(delta)
        };
        (offset < self.len).then_some(offset)
    }

    /// Whether HIEW shows `Import: Invalid data`. A nonzero import RVA must
    /// map. Each descriptor up to one without a name reads its thunks from
    /// `OriginalFirstThunk` when that maps, else from `FirstThunk`, which
    /// must then map; each thunk that is not an ordinal needs a hint and name
    /// RVA that maps. A table that ends past the end of the file reads as
    /// zero, which ends it. A bound address table plays no part.
    fn imports_invalid<S: ByteSource>(
        &self,
        reader: &mut Reader<'_, S>,
    ) -> Result<bool, FormatError> {
        let Some((rva, _)) = self.directory(1) else {
            return Ok(false);
        };
        if rva == 0 {
            return Ok(false);
        }
        let Some(table) = self.file_offset(rva) else {
            return Ok(true);
        };
        let (step, ordinal) = if self.wide {
            (8, 1 << 63)
        } else {
            (4, 1 << 31)
        };
        let mut budget = MAX_THUNKS;
        for index in 0..MAX_FORMAT_ENTRIES as u64 {
            let descriptor = reader.stored(table + 20 * index, 20)?;
            if value(&descriptor, 12, 4) == 0 {
                return Ok(false);
            }
            // The lookup table when it maps, else the address table.
            let Some(mut at) = [value(&descriptor, 0, 4), value(&descriptor, 16, 4)]
                .into_iter()
                .find_map(|list| (list != 0).then(|| self.file_offset(word(list))).flatten())
            else {
                return Ok(true);
            };
            let mut end = false;
            while !end {
                let chunk = budget.min(64);
                if chunk == 0 {
                    return Ok(false);
                }
                let thunks = reader.stored(at, chunk * step)?;
                for thunk in thunks.chunks(step) {
                    budget -= 1;
                    let thunk = value(thunk, 0, step);
                    if thunk == 0 {
                        end = true;
                        break;
                    }
                    if thunk & ordinal == 0 && self.file_offset(word(thunk & 0x7fff_ffff)).is_none()
                    {
                        return Ok(true);
                    }
                }
                at += (chunk * step) as u64;
            }
        }
        Ok(false)
    }

    /// The alerts of HIEW's resource walk. The root must map. Each directory
    /// needs its 16-byte header and all its entries stored; a name or data
    /// entry needs its first byte stored. HIEW walks three levels; a
    /// fourth-level directory that it can read is an extra level, which is
    /// not a read error and is reported once.
    fn resource_errors<S: ByteSource>(
        &self,
        reader: &mut Reader<'_, S>,
    ) -> Result<ResourceErrors, FormatError> {
        let mut walk = ResourceWalk {
            root: 0,
            len: self.len,
            errors: 0,
            extra_level: false,
            alerts: Vec::new(),
            entries: 0,
            truncated: false,
        };
        let Some((rva, size)) = self.directory(2) else {
            return Ok(walk.result());
        };
        if rva == 0 || size == 0 {
            return Ok(walk.result());
        }
        let Some(root) = self.file_offset(rva) else {
            walk.error();
            return Ok(walk.result());
        };
        walk.root = root;
        walk.directory(reader, 0, 1)?;
        Ok(walk.result())
    }

    /// Whether HIEW shows `Tls: Read error`: a TLS directory with a size
    /// whose RVA does not map. Its contents play no part.
    fn tls_unmapped(&self) -> bool {
        self.directory(9)
            .is_some_and(|(rva, size)| size != 0 && self.file_offset(rva).is_none())
    }
}

struct ResourceWalk {
    root: u64,
    len: u64,
    errors: u32,
    extra_level: bool,
    alerts: Vec<&'static str>,
    entries: usize,
    /// Whether the walk stopped at its bound.
    truncated: bool,
}

impl ResourceWalk {
    const HIGH: u64 = 0x8000_0000;
    /// HIEW reads the directory that a third-level entry names and stops
    /// there.
    const EXTRA_LEVEL: u8 = 4;

    fn result(self) -> ResourceErrors {
        ResourceErrors {
            alerts: self.alerts,
            errors: self.errors,
            complete: !self.truncated,
        }
    }

    fn error(&mut self) {
        self.errors += 1;
        if self.errors == 1 {
            self.alerts.push("Read error");
        }
    }

    fn directory<S: ByteSource>(
        &mut self,
        reader: &mut Reader<'_, S>,
        relative: u64,
        level: u8,
    ) -> Result<(), FormatError> {
        let at = self.root + relative;
        if at + 16 > self.len {
            self.error();
            return Ok(());
        }
        let header = reader.stored(at, 16)?;
        let count = value(&header, 12, 2) + value(&header, 14, 2);
        if at + 16 + 8 * count > self.len {
            self.error();
            return Ok(());
        }
        if level == Self::EXTRA_LEVEL {
            if !self.extra_level {
                self.extra_level = true;
                self.alerts.push("??? Extra level");
            }
            return Ok(());
        }
        let left = MAX_FORMAT_ENTRIES - self.entries;
        let count = match usize::try_from(count) {
            Ok(count) if count <= left => count,
            _ => {
                self.truncated = true;
                left
            }
        };
        self.entries += count;
        let entries = reader.stored(at + 16, 8 * count)?;
        for entry in entries.chunks(8) {
            let name = value(entry, 0, 4);
            let target = value(entry, 4, 4);
            if name & Self::HIGH != 0 && self.root + (name & !Self::HIGH) >= self.len {
                self.error();
            }
            if target & Self::HIGH == 0 {
                if self.root + target >= self.len {
                    self.error();
                }
            } else {
                self.directory(reader, target & !Self::HIGH, level + 1)?;
            }
        }
        Ok(())
    }
}

/// HIEW's `Invalid phentsize` or `Invalid shentsize`, else its `Symbol
/// section N load failed` and its memory alerts, for a little-endian ELF. Each relocation section with a nonzero `sh_info`, in
/// table order, loads its symbol table (`sh_link`, or section 0 when the
/// relocation section is empty or starts past the end of the file) and that
/// table's string table. A table fails when its index is out of range, its
/// size is zero, its buffer is too large, or it starts past the end of the
/// file. Only the first failure shows.
fn elf_alerts<S: ByteSource>(reader: &mut Reader<'_, S>) -> Result<Vec<OpenAlert>, FormatError> {
    let ident = reader.stored(4, 2)?;
    let wide = match (ident[0], ident[1]) {
        (Some(1), Some(1)) => false,
        (Some(2), Some(1)) => true,
        _ => return Ok(Vec::new()),
    };
    let header = reader.stored(0, if wide { 0x40 } else { 0x34 })?;
    let (table, program_size, size, count) = if wide {
        (
            value(&header, 0x28, 8),
            value(&header, 0x36, 2),
            value(&header, 0x3a, 2),
            value(&header, 0x3c, 2),
        )
    } else {
        (
            value(&header, 0x20, 4),
            value(&header, 0x2a, 2),
            value(&header, 0x2e, 2),
            value(&header, 0x30, 2),
        )
    };
    // HIEW checks the program header entry size first, whatever the program
    // header count, and reads the file as raw data after `Invalid
    // phentsize`.
    let (program_entry, section_entry) = super::elf::entry_sizes(wide);
    if program_size != 0 && program_size != program_entry as u64 {
        return Ok(vec![OpenAlert::new(
            OpenAlertSubject::Header,
            "Invalid phentsize",
        )]);
    }
    // A size of zero stands for the size of the class, whatever the section
    // count and offset. HIEW reads the file as raw data after `Invalid
    // shentsize` and checks no symbol table.
    let expected = section_entry as u64;
    let size = match size {
        0 => expected,
        size if size == expected => size,
        _ => {
            return Ok(vec![OpenAlert::new(
                OpenAlertSubject::Sections,
                "Invalid shentsize",
            )]);
        }
    };
    if count > MAX_FORMAT_ENTRIES as u64 {
        return Ok(Vec::new());
    }
    let size = usize::try_from(size).unwrap_or(0);
    let rows = reader.stored(table, usize::try_from(count).unwrap_or(0) * size)?;
    let sections: Vec<ElfSection> = rows
        .chunks(size)
        .map(|row| ElfSection::read(row, wide))
        .collect();
    let len = reader.slice.len;
    let load = |index: u64| -> Load {
        let Some(section) = usize::try_from(index)
            .ok()
            .and_then(|index| sections.get(index))
        else {
            return Load::Failed;
        };
        if section.size == 0 {
            Load::Failed
        } else if needs_too_much(section.size) {
            Load::OutOfMemory
        } else if section.offset >= len {
            Load::Failed
        } else {
            Load::Loaded
        }
    };
    for section in &sections {
        if !matches!(section.kind, 4 | 9) || section.info == 0 {
            continue;
        }
        let symbols = if section.size == 0 || section.offset >= len {
            0
        } else {
            section.link
        };
        let mut alerts = Vec::new();
        match load(symbols) {
            Load::Loaded => {
                let strings = usize::try_from(symbols)
                    .ok()
                    .and_then(|index| sections.get(index))
                    .map_or(0, |table| table.link);
                match load(strings) {
                    Load::Loaded => continue,
                    Load::OutOfMemory => alerts.push(OpenAlert::new(
                        OpenAlertSubject::Symbols,
                        "StrTbl: not enough memory",
                    )),
                    Load::Failed => {}
                }
            }
            Load::OutOfMemory => alerts.push(OpenAlert::new(
                OpenAlertSubject::Symbols,
                "SymTbl: not enough memory",
            )),
            Load::Failed => {}
        }
        alerts.push(OpenAlert::new(
            OpenAlertSubject::Symbols,
            format!("Symbol section {symbols} load failed"),
        ));
        return Ok(alerts);
    }
    Ok(Vec::new())
}

enum Load {
    Loaded,
    Failed,
    OutOfMemory,
}

struct ElfSection {
    kind: u64,
    offset: u64,
    /// The low 32 bits of `sh_size`, as HIEW takes it.
    size: u32,
    link: u64,
    info: u64,
}

impl ElfSection {
    fn read(row: &[Option<u8>], wide: bool) -> Self {
        let kind = value(row, 4, 4);
        if wide {
            Self {
                kind,
                offset: value(row, 0x18, 8),
                size: word(value(row, 0x20, 8)),
                link: value(row, 0x28, 4),
                info: value(row, 0x2c, 4),
            }
        } else {
            Self {
                kind,
                offset: value(row, 0x10, 4),
                size: word(value(row, 0x14, 4)),
                link: value(row, 0x18, 4),
                info: value(row, 0x1c, 4),
            }
        }
    }
}

/// HIEW's `Segment table: Read error`: an NE header that declares segments
/// whose last table row starts past the end of the file.
fn ne_alerts<S: ByteSource>(
    reader: &mut Reader<'_, S>,
    header: u64,
) -> Result<Vec<OpenAlert>, FormatError> {
    let fields = reader.stored(header + 0x1c, 8)?;
    // Not measured: a header cut before these fields.
    if fields[..2].contains(&None) || fields[6..].contains(&None) {
        return Ok(Vec::new());
    }
    let count = value(&fields, 0, 2);
    let table = value(&fields, 6, 2);
    Ok(
        (count > 0 && header + table + 8 * (count - 1) >= reader.slice.len)
            .then(|| OpenAlert::new(OpenAlertSubject::Header, "Segment table: Read error"))
            .into_iter()
            .collect(),
    )
}

/// HIEW's load command alerts for the little-endian thin Mach-O header at
/// `start`, whose header takes `header` bytes. `sizeofcmds` must leave room
/// for its buffer; the walk then stops at a command whose header does not fit
/// in `sizeofcmds` or whose size is zero, and alerts at a command that ends
/// past `sizeofcmds`. HIEW does not compare `sizeofcmds` with the file, and
/// reads a command past its end as zero.
fn thin_macho_alerts<S: ByteSource>(
    reader: &mut Reader<'_, S>,
    start: u64,
    header: u64,
) -> Result<Vec<OpenAlert>, FormatError> {
    let fields = reader.stored(start + 16, 8)?;
    let count = word(value(&fields, 0, 4));
    let size = word(value(&fields, 4, 4));
    if needs_too_much(size) {
        return Ok(vec![OpenAlert::new(
            OpenAlertSubject::Header,
            "LoadCommands not enough memory",
        )]);
    }
    let buffer = u64::from(size.wrapping_add(2));
    let size = u64::from(size);
    let mut offset = 0u64;
    let limit = u32::try_from(MAX_FORMAT_ENTRIES).unwrap_or(u32::MAX);
    for index in 0..count.min(limit) {
        if offset + 8 > size {
            break;
        }
        let out = || {
            vec![OpenAlert::new(
                OpenAlertSubject::Header,
                format!("LC index {index} out sizeofcmds"),
            )]
        };
        // `sizeofcmds` FFFFFFFEh and FFFFFFFFh wrap to a buffer of a byte
        // or two.
        if offset + 8 > buffer {
            return Ok(out());
        }
        let command = read(reader, start + header + offset + 4, 4)?;
        if command == 0 {
            break;
        }
        let end = (offset + command) & 0xffff_ffff;
        if end > size {
            return Ok(out());
        }
        offset = end;
    }
    Ok(Vec::new())
}

/// HIEW's `FatArch: not enough memory` for a universal Mach-O whose member
/// table would take more than its buffer. A Java class file shares the
/// magic and is left alone (UX register MACHO-03).
fn universal_alerts<S: ByteSource>(
    reader: &mut Reader<'_, S>,
) -> Result<Vec<OpenAlert>, FormatError> {
    if macho::is_java_class(reader)? {
        return Ok(Vec::new());
    }
    let count = reader.stored(4, 4)?;
    let count = count.iter().fold(0u32, |value, byte| {
        (value << 8) | u32::from(byte.unwrap_or(0))
    });
    Ok(needs_too_much(count.wrapping_mul(20))
        .then(|| OpenAlert::new(OpenAlertSubject::Header, "FatArch: not enough memory"))
        .into_iter()
        .collect())
}

/// HIEW's alert when Enter picks member `index` of a universal Mach-O. HIEW
/// needs 80h bytes after the member's offset, then a little-endian thin
/// Mach-O header with sound load commands (UX register MACHO-04, MACHO-05,
/// HDR-18 and HDR-19). HIEW also refuses a big-endian member and every CPU
/// but x86 and x86-64; hiewbie reads those, so they show no alert
/// (MACHO-05 and MACHO-06).
pub(super) fn member_alert<S: ByteSource>(
    reader: &mut Reader<'_, S>,
    index: u64,
) -> Result<Option<OpenAlert>, FormatError> {
    if reader.magic()? != [0xca, 0xfe, 0xba, 0xbe] || macho::is_java_class(reader)? {
        return Ok(None);
    }
    let big = |bytes: &[Option<u8>], at: usize| {
        bytes
            .get(at..at + 4)
            .unwrap_or_default()
            .iter()
            .fold(0u64, |value, byte| {
                (value << 8) | u64::from(byte.unwrap_or(0))
            })
    };
    let count = big(&reader.stored(4, 4)?, 0);
    if index >= count {
        return Ok(None);
    }
    let row = reader.stored(8 + 20 * index, 20)?;
    let offset = big(&row, 8);
    if offset + 0x80 >= reader.slice.len {
        return Ok(Some(OpenAlert::new(
            OpenAlertSubject::Header,
            "Offset out file",
        )));
    }
    let header = match word(read(reader, offset, 4)?) {
        0xfeed_face => 0x1c,
        0xfeed_facf => 0x20,
        0xcefa_edfe | 0xcffa_edfe => return Ok(None),
        magic => {
            return Ok(Some(OpenAlert::new(
                OpenAlertSubject::Header,
                format!("Macho magic {magic:08X} is not support"),
            )));
        }
    };
    Ok(thin_macho_alerts(reader, offset, header)?
        .into_iter()
        .next())
}
