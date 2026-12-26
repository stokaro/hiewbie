//! Bounded ELF section inventory. Stored bytes and linked addresses stay distinct.

use crate::file_text;
use std::sync::Arc;

use super::Layout;
use crate::formats::compressed::{CompressedSection, Compression};
use crate::formats::{
    Endian, Executable, FileRange, FormatError, MAX_ELF_STRUCTURE_READ_BYTES, MAX_FORMAT_ENTRIES,
    MAX_FORMAT_NOTES, MAX_FORMAT_READ_BYTES, MAX_FORMAT_RECORDS, MAX_FORMAT_TEXT_BYTES, Machine,
    Reader, Region, StructureKind, StructureRecord, StructureStatus, VirtualAddress, u32_at,
    u64_at,
};
use crate::{ByteSource, MAX_READ_BYTES};

pub(super) const SHT_SYMTAB: u32 = 2;
pub(super) const SHT_STRTAB: u32 = 3;
pub(super) const SHT_RELA: u32 = 4;
const SHT_NOTE: u32 = 7;
pub(super) const SHT_NOBITS: u32 = 8;
pub(super) const SHT_REL: u32 = 9;
pub(super) const SHT_DYNSYM: u32 = 11;
pub(super) const SHT_SYMTAB_SHNDX: u32 = 18;
pub(super) const SHT_RELR: u32 = 19;
pub(super) const SHF_TLS: u64 = 0x400;
pub(super) const SHF_COMPRESSED: u64 = 0x800;
const MAX_NAME_BYTES: usize = 256;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) struct Section {
    pub index: usize,
    pub name: u32,
    pub kind: u32,
    pub flags: u64,
    pub address: u64,
    pub offset: u64,
    pub size: u64,
    pub link: u32,
    pub info: u32,
    pub alignment: u64,
    pub entry_size: u64,
    pub header: u64,
}

/// Geometry retained from the current image inspection so opening a reference
/// scan does not read the section directory a second time.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct ArmSections {
    pub(crate) file_type: u16,
    pub(crate) headers: Arc<[Section]>,
    // None means section-name inspection did not establish its encoding.
    pub(crate) compressed: Vec<Option<bool>>,
}

/// What all section headers say together. The rows that the record limit
/// leaves out count here.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub(crate) struct SectionFacts {
    /// Whether some sections have no row.
    pub cut: bool,
    pub symbol_table: bool,
    pub debug_info: bool,
    /// File offset and size of the note sections.
    pub notes: Vec<(u64, u64)>,
}

impl SectionFacts {
    const MAX_NOTES: usize = 64;

    fn new(sections: &[Section]) -> Self {
        Self {
            cut: false,
            symbol_table: sections.iter().any(|section| section.kind == SHT_SYMTAB),
            debug_info: false,
            notes: sections
                .iter()
                .filter(|section| section.kind == SHT_NOTE && section.flags & SHF_COMPRESSED == 0)
                .map(|section| (section.offset, section.size))
                .take(Self::MAX_NOTES)
                .collect(),
        }
    }

    /// Compares the rows with all sections and looks for debug information.
    /// Sections without a row have no name yet.
    fn check_rows<S: ByteSource>(
        &mut self,
        reader: &mut Reader<'_, S>,
        rows: &[crate::formats::ElfSection],
        sections: &[Section],
        names: Option<&Section>,
        limit: usize,
    ) -> Result<(), FormatError> {
        const NAME: &[u8; 12] = b".debug_info\0";
        self.cut = rows.len() < sections.len();
        self.debug_info = rows.iter().any(|row| row.name == ".debug_info");
        let described = rows.last().map_or(0, |row| row.index + 1);
        let Some(names) = names
            .filter(|section| section.kind == SHT_STRTAB && section.flags & SHF_COMPRESSED == 0)
        else {
            return Ok(());
        };
        for section in sections.iter().skip(described) {
            if self.debug_info {
                break;
            }
            let at = u64::from(section.name);
            if section.kind == 0 || at.saturating_add(NAME.len() as u64) > names.size {
                continue;
            }
            match read::<{ NAME.len() }, S>(reader, names.offset.saturating_add(at), limit) {
                Ok(name) => self.debug_info = name == *NAME,
                Err(error @ FormatError::Document(_)) => return Err(error),
                Err(_) => break,
            }
        }
        Ok(())
    }
}

