//! Editable PE header rows and a section-table working copy.
//!
//! The rows follow the HIEW 8.63 header editor order. Both models only plan
//! byte changes: a [`PeReview`] records the bytes each change replaces, and
//! the editor stages it as one undoable transaction after checking them.

use super::{BinaryFormat, Executable};
use crate::document::DocumentRevision;
use crate::{ByteSource, Document, Error, FileOffset, MAX_READ_BYTES};

/// The size of one stored section header.
pub const SECTION_ENTRY_SIZE: usize = 40;

/// The largest file alignment that the PE format allows.
const MAX_FILE_ALIGNMENT: u32 = 0x1_0000;

/// The most header bytes that repeated expansions insert.
const MAX_EXPANSION: u32 = 0x10_0000;

/// How a row is shown and which editor it opens.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum PeFieldKind {
    Number,
    Machine,
    Subsystem,
    /// A bit set that the bits editor changes.
    Flags,
    /// An eight-byte section name.
    Name,
    /// The optional header checksum; Edit calculates it.
    Checksum,
    /// A DOS size word, `Bytes on last page` or `Pages in file`; Edit
    /// calculates both from the file length.
    DosSize,
    /// A number that HIEW 8.63 shows with a name and edits from a name list.
    Choice(Choice),
}

/// The name lists of the non-PE header lists of HIEW 8.63.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Choice {
    ElfClass,
    ElfData,
    ElfType,
    ElfMachine,
    LinearCpu,
    LinearOs,
    NeOs,
    NetwareType,
}

/// One header field, little-endian unless its values say otherwise.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct PeField {
    pub offset: FileOffset,
    pub width: u8,
    pub label: &'static str,
    pub kind: PeFieldKind,
}

impl PeField {
    #[must_use]
    pub const fn maximum(self) -> u64 {
        match self.width {
            1 => u8::MAX as u64,
            2 => u16::MAX as u64,
            4 => u32::MAX as u64,
            _ => u64::MAX,
        }
    }
}

