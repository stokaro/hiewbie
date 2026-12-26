//! COFF object files, which compilers write for Windows and UEFI.
//!
//! Independently implemented from Microsoft's PE/COFF specification. An object
//! has no signature: it starts with a machine number of two bytes. So a file
//! is an object only when its header, its section table and its symbol table
//! agree with each other. The `/bigobj` form starts with a class identifier.
//!
//! A linker has not placed the sections yet, so they have no addresses, and
//! the rows of the file show file offsets.

use super::inspection::SECTION_FIELDS;
use super::{
    BinaryFormat, Endian, Executable, FileRange, FormatError, MAX_FORMAT_ENTRIES,
    MAX_FORMAT_RECORDS, Machine, PeSection, Reader, Rva, StructureKind, StructureRecord,
    StructureStatus, image, name, u16_at, u32_at, u64_at,
};
use crate::file_text::file_text;
use crate::{ByteSource, FileOffset};

const HEADER_SIZE: u64 = 20;
const BIG_HEADER_SIZE: u64 = 56;
const SECTION_SIZE: u64 = 40;
const RELOCATION_SIZE: u64 = 10;
const LINE_SIZE: u64 = 6;
/// The class identifier of the `/bigobj` header.
const BIG_CLASS: [u8; 16] = [
    0xc7, 0xa1, 0xba, 0xd1, 0xee, 0xba, 0xa9, 0x4b, 0xaf, 0x20, 0xfa, 0xf6, 0x6a, 0xa4, 0xdc, 0xb8,
];
/// Larger section numbers have meanings of their own in a symbol.
const MAX_SECTIONS: u64 = 0xfeff;
/// `IMAGE_FILE_EXECUTABLE_IMAGE` and `IMAGE_FILE_DLL`.
const LINKED: u16 = 0x2002;
/// `IMAGE_SCN_LNK_NRELOC_OVFL`: the first relocation holds the count.
const EXTENDED_RELOCATIONS: u32 = 0x0100_0000;
/// The longest section name that is read. A longer one keeps its stored form.
const MAX_NAME_BYTES: usize = 4096;
/// The bytes for the names of all sections, a half of the limit for a format.
const MAX_NAMES_BYTES: usize = super::MAX_FORMAT_READ_BYTES / 2;
/// The bytes of a name that a structure record repeats.
const RECORD_NAME_CHARS: usize = 80;

/// The tables of an object file. [`Executable::pe_sections`] has its sections.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct CoffObject {
    /// The size of the header, which the section table follows.
    pub(crate) header: u64,
    /// The size of a symbol: 18 bytes, or 20 in a `/bigobj` file.
    pub(crate) symbol_size: u64,
    pub(crate) symbols: Option<FileRange>,
    /// The string table with its size field.
    pub(crate) strings: Option<FileRange>,
    /// How many sections the header declares.
    pub(crate) section_count: u64,
    /// The relocations of each section in [`Executable::pe_sections`]. `None`
    /// when the file does not have the whole table.
    pub(crate) relocations: Vec<Option<FileRange>>,
}

/// The section number in a symbol of an object file or an image. In a record
/// of 18 bytes only FFFFh and FFFEh are the negative numbers.
pub(crate) fn symbol_section(record: &[u8]) -> i32 {
    if record.len() == 20 {
        return u32_at(record, 12, Endian::Little) as i32;
    }
    match u16_at(record, 12, Endian::Little) {
        number @ 0xfffe.. => i32::from(number as i16),
        number => number.into(),
    }
}

impl CoffObject {
    /// Whether the file has a symbol table with an entry.
    #[must_use]
    pub fn has_symbols(&self) -> bool {
        self.symbols.is_some_and(|symbols| symbols.len != 0)
    }
}

struct Header {
    size: u64,
    machine: (Machine, u8),
    big: bool,
    sections: u64,
    symbols: u64,
    symbol_count: u64,
}

impl Header {
    fn symbol_size(&self) -> u64 {
        if self.big { 20 } else { 18 }
    }

    /// Where the section table ends.
    fn end(&self) -> u64 {
        self.size + self.sections * SECTION_SIZE
    }
}

impl Executable {
    /// The tables of a COFF object file.
    #[must_use]
    pub fn coff_object(&self) -> Option<&CoffObject> {
        self.coff.as_deref()
    }

    /// The stored bytes of a section of a COFF object. `None` for a section
    /// without bytes, such as `.bss`, and when the file ends before it.
    #[must_use]
    pub fn coff_section_bytes(&self, index: usize) -> Option<FileRange> {
        self.coff.as_ref()?;
        let section = self.pe_sections.get(index)?;
        (section.unavailable.is_none() && section.raw_offset.get() != 0 && section.raw_size != 0)
            .then_some(FileRange {
                offset: section.raw_offset,
                len: section.raw_size,
            })
    }
}