pub(super) fn read<const N: usize, S: ByteSource>(
    reader: &mut Reader<'_, S>,
    at: u64,
    limit: usize,
) -> Result<[u8; N], FormatError> {
    let mut bytes = [0; N];
    reader.read_into_with_limit(at, &mut bytes, limit)?;
    Ok(bytes)
}

pub(super) fn note<S: ByteSource>(
    reader: &Reader<'_, S>,
    image: &mut Executable,
    text: impl Into<String>,
) -> Result<(), FormatError> {
    let text = clipped(text.into());
    if image.notes.len() < MAX_FORMAT_NOTES && !image.notes.contains(&text) {
        reader.note(image, text)?;
    }
    Ok(())
}

fn clipped(mut text: String) -> String {
    const SUFFIX: &str = "... [text capped]";
    if text.len() > MAX_FORMAT_TEXT_BYTES {
        let mut end = MAX_FORMAT_TEXT_BYTES - SUFFIX.len();
        while !text.is_char_boundary(end) {
            end -= 1;
        }
        text.truncate(end);
        text.push_str(SUFFIX);
    }
    text
}

pub(super) fn room<S: ByteSource>(
    reader: &Reader<'_, S>,
    image: &mut Executable,
    count: usize,
) -> Result<bool, FormatError> {
    if count > MAX_FORMAT_RECORDS - image.records.len() {
        note(
            reader,
            image,
            "ELF structure record limit reached (4096); remaining records are omitted, not an empty table.",
        )?;
        return Ok(false);
    }
    Ok(true)
}

pub(super) fn push<S: ByteSource>(
    reader: &Reader<'_, S>,
    image: &mut Executable,
    mut record: StructureRecord,
) -> Result<bool, FormatError> {
    if !room(reader, image, 1)? {
        return Ok(false);
    }
    record.detail = clipped(record.detail);
    reader.record(image, record)?;
    Ok(true)
}

pub(super) fn inspect<S: ByteSource>(
    reader: &mut Reader<'_, S>,
    image: &mut Executable,
    layout: &Layout,
) -> Result<(), FormatError> {
    if layout.sections.count() == 0 {
        return Ok(());
    }
    image.file_inventory.claim(reader.range(
        layout.sections.offset,
        layout.sections.count() as u64 * layout.sections.stride as u64,
    ));
    let limit = if layout.sections.count() > MAX_FORMAT_ENTRIES
        || layout.programs.count() > MAX_FORMAT_ENTRIES
    {
        MAX_ELF_STRUCTURE_READ_BYTES
    } else {
        MAX_FORMAT_READ_BYTES
    };
    let sections = match headers(reader, layout, limit) {
        Ok(sections) => sections,
        Err(error @ FormatError::Document(_)) => return Err(error),
        Err(error) => {
            image.file_inventory.incomplete = true;
            return note(
                reader,
                image,
                format!("ELF section inventory unavailable: {error}"),
            );
        }
    };
    for section in &sections {
        if !matches!(section.kind, 0 | SHT_NOBITS) && section.size != 0 {
            image
                .file_inventory
                .claim(reader.range(section.offset, section.size));
        }
    }
    let names = layout
        .section_name_index()
        .and_then(|index| sections.get(index));
    let mut metadata = super::metadata::Metadata::default();
    let decoded_names = match names
        .filter(|section| section.kind == SHT_STRTAB && section.flags & SHF_COMPRESSED != 0)
    {
        Some(section) => {
            let canceled = reader.canceled;
            match metadata.contents(
                layout,
                section,
                false,
                reader.slice,
                canceled,
                |at, bytes| reader.read_into_with_limit(at, bytes, limit),
            ) {
                Ok(contents) => Some(contents),
                Err(error @ FormatError::Document(_)) => return Err(error),
                Err(error) => {
                    note(
                        reader,
                        image,
                        format!("ELF decoded section names unavailable: {error}"),
                    )?;
                    None
                }
            }
        }
        None => None,
    };
    let mut arm_storage = matches!(image.machine, Machine::Arm | Machine::Aarch64).then(|| {
        sections
            .iter()
            .map(|section| {
                if section.flags & SHF_COMPRESSED != 0 {
                    Some(true)
                } else {
                    (section.name == 0).then_some(false)
                }
            })
            .collect::<Vec<_>>()
    });
    for section in &sections {
        // Extended numbering frequently introduces many inactive entries. Their
        // count remains visible without consuming the retained-record budget.
        if section.kind == 0 && section.index != 0 {
            // HIEW's SecTbl still lists the entry, so keep a bounded table row.
            if image.elf_sections.len() < MAX_FORMAT_ENTRIES {
                image.elf_sections.push(inactive_row(section));
            }
            continue;
        }
        if !room(reader, image, 1)? {
            break;
        }
        let compressed = describe_section(
            reader,
            image,
            layout,
            &sections,
            section,
            limit,
            decoded_names.as_ref(),
        )?;
        if let Some(storage) = arm_storage.as_mut() {
            storage[section.index] = compressed;
        }
    }
    super::relocations::inspect(
        reader,
        image,
        layout,
        &sections,
        limit,
        metadata,
        decoded_names,
    )?;
    let mut facts = SectionFacts::new(&sections);
    facts.check_rows(reader, &image.elf_sections, &sections, names, limit)?;
    image.elf_section_facts = Some(facts);
    if let Some(compressed) = arm_storage {
        image.elf_arm_sections = Some(ArmSections {
            file_type: layout.file_type,
            headers: sections.into(),
            compressed,
        });
    }
    Ok(())
}