type Row = (u64, u8, &'static str, PeFieldKind);

const NUMBER: PeFieldKind = PeFieldKind::Number;
const FLAGS: PeFieldKind = PeFieldKind::Flags;

// Offsets are relative to the PE signature.
const COFF_ROWS: [Row; 16] = [
    (0x00, 4, "Signature", NUMBER),
    (0x04, 2, "Machine", PeFieldKind::Machine),
    (0x06, 2, "Count of sections", NUMBER),
    (0x08, 4, "TimeStamp", NUMBER),
    (0x0c, 4, "Symbol table offset", NUMBER),
    (0x10, 4, "Symbol table count", NUMBER),
    (0x14, 2, "Size of optional header", NUMBER),
    (0x16, 2, "Characteristics", FLAGS),
    (0x18, 2, "Magic optional header", NUMBER),
    (0x1a, 1, "Linker version major", NUMBER),
    (0x1b, 1, "Linker version minor", NUMBER),
    (0x1c, 4, "Size of code", NUMBER),
    (0x20, 4, "Size of init data", NUMBER),
    (0x24, 4, "Size of uninit data", NUMBER),
    (0x28, 4, "Entry point", NUMBER),
    (0x2c, 4, "Base of code", NUMBER),
];

const PE32_BASE: [Row; 2] = [
    (0x30, 4, "Base of data", NUMBER),
    (0x34, 4, "Image base", NUMBER),
];

const PE64_BASE: [Row; 1] = [(0x30, 8, "Image base", NUMBER)];

const LAYOUT_ROWS: [Row; 14] = [
    (0x38, 4, "Section alignment", NUMBER),
    (0x3c, 4, "File alignment", NUMBER),
    (0x40, 2, "OS version major", NUMBER),
    (0x42, 2, "OS version minor", NUMBER),
    (0x44, 2, "Image version major", NUMBER),
    (0x46, 2, "Image version minor", NUMBER),
    (0x48, 2, "Subsystem version major", NUMBER),
    (0x4a, 2, "Subsystem version minor", NUMBER),
    (0x4c, 4, "Win32 version", NUMBER),
    (0x50, 4, "Size of image", NUMBER),
    (0x54, 4, "Size of header", NUMBER),
    (0x58, 4, "Checksum", PeFieldKind::Checksum),
    (0x5c, 2, "Subsystem", PeFieldKind::Subsystem),
    (0x5e, 2, "DLL flag", FLAGS),
];

const PE32_TAIL: [Row; 6] = [
    (0x60, 4, "Stack allocation", NUMBER),
    (0x64, 4, "Stack commit", NUMBER),
    (0x68, 4, "Heap allocation", NUMBER),
    (0x6c, 4, "Heap commit", NUMBER),
    (0x70, 4, "Loader flag", FLAGS),
    (0x74, 4, "Number of dirs", NUMBER),
];

const PE64_TAIL: [Row; 6] = [
    (0x60, 8, "Stack allocation", NUMBER),
    (0x68, 8, "Stack commit", NUMBER),
    (0x70, 8, "Heap allocation", NUMBER),
    (0x78, 8, "Heap commit", NUMBER),
    (0x80, 4, "Loader flag", FLAGS),
    (0x84, 4, "Number of dirs", NUMBER),
];

// Offsets are relative to the section header.
const SECTION_ROWS: [Row; 10] = [
    (0x00, 8, "Name", PeFieldKind::Name),
    (0x08, 4, "Virtual size", NUMBER),
    (0x0c, 4, "Virtual address", NUMBER),
    (0x10, 4, "Physical size", NUMBER),
    (0x14, 4, "Physical offset", NUMBER),
    (0x18, 4, "Relocations", NUMBER),
    (0x1c, 4, "Linenumbers", NUMBER),
    (0x20, 2, "Relocations count", NUMBER),
    (0x22, 2, "Linenumbers count", NUMBER),
    (0x24, 4, "Attributes", FLAGS),
];

// Offsets are relative to the DOS header, in HIEW 8.63's OldHdr editor order.
const DOS_ROWS: [Row; 15] = [
    (0x00, 2, "Signature", NUMBER),
    (0x02, 2, "Bytes on last page", PeFieldKind::DosSize),
    (0x04, 2, "Pages in file", PeFieldKind::DosSize),
    (0x06, 2, "Relocations count", NUMBER),
    (0x08, 2, "Paragraphs in header", NUMBER),
    (0x0a, 2, "Minimum memory", NUMBER),
    (0x0c, 2, "Maximum memory", NUMBER),
    (0x0e, 2, "SS", NUMBER),
    (0x10, 2, "SP", NUMBER),
    (0x12, 2, "Checksum", NUMBER),
    (0x14, 2, "IP", NUMBER),
    (0x16, 2, "CS", NUMBER),
    (0x18, 2, "Relocations table address", NUMBER),
    (0x1a, 2, "Overlay number", NUMBER),
    (0x3c, 4, "NewExe offset", NUMBER),
];

/// The span of the DOS header rows, from `e_magic` to the end of `e_lfanew`.
pub const DOS_HEADER_SIZE: u64 = 0x40;

const fn choice(choice: Choice) -> PeFieldKind {
    PeFieldKind::Choice(choice)
}

/// The identification rows of the ELF header list of HIEW 8.63 F3. The
/// address-sized rows follow at the offsets of each class.
const ELF_IDENT_ROWS: [Row; 6] = [
    (0x00, 4, "Signature", NUMBER),
    (0x04, 1, "File class", choice(Choice::ElfClass)),
    (0x05, 1, "Data encoding", choice(Choice::ElfData)),
    (0x06, 1, "File version", NUMBER),
    (0x10, 2, "Type", choice(Choice::ElfType)),
    (0x12, 2, "Machine", choice(Choice::ElfMachine)),
];

const ELF32_ROWS: [Row; 11] = [
    (0x14, 4, "Module version", NUMBER),
    (0x18, 4, "Entry point", NUMBER),
    (0x1c, 4, "Program header table", NUMBER),
    (0x20, 4, "Section header table", NUMBER),
    (0x24, 4, "Module flags", FLAGS),
    (0x28, 2, "Size of header", NUMBER),
    (0x2a, 2, "Program header table entry size", NUMBER),
    (0x2c, 2, "Program header table entry count", NUMBER),
    (0x2e, 2, "Section header table entry size", NUMBER),
    (0x30, 2, "Section header table entry count", NUMBER),
    (0x32, 2, "String table index", NUMBER),
];

const ELF64_ROWS: [Row; 11] = [
    (0x14, 4, "Module version", NUMBER),
    (0x18, 8, "Entry point", NUMBER),
    (0x20, 8, "Program header table", NUMBER),
    (0x28, 8, "Section header table", NUMBER),
    (0x30, 4, "Module flags", FLAGS),
    (0x34, 2, "Size of header", NUMBER),
    (0x36, 2, "Program header table entry size", NUMBER),
    (0x38, 2, "Program header table entry count", NUMBER),
    (0x3a, 2, "Section header table entry size", NUMBER),
    (0x3c, 2, "Section header table entry count", NUMBER),
    (0x3e, 2, "String table index", NUMBER),
];

/// The rows that F3 opens in the directory table of HIEW 8.63.
const DIRECTORY_ROWS: [Row; 2] = [(0x00, 4, "RVA", NUMBER), (0x04, 4, "Size", NUMBER)];

/// The Mach-O header list of HIEW 8.63 F3. It starts after the magic; only
/// a 64-bit header has the reserved word.
const MACHO_ROWS: [Row; 7] = [
    (0x04, 4, "CPU type", NUMBER),
    (0x08, 4, "Machine", NUMBER),
    (0x0c, 4, "Type", NUMBER),
    (0x10, 4, "Load Commands count", NUMBER),
    (0x14, 4, "Load Commands size", NUMBER),
    (0x18, 4, "Module flags", FLAGS),
    (0x1c, 4, "(reserved)", NUMBER),
];

/// The NE header list of HIEW 8.63 F3, from the NE signature.
const NE_ROWS: [Row; 34] = [
    (0x00, 2, "Signature", NUMBER),
    (0x02, 1, "Linker version major", NUMBER),
    (0x03, 1, "Linker version minor", NUMBER),
    (0x04, 2, "Entry table", NUMBER),
    (0x06, 2, "Bytes in Entry Table", NUMBER),
    (0x08, 4, "Checksum", NUMBER),
    (0x0c, 1, "Program flags", FLAGS),
    (0x0d, 1, "Applications flags", FLAGS),
    (0x0e, 2, "Automatic data seg.number", NUMBER),
    (0x10, 2, "Heap allocation", NUMBER),
    (0x12, 2, "Stack allocation", NUMBER),
    (0x14, 2, "IP", NUMBER),
    (0x16, 2, "CS", NUMBER),
    (0x18, 2, "SP", NUMBER),
    (0x1a, 2, "SS", NUMBER),
    (0x1c, 2, "Count of file segments", NUMBER),
    (0x1e, 2, "Entries in Module Reference", NUMBER),
    (0x20, 2, "Size of non-res.name", NUMBER),
    (0x22, 2, "Segment table", NUMBER),
    (0x24, 2, "Resource table", NUMBER),
    (0x26, 2, "Resident Names", NUMBER),
    (0x28, 2, "Module Reference", NUMBER),
    (0x2a, 2, "Imported Names", NUMBER),
    (0x2c, 4, "Non-resident Names", NUMBER),
    (0x30, 2, "Count of moveable entries", NUMBER),
    (0x32, 2, "Segment alignment shift", NUMBER),
    (0x34, 2, "Count of resources", NUMBER),
    (0x36, 1, "OS type", choice(Choice::NeOs)),
    (0x37, 1, "Other flags", FLAGS),
    (0x38, 2, "Gangload area offset", NUMBER),
    (0x3a, 2, "Gangload area length", NUMBER),
    (0x3c, 2, "Minimum code swap", NUMBER),
    (0x3e, 1, "Expected Windows version minor", NUMBER),
    (0x3f, 1, "Expected Windows version major", NUMBER),
];

/// The LE and LX header list of HIEW 8.63 F3, from the signature.
const LINEAR_ROWS: [Row; 47] = [
    (0x00, 2, "Signature", NUMBER),
    (0x02, 1, "Byte ordering", NUMBER),
    (0x03, 1, "Word ordering", NUMBER),
    (0x04, 4, "Format level", NUMBER),
    (0x08, 2, "CPU type", choice(Choice::LinearCpu)),
    (0x0a, 2, "OS type", choice(Choice::LinearOs)),
    (0x0c, 4, "Module version", NUMBER),
    (0x10, 4, "Module flags", FLAGS),
    (0x14, 4, "Page count", NUMBER),
    (0x18, 4, "CS", NUMBER),
    (0x1c, 4, "Starting EIP", NUMBER),
    (0x20, 4, "SS", NUMBER),
    (0x24, 4, "Starting ESP", NUMBER),
    (0x28, 4, "Page size", NUMBER),
    (0x2c, 4, "Page offset shift/Bytes on last page", NUMBER),
    (0x30, 4, "Fixup section size", NUMBER),
    (0x34, 4, "Fixup checksum", NUMBER),
    (0x38, 4, "Loader section size", NUMBER),
    (0x3c, 4, "Loader checksum", NUMBER),
    (0x40, 4, "Object table", NUMBER),
    (0x44, 4, "Object table count", NUMBER),
    (0x48, 4, "Object page", NUMBER),
    (0x4c, 4, "Object iterat", NUMBER),
    (0x50, 4, "Resource table", NUMBER),
    (0x54, 4, "Count of resources", NUMBER),
    (0x58, 4, "Resident Names", NUMBER),
    (0x5c, 4, "Entry table", NUMBER),
    (0x60, 4, "Directives", NUMBER),
    (0x64, 4, "Number of directive", NUMBER),
    (0x68, 4, "Fixup page", NUMBER),
    (0x6c, 4, "Fixup records", NUMBER),
    (0x70, 4, "Import module", NUMBER),
    (0x74, 4, "Number of module", NUMBER),
    (0x78, 4, "Import proc", NUMBER),
    (0x7c, 4, "PerPageSum", NUMBER),
    (0x80, 4, "Data pages offset", NUMBER),
    (0x84, 4, "Number preload pages", NUMBER),
    (0x88, 4, "Non-resident Names", NUMBER),
    (0x8c, 4, "Size of non-res.name", NUMBER),
    (0x90, 4, "NonRes checksum", NUMBER),
    (0x94, 4, "Auto data", NUMBER),
    (0x98, 4, "Debug info", NUMBER),
    (0x9c, 4, "Debug length", NUMBER),
    (0xa0, 4, "Instance in preload", NUMBER),
    (0xa4, 4, "Instance in demand", NUMBER),
    (0xa8, 4, "Heap allocation", NUMBER),
    (0xac, 4, "Stack allocation", NUMBER),
];

/// The fixed NetWare header list of HIEW 8.63 F3. HIEW shows and edits the
/// module type as a word.
const NETWARE_ROWS: [Row; 23] = [
    (0x18, 4, "Module version", NUMBER),
    (0x2a, 4, "Code offset", NUMBER),
    (0x2e, 4, "Size of code", NUMBER),
    (0x32, 4, "Data offset", NUMBER),
    (0x36, 4, "Size of init data", NUMBER),
    (0x3a, 4, "Size of uninit data", NUMBER),
    (0x3e, 4, "Custom data offset", NUMBER),
    (0x42, 4, "Custom data size", NUMBER),
    (0x46, 4, "Autoload offset", NUMBER),
    (0x4a, 4, "Autoload size", NUMBER),
    (0x4e, 4, "Fixup offset", NUMBER),
    (0x52, 4, "Fixup size", NUMBER),
    (0x56, 4, "Import offset", NUMBER),
    (0x5a, 4, "Import size", NUMBER),
    (0x5e, 4, "Export offset", NUMBER),
    (0x62, 4, "Export size", NUMBER),
    (0x66, 4, "Public offset", NUMBER),
    (0x6a, 4, "Public size", NUMBER),
    (0x6e, 4, "Start", NUMBER),
    (0x72, 4, "Exit", NUMBER),
    (0x76, 4, "Unload", NUMBER),
    (0x7a, 2, "Type", choice(Choice::NetwareType)),
    (0x7e, 4, "Module flags", FLAGS),
];

fn rows(base: FileOffset, rows: &[Row]) -> Result<Vec<PeField>, Error> {
    rows.iter()
        .map(|&(offset, width, label, kind)| {
            let offset = base
                .get()
                .checked_add(offset)
                .ok_or_else(|| Error::Analysis("PE header offset overflow".into()))?;
            Ok(PeField {
                offset: FileOffset::new(offset),
                width,
                label,
                kind,
            })
        })
        .collect()
}

fn field(image: &Executable, name: &str) -> Result<(FileOffset, u64), Error> {
    image
        .fields
        .iter()
        .take_while(|field| !field.name.starts_with("Section["))
        .find(|field| field.name == name)
        .map(|field| (field.range.offset, field.value))
        .ok_or_else(|| Error::Analysis(format!("The PE header has no {name} field")))
}

/// The location of the PE signature in a parsed PE32 or PE32+ image.
pub fn signature_offset(image: &Executable) -> Result<FileOffset, Error> {
    if !matches!(image.format, BinaryFormat::Pe32 | BinaryFormat::Pe64) {
        return Err(Error::Analysis(
            "PE header editing requires a PE image".into(),
        ));
    }
    Ok(field(image, "PE.Signature")?.0)
}

/// The rows of the PE header editor in display order.
pub fn header_fields(image: &Executable) -> Result<Vec<PeField>, Error> {
    let base = signature_offset(image)?;
    let mut fields = rows(base, &COFF_ROWS)?;
    if image.format == BinaryFormat::Pe64 {
        fields.extend(rows(base, &PE64_BASE)?);
        fields.extend(rows(base, &LAYOUT_ROWS)?);
        fields.extend(rows(base, &PE64_TAIL)?);
    } else {
        fields.extend(rows(base, &PE32_BASE)?);
        fields.extend(rows(base, &LAYOUT_ROWS)?);
        fields.extend(rows(base, &PE32_TAIL)?);
    }
    Ok(fields)
}

/// The rows of one stored section header.
pub fn section_fields(entry: FileOffset) -> Result<Vec<PeField>, Error> {
    rows(entry, &SECTION_ROWS)
}

/// The rows of data directory `index`.
pub fn directory_fields(image: &Executable, index: usize) -> Result<Vec<PeField>, Error> {
    let record = image
        .pe_directories()
        .find(|directory| directory.index == index)
        .map(|directory| directory.record.offset)
        .ok_or_else(|| Error::Analysis(format!("The PE header has no directory {index}")))?;
    rows(record, &DIRECTORY_ROWS)
}

/// The rows of the DOS header editor for a header that starts at `start`.
pub fn dos_header_fields(start: FileOffset) -> Result<Vec<PeField>, Error> {
    rows(start, &DOS_ROWS)
}

/// The header list that F3 opens in the ELF, Mach-O, NE, LE, LX and NetWare
/// windows of HIEW 8.63, at the selected image's header.
pub fn format_header_fields(image: &Executable) -> Result<Vec<PeField>, Error> {
    let start = image.slice.offset;
    match image.format {
        BinaryFormat::Elf32 | BinaryFormat::Elf64 => {
            let mut fields = rows(start, &ELF_IDENT_ROWS)?;
            fields.extend(rows(
                start,
                if image.format == BinaryFormat::Elf64 {
                    &ELF64_ROWS
                } else {
                    &ELF32_ROWS
                },
            )?);
            Ok(fields)
        }
        BinaryFormat::MachO32 => rows(start, &MACHO_ROWS[..MACHO_ROWS.len() - 1]),
        BinaryFormat::MachO64 => rows(start, &MACHO_ROWS),
        BinaryFormat::Ne => {
            let header = image
                .ne
                .ok_or_else(|| Error::Analysis("The NE image has no header".into()))?;
            rows(header.header.offset, &NE_ROWS)
        }
        BinaryFormat::Le | BinaryFormat::Lx => {
            let name = if image.format == BinaryFormat::Le {
                "LE.Signature"
            } else {
                "LX.Signature"
            };
            let offset = image
                .fields
                .iter()
                .find(|field| field.name == name)
                .map(|field| field.range.offset)
                .ok_or_else(|| Error::Analysis(format!("The image has no {name} field")))?;
            rows(offset, &LINEAR_ROWS)
        }
        BinaryFormat::Nlm | BinaryFormat::Lan | BinaryFormat::Dsk => rows(start, &NETWARE_ROWS),
        _ => Err(Error::Analysis(
            "HIEW 8.63 has no header list for this format".into(),
        )),
    }
}

/// `Bytes on last page` and `Pages in file` for an image of `length` bytes,
/// as HIEW 8.63 calculates them: 512-byte pages, with zero bytes on the last
/// page when it is full. `None` when the page count does not fit in a word.
#[must_use]
pub fn dos_size_words(length: u64) -> Option<(u16, u16)> {
    let pages = u16::try_from(length.div_ceil(512)).ok()?;
    let last = u16::try_from(length % 512).ok()?;
    Some((last, pages))
}

/// Read a little-endian field value from a byte image of its span.
#[must_use]
pub fn value(bytes: &[u8]) -> u64 {
    let mut value = [0; 8];
    let count = bytes.len().min(8);
    value[..count].copy_from_slice(&bytes[..count]);
    u64::from_le_bytes(value)
}

/// Store a value in a field span, little-endian.
pub fn store(bytes: &mut [u8], value: u64) {
    let count = bytes.len().min(8);
    bytes[..count].copy_from_slice(&value.to_le_bytes()[..count]);
}

/// Checked byte changes tied to the document revision that produced them.
#[derive(Clone, Debug)]
pub struct PeReview {
    revision: DocumentRevision,
    changes: Vec<ReviewedBytes>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct ReviewedBytes {
    pub(crate) offset: FileOffset,
    pub(crate) before: Vec<u8>,
    pub(crate) after: Vec<u8>,
}

impl PeReview {
    /// Compare equal-length spans and keep only the bytes that change.
    ///
    /// Spans must not overlap. Unchanged bytes between changes are never part
    /// of the review, so staging leaves them untouched.
    pub fn from_spans(
        revision: DocumentRevision,
        spans: &[(FileOffset, &[u8], &[u8])],
    ) -> Result<Self, Error> {
        let mut changes = Vec::new();
        for &(offset, before, after) in spans {
            if before.len() != after.len() {
                return Err(Error::Analysis(
                    "A PE review span changes its length".into(),
                ));
            }
            let mut index = 0;
            while index < before.len() {
                if before[index] == after[index] {
                    index += 1;
                    continue;
                }
                let start = index;
                while index < before.len() && before[index] != after[index] {
                    index += 1;
                }
                let at = offset
                    .get()
                    .checked_add(start as u64)
                    .ok_or_else(|| Error::Analysis("PE review offset overflow".into()))?;
                changes.push(ReviewedBytes {
                    offset: FileOffset::new(at),
                    before: before[start..index].to_vec(),
                    after: after[start..index].to_vec(),
                });
            }
        }
        Self::checked(revision, changes)
    }

    /// Like [`Self::from_spans`], and also insert `inserted` bytes at `at`.
    ///
    /// Span offsets refer to the document before the insertion, and no
    /// changed span may start at or cover `at`. Staging grows the document
    /// by the inserted length in the same transaction.
    pub fn from_spans_with_insertion(
        revision: DocumentRevision,
        spans: &[(FileOffset, &[u8], &[u8])],
        at: FileOffset,
        inserted: &[u8],
    ) -> Result<Self, Error> {
        let Self {
            revision,
            mut changes,
        } = Self::from_spans(revision, spans)?;
        if !inserted.is_empty() {
            changes.push(ReviewedBytes {
                offset: at,
                before: Vec::new(),
                after: inserted.to_vec(),
            });
        }
        Self::checked(revision, changes)
    }

    fn checked(revision: DocumentRevision, mut changes: Vec<ReviewedBytes>) -> Result<Self, Error> {
        changes.sort_by_key(|change| change.offset);
        for pair in changes.windows(2) {
            let end = pair[0].offset.get() + pair[0].before.len() as u64;
            if end > pair[1].offset.get() || pair[0].offset == pair[1].offset {
                return Err(Error::Analysis("PE review spans overlap".into()));
            }
        }
        Ok(Self { revision, changes })
    }

    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.changes.is_empty()
    }

    /// The changed byte ranges as `(offset, new bytes)` in file order. An
    /// insertion appears with the bytes it inserts.
    pub fn changes(&self) -> impl Iterator<Item = (FileOffset, &[u8])> {
        self.changes
            .iter()
            .map(|change| (change.offset, change.after.as_slice()))
    }

    pub(crate) fn revision(&self) -> &DocumentRevision {
        &self.revision
    }

    pub(crate) fn reviewed(&self) -> &[ReviewedBytes] {
        &self.changes
    }
}

/// Why a section-table action cannot proceed.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum SectionTableError {
    /// Another header would overlap the first stored section data.
    Full,
    /// No row is selected or the row does not exist.
    NoRow,
    /// The header area cannot grow by one file alignment unit.
    NoExpansion,
}