/// The machine numbers of the specification and the width of their addresses.
fn machine(number: u16) -> Option<(Machine, u8)> {
    Some(match number {
        0x14c => (Machine::X86, 32),
        0x8664 => (Machine::X86_64, 64),
        0x1c0 => (Machine::Arm, 32),
        0x1c2 | 0x1c4 => (Machine::Thumb, 32),
        // ARM64, ARM64EC and ARM64X.
        0xaa64 | 0xa641 | 0xa64e => (Machine::Aarch64, 64),
        // MIPS, Alpha, SuperH, AM33, PowerPC, M32R, RISC-V and LoongArch.
        0x162 | 0x166 | 0x168 | 0x169 | 0x266 | 0x366 | 0x466 | 0x184 | 0x1a2 | 0x1a3 | 0x1a4
        | 0x1a6 | 0x1a8 | 0x1d3 | 0x1f0 | 0x1f1 | 0x9041 | 0x5032 | 0x6232 => {
            (Machine::Other(number.into()), 32)
        }
        // IA-64, Alpha 64, EFI Byte Code, RISC-V and LoongArch.
        0x200 | 0x284 | 0xebc | 0x5064 | 0x6264 => (Machine::Other(number.into()), 64),
        _ => return None,
    })
}

/// Read an object file, or `None` when the file is something else.
pub(super) fn parse<S: ByteSource>(
    reader: &mut Reader<'_, S>,
    generation: u64,
) -> Result<Option<Executable>, FormatError> {
    let Some((header, strings)) = recognize(reader)? else {
        return Ok(None);
    };
    let (kind, bitness) = header.machine;
    let format = if bitness == 64 {
        BinaryFormat::Coff64
    } else {
        BinaryFormat::Coff32
    };
    let mut result = image(reader, generation, format, kind, Endian::Little, bitness);
    header_fields(reader, &mut result, header.big)?;
    result.file_inventory.claim(reader.range(0, header.end()));
    let symbols = (header.symbols != 0 || header.symbol_count != 0)
        .then(|| reader.range(header.symbols, header.symbol_count * header.symbol_size()))
        .transpose()?;
    result.coff = Some(Box::new(CoffObject {
        header: header.size,
        symbol_size: header.symbol_size(),
        symbols,
        strings,
        section_count: header.sections,
        relocations: Vec::new(),
    }));
    let at = if header.big { 48 } else { 8 };
    if let Some(target) = symbols {
        result.file_inventory.claim(Ok(target));
        let detail = format!("{} entries; open Symbols for names", header.symbol_count);
        table_record(
            reader,
            &mut result,
            "COFF.SymbolTable",
            (at, 8),
            target,
            detail,
        )?;
    }
    if let Some(target) = strings {
        result.file_inventory.claim(Ok(target));
        let detail = format!("size 0x{:X} with the size field", target.len);
        let field = target.offset.get() - reader.slice.offset.get();
        table_record(
            reader,
            &mut result,
            "COFF.StringTable",
            (field, 4),
            target,
            detail,
        )?;
    }
    sections(reader, &mut result, &header, strings)?;
    Ok(Some(result))
}

/// The header of an object and its string table.
fn recognize<S: ByteSource>(
    reader: &mut Reader<'_, S>,
) -> Result<Option<(Header, Option<FileRange>)>, FormatError> {
    if reader.slice.len < HEADER_SIZE {
        return Ok(None);
    }
    let start = reader.read::<4>(0)?;
    if start == [0, 0, 0xff, 0xff] {
        return recognize_big(reader);
    }
    let Some(machine) = machine(u16_at(&start, 0, Endian::Little)) else {
        return Ok(None);
    };
    let bytes = reader.read::<20>(0)?;
    let word = |at| u16_at(&bytes, at, Endian::Little);
    let long = |at| u64::from(u32_at(&bytes, at, Endian::Little));
    let header = Header {
        size: HEADER_SIZE,
        machine,
        big: false,
        sections: word(2).into(),
        symbols: long(8),
        symbol_count: long(12),
    };
    let consistent = (1..=MAX_SECTIONS).contains(&header.sections)
        && word(16) == 0
        && word(18) & LINKED == 0
        && header.end() <= reader.slice.len;
    if !consistent {
        return Ok(None);
    }
    if header.symbols == 0 && header.symbol_count == 0 {
        // Without symbols, only the sections tell an object from other data.
        return Ok(sections_agree(reader, &header)?.then_some((header, None)));
    }
    match string_table(reader, &header) {
        Ok(strings) => Ok(Some((header, strings))),
        Err(FormatError::Invalid { .. }) => Ok(None),
        Err(error) => Err(error),
    }
}