fn inactive_row(section: &Section) -> crate::formats::ElfSection {
    crate::formats::ElfSection {
        index: section.index,
        name: String::new(),
        kind: section.kind,
        flags: section.flags,
        address: section.address,
        offset: section.offset,
        size: section.size,
        link: section.link,
        info: section.info,
        alignment: section.alignment,
        record: None,
    }
}

fn headers<S: ByteSource>(
    reader: &mut Reader<'_, S>,
    layout: &Layout,
    limit: usize,
) -> Result<Vec<Section>, FormatError> {
    let table = &layout.sections;
    let large = table.count() > MAX_FORMAT_ENTRIES;
    let width = if large {
        table.stride
    } else {
        table.minimum_stride
    };
    let total = table.count() as u64 * width as u64;
    if total > limit.saturating_sub(reader.read_bytes) as u64 {
        return Err(FormatError::Limit {
            resource: "ELF section header read bytes",
            limit,
        });
    }
    let batch = if width == table.stride {
        (MAX_READ_BYTES / width).max(1).min(table.count())
    } else {
        1
    };
    let mut buffer = vec![0; batch * width];
    let mut result = Vec::with_capacity(table.count());
    for first in (0..table.count()).step_by(batch) {
        let count = batch.min(table.count() - first);
        let at = table.offset + first as u64 * table.stride as u64;
        let bytes = &mut buffer[..count * width];
        reader.read_into_with_limit(at, bytes, limit)?;
        for (relative, bytes) in bytes.chunks_exact(width).enumerate() {
            let index = first + relative;
            result.push(Section::from_header(bytes, index, layout));
        }
    }
    Ok(result)
}

impl Section {
    pub(crate) fn from_header(bytes: &[u8], index: usize, layout: &Layout) -> Self {
        let word = |at| word(bytes, at, layout.bitness, layout.endian);
        let scalar = usize::from(layout.bitness / 8);
        let link_at = if layout.bitness == 64 { 40 } else { 24 };
        Self {
            index,
            name: u32_at(bytes, 0, layout.endian),
            kind: u32_at(bytes, 4, layout.endian),
            flags: word(8),
            address: word(8 + scalar),
            offset: word(8 + 2 * scalar),
            size: word(8 + 3 * scalar),
            link: u32_at(bytes, link_at, layout.endian),
            info: u32_at(bytes, link_at + 4, layout.endian),
            alignment: word(link_at + 8),
            entry_size: word(link_at + 8 + scalar),
            header: layout.sections.offset + index as u64 * layout.sections.stride as u64,
        }
    }
}