impl SectionTableError {
    #[must_use]
    pub const fn message(self) -> &'static str {
        match self {
            Self::Full => "No room for another section header",
            Self::NoRow => "No section header is selected",
            Self::NoExpansion => "The PE header area cannot be expanded",
        }
    }
}

/// A working copy of the stored section headers.
///
/// Changes stay in memory until [`SectionTable::review`] plans them. A delete
/// lowers the stored count and leaves the bytes after the new last header as
/// they are.
#[derive(Clone, Debug)]
pub struct SectionTable {
    revision: DocumentRevision,
    count_offset: FileOffset,
    table: FileOffset,
    capacity: usize,
    section_alignment: u32,
    headers_size: u32,
    original_count: u16,
    /// Stored bytes of every slot that the table may write. When the table
    /// can expand, they reach the first stored section data.
    original: Vec<u8>,
    entries: Vec<[u8; SECTION_ENTRY_SIZE]>,
    expansion: Option<Expansion>,
}

/// How the header area grows when no header slot is left.
#[derive(Clone, Copy, Debug)]
struct Expansion {
    headers_offset: FileOffset,
    stored_size: u32,
    file_alignment: u32,
    /// Zero bytes inserted before the first stored section data.
    inserted: u32,
}

impl SectionTable {
    /// Read the stored table of a parsed PE image.
    pub fn read<S: ByteSource>(
        document: &mut Document<S>,
        image: &Executable,
    ) -> Result<Self, Error> {
        let pe = signature_offset(image)?;
        let (count_offset, count) = field(image, "COFF.NumberOfSections")?;
        let (_, optional_size) = field(image, "COFF.SizeOfOptionalHeader")?;
        let (_, alignment) = field(image, "Optional.SectionAlignment")?;
        let (_, headers_size) = field(image, "Optional.SizeOfHeaders")?;
        let overflow = || Error::Analysis("PE section table offset overflow".into());
        let table = pe
            .get()
            .checked_add(24)
            .and_then(|offset| offset.checked_add(optional_size))
            .ok_or_else(overflow)?;
        let count = usize::try_from(count).map_err(|_| overflow())?;
        let most = MAX_READ_BYTES / SECTION_ENTRY_SIZE;
        if count > most {
            return Err(Error::LimitExceeded {
                resource: "PE section headers",
                limit: most,
            });
        }
        // HIEW 8.63 adds headers up to the first stored section data, even
        // past SizeOfHeaders. Without section data the headers bound the table.
        let limit = image
            .pe_sections()
            .iter()
            .filter(|section| section.raw_size != 0 && section.raw_offset.get() != 0)
            .map(|section| section.raw_offset.get())
            .min()
            .unwrap_or(headers_size)
            .min(document.len());
        let room = limit.saturating_sub(table) / SECTION_ENTRY_SIZE as u64;
        let capacity = usize::try_from(room).unwrap_or(most).min(most).max(count);
        let slots_end = table
            .checked_add((capacity * SECTION_ENTRY_SIZE) as u64)
            .ok_or_else(overflow)?;
        // HIEW 8.63 can insert one file alignment unit at the end of the
        // header area. The working copy then covers the bytes up to there.
        let (headers_offset, _) = field(image, "Optional.SizeOfHeaders")?;
        let (_, file_alignment) = field(image, "Optional.FileAlignment")?;
        let expansion = u32::try_from(file_alignment)
            .ok()
            .filter(|alignment| (1..=MAX_FILE_ALIGNMENT).contains(alignment))
            .zip(u32::try_from(headers_size).ok())
            .filter(|_| limit >= slots_end && limit - slots_end < SECTION_ENTRY_SIZE as u64)
            .map(|(file_alignment, stored_size)| Expansion {
                headers_offset,
                stored_size,
                file_alignment,
                inserted: 0,
            });
        let span = match expansion {
            Some(_) => usize::try_from(limit - table).map_err(|_| overflow())?,
            None => capacity * SECTION_ENTRY_SIZE,
        };
        let mut original = vec![0; span];
        if document.read_at(FileOffset::new(table), &mut original)? != span {
            return Err(Error::Analysis(
                "The PE section table ends before its declared headers".into(),
            ));
        }
        let entries = original[..count * SECTION_ENTRY_SIZE]
            .as_chunks::<SECTION_ENTRY_SIZE>()
            .0
            .to_vec();
        Ok(Self {
            revision: document.revision()?,
            count_offset,
            table: FileOffset::new(table),
            capacity,
            section_alignment: u32::try_from(alignment).unwrap_or(u32::MAX),
            headers_size: u32::try_from(headers_size).unwrap_or(u32::MAX),
            original_count: u16::try_from(count).map_err(|_| overflow())?,
            original,
            entries,
            expansion,
        })
    }