/// The `/bigobj` header. Its class identifier is a signature, so a damaged
/// table is an error. Other headers that start in the same way belong to
/// import libraries and to the compiler's own intermediate files.
fn recognize_big<S: ByteSource>(
    reader: &mut Reader<'_, S>,
) -> Result<Option<(Header, Option<FileRange>)>, FormatError> {
    if reader.slice.len < BIG_HEADER_SIZE {
        return Ok(None);
    }
    let bytes = reader.read::<56>(0)?;
    if u16_at(&bytes, 4, Endian::Little) < 2 || bytes[12..28] != BIG_CLASS {
        return Ok(None);
    }
    let long = |at| u64::from(u32_at(&bytes, at, Endian::Little));
    let number = u16_at(&bytes, 6, Endian::Little);
    let header = Header {
        size: BIG_HEADER_SIZE,
        machine: machine(number).unwrap_or((Machine::Other(number.into()), 64)),
        big: true,
        sections: long(44),
        symbols: long(48),
        symbol_count: long(52),
    };
    if header.end() > reader.slice.len {
        return Err(reader.invalid("the COFF section table extends past the file", 44));
    }
    let strings = if header.symbols == 0 && header.symbol_count == 0 {
        None
    } else {
        string_table(reader, &header)?
    };
    Ok(Some((header, strings)))
}

/// The string table behind the symbols, or an error when one of them does not
/// fit the file.
fn string_table<S: ByteSource>(
    reader: &mut Reader<'_, S>,
    header: &Header,
) -> Result<Option<FileRange>, FormatError> {
    let field = header.size - 8;
    if header.symbols < header.end() {
        return Err(reader.invalid("the COFF symbol table overlaps the headers", field));
    }
    let symbols = reader
        .range(header.symbols, header.symbol_count * header.symbol_size())
        .map_err(|_| reader.invalid("the COFF symbol table extends past the file", field))?;
    let at = header.symbols + symbols.len;
    let size = reader
        .read::<4>(at)
        .map(|bytes| u64::from(u32::from_le_bytes(bytes)))?;
    match size {
        // Some tools write 0 for an empty table.
        0 => Ok(None),
        1..4 => Err(reader.invalid("the COFF string table is shorter than its size field", at)),
        _ => reader
            .range(at, size)
            .map(Some)
            .map_err(|_| reader.invalid("the COFF string table extends past the file", at)),
    }
}

/// Whether every section header can belong to an object.
fn sections_agree<S: ByteSource>(
    reader: &mut Reader<'_, S>,
    header: &Header,
) -> Result<bool, FormatError> {
    if header.sections >= MAX_FORMAT_ENTRIES as u64 {
        return Ok(false);
    }
    let mut stored = false;
    for index in 0..header.sections {
        let bytes = reader.read::<40>(header.size + index * SECTION_SIZE)?;
        let long = |at| u64::from(u32_at(&bytes, at, Endian::Little));
        let fits = |offset: u64, len: u64| {
            offset == 0 || offset >= header.end() && reader.range(offset, len).is_ok()
        };
        let relocations = u64::from(u16_at(&bytes, 32, Endian::Little)) * RELOCATION_SIZE;
        let named = bytes[0].is_ascii_graphic();
        // A linker sets the address, and an object has none.
        if !named || long(12) != 0 || !fits(long(20), long(16)) || !fits(long(24), relocations) {
            return Ok(false);
        }
        stored |= long(20) != 0 && long(16) != 0;
    }
    Ok(stored)
}

fn header_fields<S: ByteSource>(
    reader: &mut Reader<'_, S>,
    result: &mut Executable,
    big: bool,
) -> Result<(), FormatError> {
    let fields: &[(&str, u64, u64)] = if big {
        &[
            ("BigObj.Version", 4, 2),
            ("COFF.Machine", 6, 2),
            ("COFF.TimeDateStamp", 8, 4),
            ("BigObj.SizeOfData", 28, 4),
            ("BigObj.Flags", 32, 4),
            ("BigObj.MetaDataSize", 36, 4),
            ("BigObj.MetaDataOffset", 40, 4),
            ("COFF.NumberOfSections", 44, 4),
            ("COFF.PointerToSymbolTable", 48, 4),
            ("COFF.NumberOfSymbols", 52, 4),
        ]
    } else {
        &[
            ("COFF.Machine", 0, 2),
            ("COFF.NumberOfSections", 2, 2),
            ("COFF.TimeDateStamp", 4, 4),
            ("COFF.PointerToSymbolTable", 8, 4),
            ("COFF.NumberOfSymbols", 12, 4),
            ("COFF.SizeOfOptionalHeader", 16, 2),
            ("COFF.Characteristics", 18, 2),
        ]
    };
    for &(name, offset, size) in fields {
        let value = if size == 2 {
            u16::from_le_bytes(reader.read::<2>(offset)?).into()
        } else {
            u32::from_le_bytes(reader.read::<4>(offset)?).into()
        };
        reader.field(result, name, value, offset, size)?;
    }
    Ok(())
}