pub(super) fn string<S: ByteSource>(
    reader: &mut Reader<'_, S>,
    strings: &Section,
    offset: u32,
    limit: usize,
) -> Result<String, FormatError> {
    if strings.kind != SHT_STRTAB || strings.flags & SHF_COMPRESSED != 0 {
        return Err(reader.invalid(
            "ELF name requires an uncompressed string table",
            strings.header,
        ));
    }
    reader.range(strings.offset, strings.size)?;
    if strings.size == 0 && offset == 0 {
        return Ok(String::new());
    }
    if u64::from(offset) >= strings.size {
        return Err(reader.invalid("ELF name index is outside its string table", strings.header));
    }
    if read::<1, _>(reader, strings.offset, limit)?[0] != 0
        || read::<1, _>(reader, strings.offset + strings.size - 1, limit)?[0] != 0
    {
        return Err(reader.invalid(
            "ELF string table must start and end with NUL",
            strings.offset,
        ));
    }
    let available = (strings.size - u64::from(offset)).min(MAX_NAME_BYTES as u64) as usize;
    let mut name = Vec::new();
    let mut buffer = [0; 32];
    for at in (0..available).step_by(buffer.len()) {
        let count = buffer.len().min(available - at);
        reader.read_into_with_limit(
            strings.offset + u64::from(offset) + at as u64,
            &mut buffer[..count],
            limit,
        )?;
        if let Some(end) = buffer[..count].iter().position(|&byte| byte == 0) {
            name.extend_from_slice(&buffer[..end]);
            return Ok(file_text(&name));
        }
        name.extend_from_slice(&buffer[..count]);
    }
    Err(reader.invalid(
        "ELF name is unterminated or exceeds 256 bytes",
        strings.offset + u64::from(offset),
    ))
}

pub(super) fn is_legacy_compressed<S: ByteSource>(
    reader: &mut Reader<'_, S>,
    layout: &Layout,
    sections: &[Section],
    section: &Section,
    limit: usize,
) -> Result<bool, FormatError> {
    if section.name == 0 {
        return Ok(false);
    }
    let names = layout
        .section_name_index()
        .and_then(|index| sections.get(index))
        .ok_or_else(|| {
            reader.invalid(
                "target section name table is unavailable; compression cannot be determined",
                section.header,
            )
        })?;
    string(reader, names, section.name, limit).map(|name| name.starts_with(".zdebug"))
}

fn describe_section<S: ByteSource>(
    reader: &mut Reader<'_, S>,
    image: &mut Executable,
    layout: &Layout,
    sections: &[Section],
    section: &Section,
    limit: usize,
    decoded_names: Option<&super::metadata::Contents>,
) -> Result<Option<bool>, FormatError> {
    let label = format!("Section[{}]", section.index);
    let mut errors = Vec::new();
    let name = if section.name == 0 {
        String::new()
    } else if let Some(names) = layout
        .section_name_index()
        .and_then(|index| sections.get(index))
    {
        let name = if let Some(decoded) = decoded_names {
            decoded.string(section.name, MAX_NAME_BYTES).map(file_text)
        } else {
            string(reader, names, section.name, limit)
        };
        match name {
            Ok(name) => name,
            Err(error @ FormatError::Document(_)) => return Err(error),
            Err(error) => {
                errors.push(error.to_string());
                String::new()
            }
        }
    } else {
        errors.push("section has no usable section-name string table".into());
        String::new()
    };
    let name_checked = errors.is_empty();
    let kind = section_name(section.kind);
    if kind.is_none() {
        errors.push("unknown section type; only its declared raw extent is available".into());
    }
    if section.alignment > 1 && !section.alignment.is_power_of_two() {
        errors.push("section alignment is not a power of two".into());
    }
    if section.kind != 0 {
        if section.address.checked_add(section.size).is_none()
            || (layout.bitness == 32 && section.size > (1_u64 << 32) - section.address)
        {
            errors.push("section address range overflows its ELF class".into());
        }
        if let Some(reason) = link_error(section, sections) {
            errors.push(reason.into());
        }
    }
    let legacy = section.flags & SHF_COMPRESSED == 0 && name.starts_with(".zdebug");
    let compressed = section.flags & SHF_COMPRESSED != 0 || legacy;
    if compressed {
        errors.push("compressed section contents use a separate logical address space".into());
        if section.kind == SHT_NOBITS || (layout.file_type != 1 && section.flags & 2 != 0) {
            errors.push("compressed flags are invalid for this section/image type".into());
        }
    }
    let target =
        if section.kind == 0 || section.kind == SHT_NOBITS || compressed || section.size == 0 {
            None
        } else {
            match reader.range(section.offset, section.size) {
                Ok(span) => Some(span),
                Err(error) => {
                    errors.push(error.to_string());
                    None
                }
            }
        };
    let mut detail = format!(
        "name={name:?}; type={} (0x{:X}); flags=0x{:X} {}; address=0x{:X}; file=0x{:X}; size=0x{:X}; link={}; info={}; align=0x{:X}; entry size=0x{:X}",
        kind.unwrap_or("unknown"),
        section.kind,
        section.flags,
        flag_names(section.flags),
        section.address,
        section.offset,
        section.size,
        section.link,
        section.info,
        section.alignment,
        section.entry_size,
    );
    if layout.file_type == 1 {
        detail.push_str("; ET_REL section-relative offsets, no linked VA");
    }
    if section.kind == SHT_NOBITS {
        detail.push_str("; NOBITS zero-fill, no stored bytes");
    }
    if section.flags & SHF_TLS != 0 {
        detail.push_str("; TLS template, no process-independent address");
    }
    for error in &errors {
        detail.push_str("; ");
        detail.push_str(error);
    }
    let record = image.records.len();
    let kept = push(
        reader,
        image,
        StructureRecord {
            name: label.clone(),
            kind: StructureKind::Section,
            record: reader.range(section.header, layout.sections.minimum_stride as u64)?,
            target,
            status: if errors.is_empty() {
                StructureStatus::Interpreted
            } else {
                StructureStatus::Unsupported
            },
            detail,
        },
    )?;
    if kept {
        image.elf_sections.push(crate::formats::ElfSection {
            index: section.index,
            name: name.clone(),
            kind: section.kind,
            flags: section.flags,
            address: section.address,
            offset: section.offset,
            size: section.size,
            link: section.link,
            info: section.info,
            alignment: section.alignment,
            record: Some(record),
        });
    }
    let scalar = u64::from(layout.bitness / 8);
    let link_at = if layout.bitness == 64 { 40 } else { 24 };
    for (name, value, at, width) in [
        ("Name", u64::from(section.name), 0, 4),
        ("Type", u64::from(section.kind), 4, 4),
        ("Flags", section.flags, 8, scalar),
        ("Address", section.address, 8 + scalar, scalar),
        ("Offset", section.offset, 8 + 2 * scalar, scalar),
        ("Size", section.size, 8 + 3 * scalar, scalar),
        ("Link", u64::from(section.link), link_at, 4),
        ("Info", u64::from(section.info), link_at + 4, 4),
        ("Alignment", section.alignment, link_at + 8, scalar),
        (
            "EntrySize",
            section.entry_size,
            link_at + 8 + scalar,
            scalar,
        ),
    ] {
        reader.field(
            image,
            format!("{label}.{name}"),
            value,
            section.header + at,
            width,
        )?;
    }
    if compressed && section.kind != SHT_NOBITS {
        compressed_header(reader, image, layout, section, limit, legacy)?;
    }
    Ok((compressed || name_checked).then_some(compressed))
}