    #[must_use]
    pub fn len(&self) -> usize {
        self.entries.len()
    }

    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    #[must_use]
    pub fn entry(&self, index: usize) -> Option<&[u8; SECTION_ENTRY_SIZE]> {
        self.entries.get(index)
    }

    /// The file offset of a header slot.
    #[must_use]
    pub fn entry_offset(&self, index: usize) -> FileOffset {
        FileOffset::new(self.table.get() + (index * SECTION_ENTRY_SIZE) as u64)
    }

    /// Whether the working copy differs from the stored table.
    #[must_use]
    pub fn is_changed(&self) -> bool {
        self.expansion
            .is_some_and(|expansion| expansion.inserted != 0)
            || usize::from(self.original_count) != self.entries.len()
            || self
                .entries
                .iter()
                .zip(self.original.as_chunks::<SECTION_ENTRY_SIZE>().0)
                .any(|(entry, stored)| entry != stored)
    }

    /// Append a header named `#n` that starts after the last section.
    pub fn add(&mut self) -> Result<usize, SectionTableError> {
        if self.entries.len() >= self.capacity {
            return Err(SectionTableError::Full);
        }
        let rva = match self.entries.last() {
            Some(last) => {
                let rva = dword(last, 12);
                rva.wrapping_add(align(dword(last, 8), self.section_alignment))
            }
            None => align(self.headers_size, self.section_alignment),
        };
        let mut entry = [0; SECTION_ENTRY_SIZE];
        let name = format!("#{}", self.entries.len() + 1);
        let name = name.as_bytes();
        let count = name.len().min(8);
        entry[..count].copy_from_slice(&name[..count]);
        entry[12..16].copy_from_slice(&rva.to_le_bytes());
        self.entries.push(entry);
        Ok(self.entries.len() - 1)
    }