fn table_record<S: ByteSource>(
    reader: &Reader<'_, S>,
    result: &mut Executable,
    name: &str,
    (at, size): (u64, u64),
    target: FileRange,
    detail: String,
) -> Result<(), FormatError> {
    reader.record(
        result,
        StructureRecord {
            name: name.into(),
            kind: StructureKind::DataDirectory,
            record: reader.range(at, size)?,
            target: (target.len != 0).then_some(target),
            status: StructureStatus::Interpreted,
            detail,
        },
    )
}

fn sections<S: ByteSource>(
    reader: &mut Reader<'_, S>,
    result: &mut Executable,
    header: &Header,
    strings: Option<FileRange>,
) -> Result<(), FormatError> {
    let count = header.sections.min(MAX_FORMAT_ENTRIES as u64 - 1);
    if count < header.sections {
        reader.note(
            result,
            format!(
                "The section table has {} entries. The first {count} are listed.",
                header.sections
            ),
        )?;
        result.file_inventory.incomplete = true;
    }
    let mut names = MAX_NAMES_BYTES;
    let mut omitted = 0;
    for index in 0..count {
        let at = header.size + index * SECTION_SIZE;
        let bytes = reader.read::<40>(at)?;
        let long = |at| u64::from(u32_at(&bytes, at, Endian::Little));
        for (label, offset, width) in SECTION_FIELDS {
            let start = offset as usize;
            let value = match width {
                2 => u16_at(&bytes, start, Endian::Little).into(),
                4 => long(start),
                _ => u64_at(&bytes, start, Endian::Big),
            };
            let label = format!("Section[{index}].{label}");
            reader.field(result, label, value, at + offset, width as u64)?;
        }
        let stored = name(&bytes[..8]);
        let name = match long_name(reader, &bytes[..8], strings, &mut names)? {
            Some(name) => name,
            None => stored,
        };
        let flags = u32_at(&bytes, 36, Endian::Little);
        let (raw_size, raw_offset) = (long(16), long(20));
        let file = reader.range(raw_offset, raw_size).ok();
        // Data without bytes, such as `.bss`, has a size and no pointer.
        let has_bytes = raw_offset != 0 && raw_size != 0;
        let unavailable =
            (has_bytes && file.is_none()).then_some("the section extends past the file");
        let section = PeSection {
            name: name.clone(),
            rva: Rva::new(long(12)),
            virtual_size: long(8),
            raw_offset: FileOffset::new(reader.slice.offset.get().saturating_add(raw_offset)),
            raw_size,
            characteristics: flags,
            header: reader.range(at, SECTION_SIZE)?,
            unavailable,
        };
        if has_bytes {
            result
                .file_inventory
                .claim(reader.range(raw_offset, raw_size));
        }
        let relocations = relocations(reader, &bytes)?;
        let lines = u64::from(u16_at(&bytes, 34, Endian::Little)) * LINE_SIZE;
        if let Ok(table) = relocations {
            result.file_inventory.claim(Ok(table));
        } else {
            result.file_inventory.incomplete = true;
        }
        result.file_inventory.claim(reader.range(long(28), lines));
        let short: String = name.chars().take(RECORD_NAME_CHARS).collect();
        let mut rows = vec![StructureRecord {
            name: format!("Section[{index}] {short}"),
            kind: StructureKind::Section,
            record: section.header,
            target: file.filter(|_| has_bytes),
            status: match unavailable {
                None => StructureStatus::Interpreted,
                Some(_) => StructureStatus::Unsupported,
            },
            detail: match unavailable {
                None => format!(
                    "file offset 0x{raw_offset:X}; size 0x{raw_size:X}; characteristics 0x{flags:08X}"
                ),
                Some(problem) => problem.into(),
            },
        }];
        if long(24) != 0 || u16_at(&bytes, 32, Endian::Little) != 0 {
            let (target, status, detail) = match relocations {
                Ok(table) => (
                    (table.len != 0).then_some(table),
                    StructureStatus::Interpreted,
                    format!("{} entries", table.len / RELOCATION_SIZE),
                ),
                Err(problem) => (None, StructureStatus::Unsupported, problem.into()),
            };
            rows.push(StructureRecord {
                name: format!("Section[{index}] relocations"),
                kind: StructureKind::Relocation,
                record: reader.range(at + 24, 4)?,
                target,
                status,
                detail,
            });
        }
        for row in rows {
            if result.records.len() < MAX_FORMAT_RECORDS {
                reader.record(result, row)?;
            } else {
                omitted += 1;
            }
        }
        result.pe_sections.push(section);
        if let Some(object) = &mut result.coff {
            object.relocations.push(relocations.ok());
        }
    }
    if omitted != 0 {
        reader.note(
            result,
            format!(
                "COFF structure record limit reached; {omitted} section records are not listed."
            ),
        )?;
    }
    Ok(())
}