fn compressed_header<S: ByteSource>(
    reader: &mut Reader<'_, S>,
    image: &mut Executable,
    layout: &Layout,
    section: &Section,
    limit: usize,
    legacy: bool,
) -> Result<(), FormatError> {
    if !room(reader, image, 1)? {
        return Ok(());
    }
    let result = compression_descriptor(layout, section, legacy, reader.slice, |at, bytes| {
        reader.read_into_with_limit(at, bytes, limit)
    });
    let (record, target, detail) = match result {
        Ok(source) => {
            if !(layout.file_type != 1 && section.flags & 2 != 0) {
                image.compressed_sections.push(source);
            }
            (
                source.compression_header,
                (source.payload.len != 0).then_some(source.payload),
                format!(
                    "compression={}; uncompressed size=0x{:X}; alignment=0x{:X}; target is raw compressed payload",
                    source.encoding, source.decoded_len, source.decoded_alignment,
                ),
            )
        }
        Err(error @ FormatError::Document(_)) => return Err(error),
        Err(error) => (
            reader.range(section.header, layout.sections.minimum_stride as u64)?,
            None,
            format!("compression header unavailable: {error}"),
        ),
    };
    push(
        reader,
        image,
        StructureRecord {
            name: format!("Section[{}].Compressed", section.index),
            kind: StructureKind::Section,
            record,
            target,
            status: StructureStatus::Unsupported,
            detail,
        },
    )?;
    Ok(())
}