    /// Grow the header area by one file alignment unit, as HIEW 8.63 does
    /// after Expand the header. Stored file offsets at or after the first
    /// section data move with it, and the headers size grows.
    pub fn expand(&mut self) -> Result<(), SectionTableError> {
        let expansion = self
            .expansion
            .as_mut()
            .ok_or(SectionTableError::NoExpansion)?;
        let step = expansion.file_alignment;
        // Section data that was at or after the insertion point moves.
        let moved = self.table.get() + self.original.len() as u64 + u64::from(expansion.inserted);
        let inserted = expansion
            .inserted
            .checked_add(step)
            .filter(|&inserted| inserted <= MAX_EXPANSION)
            .ok_or(SectionTableError::NoExpansion)?;
        let headers_size = expansion
            .stored_size
            .checked_add(inserted)
            .ok_or(SectionTableError::NoExpansion)?;
        expansion.inserted = inserted;
        self.headers_size = headers_size;
        let room = (self.original.len() + inserted as usize) / SECTION_ENTRY_SIZE;
        self.capacity = room
            .min(MAX_READ_BYTES / SECTION_ENTRY_SIZE)
            .max(self.capacity);
        for entry in &mut self.entries {
            let offset = dword(entry, 20);
            if u64::from(offset) >= moved {
                entry[20..24].copy_from_slice(&offset.wrapping_add(step).to_le_bytes());
            }
        }
        Ok(())
    }