/// The relocations of a section, without the entry that only holds the count.
fn relocations<S: ByteSource>(
    reader: &mut Reader<'_, S>,
    section: &[u8; 40],
) -> Result<Result<FileRange, &'static str>, FormatError> {
    const PAST: &str = "the relocations extend past the file";
    let start = u64::from(u32_at(section, 24, Endian::Little));
    let count = u64::from(u16_at(section, 32, Endian::Little));
    let extended = u32_at(section, 36, Endian::Little) & EXTENDED_RELOCATIONS != 0;
    if !extended || count != 0xffff {
        let table = reader.range(start, count * RELOCATION_SIZE);
        return Ok(table.map_err(|_| PAST));
    }
    let count = match reader.read::<4>(start) {
        Ok(bytes) => u64::from(u32::from_le_bytes(bytes)),
        Err(FormatError::Invalid { .. }) => return Ok(Err(PAST)),
        Err(error) => return Err(error),
    };
    let Some(count) = count.checked_sub(1) else {
        return Ok(Err("the relocation count is zero"));
    };
    let table = reader.range(start + RELOCATION_SIZE, count * RELOCATION_SIZE);
    Ok(table.map_err(|_| PAST))
}

/// The name in the string table that `/123` or `//AbCdEf` stands for.
fn long_name<S: ByteSource>(
    reader: &mut Reader<'_, S>,
    stored: &[u8],
    strings: Option<FileRange>,
    budget: &mut usize,
) -> Result<Option<String>, FormatError> {
    let (Some(offset), Some(strings)) = (long_name_offset(stored), strings) else {
        return Ok(None);
    };
    if offset < 4 || offset >= strings.len {
        return Ok(None);
    }
    let start = strings.offset.get() - reader.slice.offset.get();
    let (mut at, end) = (start + offset, start + strings.len);
    let mut name = Vec::new();
    while at < end {
        let mut chunk = [0; 64];
        let length = (end - at).min(chunk.len() as u64) as usize;
        let Some(rest) = budget.checked_sub(length) else {
            return Ok(None);
        };
        *budget = rest;
        reader.read_into(at, &mut chunk[..length])?;
        let zero = chunk[..length].iter().position(|&byte| byte == 0);
        name.extend_from_slice(&chunk[..zero.unwrap_or(length)]);
        if zero.is_some() {
            return Ok((!name.is_empty()).then(|| file_text(&name)));
        }
        if name.len() >= MAX_NAME_BYTES {
            return Ok(None);
        }
        at += length as u64;
    }
    Ok(None)
}

/// The place of a long name: `/` and a decimal number, or `//` and six
/// characters of base 64 for a number with more than seven digits.
fn long_name_offset(stored: &[u8]) -> Option<u64> {
    let end = stored.iter().position(|&byte| byte == 0);
    let text = stored[..end.unwrap_or(stored.len())].strip_prefix(b"/")?;
    if let Some(digits) = text.strip_prefix(b"/") {
        return (digits.len() == 6)
            .then(|| {
                digits.iter().try_fold(0_u64, |value, digit| {
                    let digit = match digit {
                        b'A'..=b'Z' => digit - b'A',
                        b'a'..=b'z' => digit - b'a' + 26,
                        b'0'..=b'9' => digit - b'0' + 52,
                        b'+' => 62,
                        b'/' => 63,
                        _ => return None,
                    };
                    Some(value * 64 + u64::from(digit))
                })
            })
            .flatten();
    }
    (!text.is_empty() && text.iter().all(u8::is_ascii_digit))
        .then(|| std::str::from_utf8(text).ok()?.parse().ok())
        .flatten()
}