pub(crate) fn compression_descriptor(
    layout: &Layout,
    section: &Section,
    legacy: bool,
    slice: crate::formats::FileRange,
    mut read: impl FnMut(u64, &mut [u8]) -> Result<(), FormatError>,
) -> Result<CompressedSection, FormatError> {
    use crate::FileOffset;
    use crate::formats::FileRange;

    let range = |at: u64, len: u64| {
        if at > slice.len || len > slice.len - at {
            return Err(FormatError::Invalid {
                message: "ELF compressed section lies outside the file",
                offset: FileOffset::new(slice.offset.get().saturating_add(at)),
            });
        }
        Ok(FileRange {
            offset: FileOffset::new(slice.offset.get().checked_add(at).ok_or(
                FormatError::Invalid {
                    message: "ELF section offset overflows",
                    offset: slice.offset,
                },
            )?),
            len,
        })
    };
    let invalid = |message: &'static str, at: u64| FormatError::Invalid {
        message,
        offset: FileOffset::new(slice.offset.get().saturating_add(at)),
    };
    let size = if legacy || layout.bitness == 32 {
        12
    } else {
        24
    };
    if section.kind == SHT_NOBITS {
        return Err(invalid(
            "compressed SHT_NOBITS has no payload",
            section.header,
        ));
    }
    range(section.offset, section.size)?;
    if section.size < size {
        return Err(invalid("truncated ELF compression header", section.offset));
    }
    let mut bytes = [0; 24];
    read(section.offset, &mut bytes[..size as usize])?;
    let (encoding, decoded_len, decoded_alignment) = if legacy {
        if bytes[..4] != *b"ZLIB" {
            return Err(invalid(
                "invalid GNU compressed section header",
                section.offset,
            ));
        }
        (
            Compression::GnuZlib,
            u64_at(&bytes, 4, Endian::Big),
            section.alignment,
        )
    } else {
        let encoding = match u32_at(&bytes, 0, layout.endian) {
            1 => Compression::Zlib,
            2 => Compression::Zstd,
            code => Compression::Unknown(code),
        };
        let (decoded_len, decoded_alignment) = if layout.bitness == 64 {
            if u32_at(&bytes, 4, layout.endian) != 0 {
                return Err(invalid(
                    "nonzero ELF compression reserved word",
                    section.offset + 4,
                ));
            }
            (
                u64_at(&bytes, 8, layout.endian),
                u64_at(&bytes, 16, layout.endian),
            )
        } else {
            (
                u64::from(u32_at(&bytes, 4, layout.endian)),
                u64::from(u32_at(&bytes, 8, layout.endian)),
            )
        };
        (encoding, decoded_len, decoded_alignment)
    };
    if decoded_alignment > 1 && !decoded_alignment.is_power_of_two() {
        return Err(invalid(
            "invalid ELF uncompressed alignment",
            section.offset,
        ));
    }
    Ok(CompressedSection {
        index: section.index,
        encoding,
        section_header: range(section.header, layout.sections.minimum_stride as u64)?,
        compression_header: range(section.offset, size)?,
        payload: range(section.offset + size, section.size - size)?,
        decoded_len,
        decoded_alignment,
    })
}

fn link_error(section: &Section, sections: &[Section]) -> Option<&'static str> {
    let required = match section.kind {
        SHT_SYMTAB | SHT_DYNSYM | 6 => Some(SHT_STRTAB),
        SHT_REL | SHT_RELA | SHT_SYMTAB_SHNDX | 5 | 17 => Some(SHT_SYMTAB),
        _ => None,
    };
    if let Some(kind) = required {
        let Some(linked) = sections.get(section.link as usize) else {
            return Some("section link is outside the section table");
        };
        if linked.index == section.index
            || (linked.kind != kind && !(kind == SHT_SYMTAB && linked.kind == SHT_DYNSYM))
        {
            return Some("section link has the wrong type or forms a self-cycle");
        }
    }
    if (required.is_some() || section.flags & 0x80 != 0) && section.link as usize >= sections.len()
    {
        return Some("section link is outside the section table");
    }
    if section.flags & 0x40 != 0 && section.info as usize >= sections.len() {
        return Some("section info is outside the section table");
    }
    None
}

pub(super) fn word(bytes: &[u8], at: usize, bits: u8, endian: Endian) -> u64 {
    if bits == 64 {
        u64_at(bytes, at, endian)
    } else {
        u64::from(u32_at(bytes, at, endian))
    }
}

fn section_name(kind: u32) -> Option<&'static str> {
    Some(match kind {
        0 => "NULL",
        1 => "PROGBITS",
        2 => "SYMTAB",
        3 => "STRTAB",
        4 => "RELA",
        5 => "HASH",
        6 => "DYNAMIC",
        7 => "NOTE",
        8 => "NOBITS",
        9 => "REL",
        10 => "SHLIB",
        11 => "DYNSYM",
        14 => "INIT_ARRAY",
        15 => "FINI_ARRAY",
        16 => "PREINIT_ARRAY",
        17 => "GROUP",
        18 => "SYMTAB_SHNDX",
        19 => "RELR",
        _ => return None,
    })
}