    /// Whether [`Self::expand`] can make room for another header.
    #[must_use]
    pub fn can_expand(&self) -> bool {
        self.expansion.is_some_and(|expansion| {
            expansion
                .inserted
                .checked_add(expansion.file_alignment)
                .is_some_and(|inserted| inserted <= MAX_EXPANSION)
        })
    }

    /// Add `delta` to the RVA of the selected header and every later one.
    pub fn shift_rva(&mut self, from: usize, delta: i64) -> Result<(), SectionTableError> {
        self.shift(from, 12, delta)
    }

    /// Add `delta` to the file offset of the selected header and every later one.
    pub fn shift_offset(&mut self, from: usize, delta: i64) -> Result<(), SectionTableError> {
        self.shift(from, 20, delta)
    }

    // The fields hold 32-bit values, so the shift wraps as 32-bit arithmetic.
    fn shift(&mut self, from: usize, at: usize, delta: i64) -> Result<(), SectionTableError> {
        let entries = self
            .entries
            .get_mut(from..)
            .ok_or(SectionTableError::NoRow)?;
        if entries.is_empty() {
            return Err(SectionTableError::NoRow);
        }
        let delta = delta as u32;
        for entry in entries {
            let value = dword(entry, at).wrapping_add(delta);
            entry[at..at + 4].copy_from_slice(&value.to_le_bytes());
        }
        Ok(())
    }

    pub fn clear(&mut self, index: usize) -> Result<(), SectionTableError> {
        *self
            .entries
            .get_mut(index)
            .ok_or(SectionTableError::NoRow)? = [0; SECTION_ENTRY_SIZE];
        Ok(())
    }

    pub fn delete(&mut self, index: usize) -> Result<(), SectionTableError> {
        if index >= self.entries.len() {
            return Err(SectionTableError::NoRow);
        }
        self.entries.remove(index);
        Ok(())
    }

    /// Swap the header with the one before it.
    pub fn move_up(&mut self, index: usize) -> Result<usize, SectionTableError> {
        if index == 0 || index >= self.entries.len() {
            return Err(SectionTableError::NoRow);
        }
        self.entries.swap(index - 1, index);
        Ok(index - 1)
    }

    /// Swap the header with the one after it.
    pub fn move_down(&mut self, index: usize) -> Result<usize, SectionTableError> {
        if index + 1 >= self.entries.len() {
            return Err(SectionTableError::NoRow);
        }
        self.entries.swap(index, index + 1);
        Ok(index + 1)
    }

    pub fn set(
        &mut self,
        index: usize,
        entry: [u8; SECTION_ENTRY_SIZE],
    ) -> Result<(), SectionTableError> {
        *self
            .entries
            .get_mut(index)
            .ok_or(SectionTableError::NoRow)? = entry;
        Ok(())
    }

    /// The fields and working values of one header, for the record editor.
    pub fn record(&self, index: usize) -> Result<(Vec<PeField>, FieldValues), Error> {
        let entry = self
            .entries
            .get(index)
            .ok_or_else(|| Error::Analysis(SectionTableError::NoRow.message().into()))?;
        let start = self.entry_offset(index);
        Ok((
            section_fields(start)?,
            FieldValues {
                revision: self.revision.clone(),
                start,
                // A working-copy record has every byte, also an added one.
                stored: entry.len(),
                original: entry.to_vec(),
                current: entry.to_vec(),
                big_endian: false,
            },
        ))
    }

    /// Store the values of a record editor back into the working copy.
    pub fn store_record(
        &mut self,
        index: usize,
        values: &FieldValues,
    ) -> Result<(), SectionTableError> {
        let entry = values
            .current
            .as_slice()
            .try_into()
            .map_err(|_| SectionTableError::NoRow)?;
        self.set(index, entry)
    }

    /// Plan the changed bytes of the count and the written header slots,
    /// and the inserted header bytes after an expansion.
    pub fn review(&self) -> Result<PeReview, Error> {
        let inserted = self
            .expansion
            .map_or(0, |expansion| expansion.inserted as usize);
        let mut after = self.original.clone();
        after.resize(self.original.len() + inserted, 0);
        for (slot, entry) in after
            .as_chunks_mut::<SECTION_ENTRY_SIZE>()
            .0
            .iter_mut()
            .zip(&self.entries)
        {
            *slot = *entry;
        }
        let count = u16::try_from(self.entries.len())
            .map_err(|_| Error::Analysis("Too many PE section headers".into()))?;
        let before_count = self.original_count.to_le_bytes();
        let after_count = count.to_le_bytes();
        let (stored, written) = after.split_at(self.original.len());
        let mut spans = vec![
            (self.count_offset, &before_count[..], &after_count[..]),
            (self.table, &self.original[..], stored),
        ];
        let Some(expansion) = self.expansion.filter(|expansion| expansion.inserted != 0) else {
            return PeReview::from_spans(self.revision.clone(), &spans);
        };
        let before_size = expansion.stored_size.to_le_bytes();
        let after_size = self.headers_size.to_le_bytes();
        spans.push((expansion.headers_offset, &before_size, &after_size));
        let at = FileOffset::new(self.table.get() + self.original.len() as u64);
        PeReview::from_spans_with_insertion(self.revision.clone(), &spans, at, written)
    }
}

fn dword(entry: &[u8; SECTION_ENTRY_SIZE], at: usize) -> u32 {
    u32::from_le_bytes([entry[at], entry[at + 1], entry[at + 2], entry[at + 3]])
}