fn flag_names(flags: u64) -> String {
    [
        (1, "WRITE"),
        (2, "ALLOC"),
        (4, "EXEC"),
        (0x10, "MERGE"),
        (0x20, "STRINGS"),
        (0x40, "INFO_LINK"),
        (0x80, "LINK_ORDER"),
        (0x200, "GROUP"),
        (SHF_TLS, "TLS"),
        (SHF_COMPRESSED, "COMPRESSED"),
    ]
    .into_iter()
    .filter_map(|(flag, name)| (flags & flag != 0).then_some(name))
    .collect::<Vec<_>>()
    .join("|")
}

pub(super) struct DamagedLoad {
    file: FileRange,
    virtual_span: std::ops::Range<u64>,
}

pub(super) fn exclude_damaged_loads<S: ByteSource>(
    reader: &Reader<'_, S>,
    image: &mut Executable,
    damaged: &[DamagedLoad],
) -> Result<(), FormatError> {
    if damaged.is_empty() {
        return Ok(());
    }

    let count = image.regions.len();
    let mapping_count = count + damaged.len();
    let file_ranges = image
        .regions
        .iter()
        .map(|region| region.file)
        .chain(damaged.iter().map(|load| load.file))
        .map(|file| file.offset.get()..file.offset.get() + file.len);
    let virtual_ranges = image
        .regions
        .iter()
        .map(|region| {
            let start = region.address.get();
            start..start + region.memory_size
        })
        .chain(damaged.iter().map(|load| load.virtual_span.clone()));
    let excluded = crate::formats::mapping_conflicts::connected_to_invalid(
        mapping_count,
        file_ranges,
        virtual_ranges,
        (count..mapping_count).collect(),
    );

    let mut unavailable_headers = Vec::new();
    let mut excluded = excluded.into_iter();
    image.regions.retain(|region| {
        if excluded.next() == Some(true) {
            unavailable_headers.push(region.header.offset);
            image.file_inventory.claim(Ok(region.file));
            return false;
        }
        true
    });
    unavailable_headers.sort_unstable();
    for record in &mut image.records {
        if unavailable_headers
            .binary_search(&record.record.offset)
            .is_ok()
        {
            record
                .detail
                .push_str("; mapping overlaps an unavailable ELF load segment");
            record.status = StructureStatus::Unsupported;
            record.target = None;
        }
    }
    note(
        reader,
        image,
        format!(
            "ELF load map incomplete: {} invalid load descriptors and {} overlapping mappings omitted. Stored fields remain available.",
            damaged.len(),
            unavailable_headers.len(),
        ),
    )
}