fn align(value: u32, alignment: u32) -> u32 {
    if alignment <= 1 {
        return value;
    }
    match value % alignment {
        0 => value,
        rest => value.wrapping_add(alignment - rest),
    }
}

/// A working copy of header field values with their stored bytes.
#[derive(Clone, Debug)]
pub struct FieldValues {
    revision: DocumentRevision,
    start: FileOffset,
    /// How many bytes from `start` exist in the document. Later bytes read
    /// as zero and cannot be changed, so an edit never extends the file.
    stored: usize,
    original: Vec<u8>,
    current: Vec<u8>,
    big_endian: bool,
}

impl FieldValues {
    /// Read the bytes that back `fields`, which must be in file order.
    pub fn read<S: ByteSource>(
        document: &mut Document<S>,
        fields: &[PeField],
    ) -> Result<Self, Error> {
        let values = Self::read_padded(document, fields)?;
        if values.stored != values.original.len() {
            return Err(Error::Analysis(
                "The PE header ends before its last field".into(),
            ));
        }
        Ok(values)
    }

    /// Like [`Self::read`], but bytes past the end of the document read as
    /// zero, as HIEW 8.63 shows a short DOS header. Those fields stay
    /// unchangeable.
    pub fn read_padded<S: ByteSource>(
        document: &mut Document<S>,
        fields: &[PeField],
    ) -> Result<Self, Error> {
        let (Some(first), Some(last)) = (fields.first(), fields.last()) else {
            return Err(Error::Analysis("No PE header fields to edit".into()));
        };
        let start = first.offset;
        let end = last
            .offset
            .get()
            .checked_add(u64::from(last.width))
            .ok_or_else(|| Error::Analysis("PE header offset overflow".into()))?;
        let len = usize::try_from(end.saturating_sub(start.get()))
            .ok()
            .filter(|len| *len <= 0x1000 && fields.iter().all(|field| field.offset >= start))
            .ok_or_else(|| Error::Analysis("PE header fields are out of order".into()))?;
        let mut original = vec![0; len];
        let stored = document.read_at(start, &mut original)?;
        Ok(Self {
            revision: document.revision()?,
            start,
            stored,
            current: original.clone(),
            original,
            big_endian: false,
        })
    }

    /// Read and store values in `endian` order, as a big-endian ELF or
    /// Mach-O header keeps them.
    #[must_use]
    pub fn in_byte_order(mut self, endian: super::Endian) -> Self {
        self.big_endian = endian == super::Endian::Big;
        self
    }

    fn span(&self, field: PeField) -> Option<std::ops::Range<usize>> {
        let start = usize::try_from(field.offset.get().checked_sub(self.start.get())?).ok()?;
        let end = start.checked_add(usize::from(field.width))?;
        (end <= self.current.len()).then_some(start..end)
    }

    #[must_use]
    pub fn bytes(&self, field: PeField) -> Option<&[u8]> {
        self.span(field).map(|span| &self.current[span])
    }

    #[must_use]
    pub fn original_bytes(&self, field: PeField) -> Option<&[u8]> {
        self.span(field).map(|span| &self.original[span])
    }

    #[must_use]
    pub fn value(&self, field: PeField) -> u64 {
        self.bytes(field).map_or(0, |bytes| self.decode(bytes))
    }

    #[must_use]
    pub fn original_value(&self, field: PeField) -> u64 {
        self.original_bytes(field)
            .map_or(0, |bytes| self.decode(bytes))
    }

    fn decode(&self, bytes: &[u8]) -> u64 {
        if self.big_endian {
            bytes
                .iter()
                .take(8)
                .fold(0, |value, byte| value << 8 | u64::from(*byte))
        } else {
            value(bytes)
        }
    }

    #[must_use]
    pub fn is_modified(&self, field: PeField) -> bool {
        self.bytes(field) != self.original_bytes(field)
    }

    /// Whether every byte of `field` exists in the document.
    #[must_use]
    pub fn is_stored(&self, field: PeField) -> bool {
        self.span(field).is_some_and(|span| span.end <= self.stored)
    }

    pub fn set_bytes(&mut self, field: PeField, bytes: &[u8]) -> Result<(), Error> {
        let span = self
            .span(field)
            .filter(|span| span.len() == bytes.len())
            .ok_or_else(|| Error::Analysis("PE field is outside the edited header".into()))?;
        if span.end > self.stored {
            return Err(Error::Analysis(
                "The field lies past the end of the file".into(),
            ));
        }
        self.current[span].copy_from_slice(bytes);
        Ok(())
    }

    pub fn set_value(&mut self, field: PeField, value: u64) -> Result<(), Error> {
        let width = usize::from(field.width).min(8);
        let mut bytes = [0; 8];
        if self.big_endian {
            bytes[..width].copy_from_slice(&value.to_be_bytes()[8 - width..]);
        } else {
            store(&mut bytes, value);
        }
        self.set_bytes(field, &bytes[..width])
    }

    /// Restore the stored bytes of one field.
    pub fn restore(&mut self, field: PeField) {
        if let Some(span) = self.span(field) {
            let original = self.original[span.clone()].to_vec();
            self.current[span].copy_from_slice(&original);
        }
    }

    #[must_use]
    pub fn current(&self) -> &[u8] {
        &self.current
    }

    #[must_use]
    pub fn is_changed(&self) -> bool {
        self.current != self.original
    }

    pub fn review(&self) -> Result<PeReview, Error> {
        PeReview::from_spans(
            self.revision.clone(),
            &[(self.start, &self.original, &self.current)],
        )
    }
}