pub(super) fn program<S: ByteSource>(
    reader: &Reader<'_, S>,
    image: &mut Executable,
    bytes: &[u8],
    index: usize,
    kind: u32,
    at: u64,
    damaged: &mut Vec<DamagedLoad>,
) -> Result<(), FormatError> {
    let bits = image.bitness;
    let endian = image.endian;
    let (offset, address, physical, file_size, memory_size, flags, alignment) = if bits == 64 {
        (
            word(bytes, 8, bits, endian),
            word(bytes, 16, bits, endian),
            word(bytes, 24, bits, endian),
            word(bytes, 32, bits, endian),
            word(bytes, 40, bits, endian),
            u32_at(bytes, 4, endian),
            word(bytes, 48, bits, endian),
        )
    } else {
        (
            word(bytes, 4, bits, endian),
            word(bytes, 8, bits, endian),
            word(bytes, 12, bits, endian),
            word(bytes, 16, bits, endian),
            word(bytes, 20, bits, endian),
            u32_at(bytes, 24, endian),
            word(bytes, 28, bits, endian),
        )
    };
    let header = reader.range(at, bytes.len() as u64)?;
    let mapped = if kind == 1 {
        let virtual_limit = if bits == 32 { 1_u64 << 32 } else { u64::MAX };
        let backing = (|| {
            if file_size > memory_size {
                return Err(reader.invalid("ELF load segment has more file bytes than memory", at));
            }
            if alignment > 1
                && (!alignment.is_power_of_two() || address % alignment != offset % alignment)
            {
                return Err(reader.invalid("ELF load segment has invalid alignment", at));
            }
            let end = address
                .checked_add(memory_size)
                .ok_or_else(|| reader.invalid("ELF virtual range overflow", at))?;
            if end > virtual_limit {
                return Err(reader.invalid("ELF32 virtual range exceeds 32 bits", at));
            }
            reader.range(offset, file_size)
        })();
        match backing {
            Ok(file) => {
                reader.region(
                    image,
                    Region {
                        name: format!("LOAD[{index}]"),
                        file,
                        address: VirtualAddress::new(address),
                        memory_size,
                        readable: flags & 4 != 0,
                        writable: flags & 2 != 0,
                        executable: flags & 1 != 0,
                        header,
                    },
                )?;
                Ok((file.len != 0).then_some(file))
            }
            Err(error) => {
                // Keep any stored bytes as raw data and use both declared
                // extents to exclude conflicting mappings after the table.
                let start = offset.min(reader.slice.len);
                let stored = file_size.min(reader.slice.len - start);
                let file = reader.range(start, stored)?;
                damaged.push(DamagedLoad {
                    file,
                    virtual_span: address..address.saturating_add(memory_size).min(virtual_limit),
                });
                image.file_inventory.claim(Ok(file));
                image.file_inventory.incomplete = true;
                image.pointer_relocations_incomplete = true;
                Err(error)
            }
        }
    } else if kind == 0 || file_size == 0 {
        Ok(None)
    } else {
        image.file_inventory.claim(reader.range(offset, file_size));
        reader.range(offset, file_size).map(Some)
    };
    let available_load = kind == 1 && mapped.is_ok();
    let keep_record = room(reader, image, 1)?;
    if keep_record {
        let name = match kind {
            0 => "NULL",
            1 => "LOAD",
            2 => "DYNAMIC",
            3 => "INTERP",
            4 => "NOTE",
            5 => "SHLIB",
            6 => "PHDR",
            7 => "TLS",
            0x6474_e550 => "GNU_EH_FRAME",
            0x6474_e551 => "GNU_STACK",
            0x6474_e552 => "GNU_RELRO",
            _ => "unknown",
        };
        let mut detail = format!(
            "type={name} (0x{kind:X}); flags=0x{flags:X}; file=0x{offset:X}; VA=0x{address:X}; physical=0x{physical:X}; file size=0x{file_size:X}; memory size=0x{memory_size:X}; align=0x{alignment:X}; target is stored segment bytes"
        );
        let (target, status) = match mapped {
            Ok(span) => (
                span,
                if name == "unknown" {
                    StructureStatus::Unsupported
                } else {
                    StructureStatus::Interpreted
                },
            ),
            Err(error) => {
                detail.push_str(&format!("; {error}"));
                (None, StructureStatus::Unsupported)
            }
        };
        let record = image.records.len();
        if push(
            reader,
            image,
            StructureRecord {
                name: format!("Program[{index}]"),
                kind: StructureKind::Segment,
                record: header,
                target,
                status,
                detail,
            },
        )? {
            image.elf_programs.push(crate::formats::ElfProgram {
                index,
                kind,
                flags,
                offset,
                address,
                physical,
                file_size,
                memory_size,
                alignment,
                record,
            });
        }
    } else if !available_load {
        return Ok(());
    }

    reader.field(
        image,
        format!("Program[{index}].Type"),
        u64::from(kind),
        at,
        4,
    )?;
    let scalar = u64::from(bits / 8);
    let mut fields = [
        ("Offset", offset, if bits == 64 { 8 } else { 4 }),
        ("VirtualAddress", address, if bits == 64 { 16 } else { 8 }),
        (
            "PhysicalAddress",
            physical,
            if bits == 64 { 24 } else { 12 },
        ),
        ("FileSize", file_size, if bits == 64 { 32 } else { 16 }),
        ("MemorySize", memory_size, if bits == 64 { 40 } else { 20 }),
        ("Alignment", alignment, if bits == 64 { 48 } else { 28 }),
    ];
    if kind == 1 {
        // Keep the existing PT_LOAD order with PhysicalAddress last.
        fields[2..].rotate_left(1);
    }
    for (label, value, relative) in fields {
        reader.field(
            image,
            format!("Program[{index}].{label}"),
            value,
            at + relative,
            scalar,
        )?;
    }
    reader.field(
        image,
        format!("Program[{index}].Flags"),
        u64::from(flags),
        at + if bits == 64 { 4 } else { 24 },
        4,
    )
}
