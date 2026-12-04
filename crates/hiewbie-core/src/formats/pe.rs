use std::ops::Range;

use super::{
    AddressError, BinaryFormat, Endian, Executable, FileRange, FormatError, ImageSignature,
    MAX_FORMAT_ENTRIES, MAX_FORMAT_RECORDS, Machine, Reader, Region, Rva, StructureKind,
    StructureRecord, StructureStatus, VirtualAddress, image, name, u16_at, u32_at, u64_at,
};
use crate::{ByteSource, FileOffset};

const SECTION_ALIGNMENT: &str = "Optional.SectionAlignment";
const SECTION_HEADER_SIZE: u64 = 40;

// Every accepted section has ten stored fields. One load region belongs to the
// headers, so reserve the remaining space for the fixed image header fields.
pub(super) const MAX_FIELDS: usize = 10 * (MAX_FORMAT_ENTRIES - 1) + 64;

/// One stored PE section descriptor, in original section table order.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PeSection {
    pub name: String,
    pub rva: Rva,
    pub virtual_size: u64,
    pub raw_offset: FileOffset,
    pub raw_size: u64,
    pub characteristics: u32,
    pub header: FileRange,
    pub unavailable: Option<&'static str>,
}

impl Executable {
    pub fn pe_sections(&self) -> &[PeSection] {
        &self.pe_sections
    }

    /// Return the checked mapping corresponding to a stored section row.
    pub fn pe_section_region_index(&self, index: usize) -> Option<usize> {
        let header = self.pe_sections.get(index)?.header.offset;
        // Mappings retain section-header order even when damaged rows are omitted.
        self.regions
            .binary_search_by_key(&header, |region| region.header.offset)
            .ok()
    }
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub(crate) struct Directory {
    pub rva: u64,
    pub size: u64,
}

impl Directory {
    pub(crate) const SIZE: u64 = 8;

    pub fn present(self) -> bool {
        self.rva != 0 || self.size != 0
    }
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub(crate) struct ImportDirectories {
    pub ordinary: Directory,
    pub iat: Directory,
    pub delay: Directory,
    pub incomplete: bool,
}

impl ImportDirectories {
    pub fn requires_slot_check(self) -> bool {
        self.incomplete || self.ordinary.present() || self.iat.present() || self.delay.present()
    }
}

// Independently implemented from Microsoft's PE/COFF image layout specification.
// Ordinary symbol resolution and loader policy are separate from inspection.
mod directories;
pub(super) fn parse<S: ByteSource>(
    reader: &mut Reader<'_, S>,
    generation: u64,
    pe: u64,
) -> Result<Executable, FormatError> {
    let header = reader.read::<24>(pe)?;
    let raw_machine = u16_at(&header, 4, Endian::Little);
    let machine = match raw_machine {
        0x14c => Machine::X86,
        0x8664 => Machine::X86_64,
        0x1c0 => Machine::Arm,
        0x1c2 | 0x1c4 => Machine::Thumb,
        0xaa64 => Machine::Aarch64,
        value => Machine::Other(u32::from(value)),
    };
    let count = usize::from(u16_at(&header, 6, Endian::Little));
    let optional_size = u64::from(u16_at(&header, 20, Endian::Little));
    let optional = pe + 24;
    reader.range(optional, optional_size)?;
    if optional_size < 64 {
        return Err(reader.invalid("PE optional header is too short", optional));
    }
    let magic = u16::from_le_bytes(reader.read::<2>(optional)?);
    let (format, bitness, minimum, base_offset, base_size) = match magic {
        0x10b => (BinaryFormat::Pe32, 32, 96_usize, 28_usize, 4),
        0x20b => (BinaryFormat::Pe64, 64, 112_usize, 24_usize, 8),
        _ => return Err(FormatError::Unsupported("this PE optional-header magic")),
    };
    if optional_size < minimum as u64 {
        return Err(reader.invalid("PE optional header is too short", optional));
    }
    let mut bytes = [0; 112];
    reader.read_into(optional, &mut bytes[..minimum])?;
    let base = if bitness == 64 {
        u64_at(&bytes, base_offset, Endian::Little)
    } else {
        u64::from(u32_at(&bytes, base_offset, Endian::Little))
    };
    if matches!(
        (machine, bitness),
        (Machine::X86_64 | Machine::Aarch64, 32)
            | (Machine::X86 | Machine::Arm | Machine::Thumb, 64)
    ) {
        return Err(reader.invalid("PE machine and optional-header width disagree", pe + 4));
    }
    let declared_directories = u64::from(u32_at(&bytes, minimum - 4, Endian::Little));
    let directory_offset = optional + minimum as u64;
    let directory_bytes = optional_size - minimum as u64;
    let stored_directories = declared_directories.min(directory_bytes / Directory::SIZE);
    let table = optional + optional_size;
    reader.table(table, count, SECTION_HEADER_SIZE)?;
    if count == MAX_FORMAT_ENTRIES {
        return Err(FormatError::Limit {
            resource: "load regions",
            limit: MAX_FORMAT_ENTRIES,
        });
    }
    let headers_size = u64::from(u32_at(&bytes, 60, Endian::Little));
    let memory_size = u64::from(u32_at(&bytes, 56, Endian::Little));
    if headers_size < table + count as u64 * SECTION_HEADER_SIZE || headers_size > memory_size {
        return Err(reader.invalid(
            "PE header size does not contain the headers or exceeds image size",
            optional + 60,
        ));
    }
    let image_end = base.checked_add(memory_size).ok_or_else(|| {
        reader.invalid("PE image address overflow", optional + base_offset as u64)
    })?;
    if bitness == 32 && memory_size > (1_u64 << 32) - base {
        return Err(reader.invalid(
            "PE32 virtual image range exceeds 32 bits",
            optional + base_offset as u64,
        ));
    }
    let mut result = image(reader, generation, format, machine, Endian::Little, bitness);
    result.image_base = Some(VirtualAddress::new(base));
    result.pe_image_end = Some(VirtualAddress::new(image_end));
    let entry = u64::from(u32_at(&bytes, 16, Endian::Little));
    if entry != 0 {
        if entry >= memory_size {
            return Err(reader.invalid("PE entry RVA exceeds the image", optional + 16));
        }
        result.entry = Some(VirtualAddress::new(base + entry));
    }
    reader.field(&mut result, "DOS.e_lfanew", pe, 60, 4)?;
    reader.field(
        &mut result,
        "PE.Signature",
        u64::from(u32_at(&header, 0, Endian::Little)),
        pe,
        4,
    )?;
    reader.field(
        &mut result,
        "COFF.Machine",
        u64::from(raw_machine),
        pe + 4,
        2,
    )?;
    reader.field(
        &mut result,
        "COFF.NumberOfSections",
        count as u64,
        pe + 6,
        2,
    )?;
    reader.field(
        &mut result,
        "COFF.SizeOfOptionalHeader",
        optional_size,
        pe + 20,
        2,
    )?;
    reader.field(&mut result, "Optional.Magic", u64::from(magic), optional, 2)?;
    reader.field(
        &mut result,
        "Optional.ImageBase",
        base,
        optional + base_offset as u64,
        base_size,
    )?;
    reader.field(
        &mut result,
        SECTION_ALIGNMENT,
        u64::from(u32_at(&bytes, 32, Endian::Little)),
        optional + 32,
        4,
    )?;
    reader.field(
        &mut result,
        "Optional.AddressOfEntryPoint",
        entry,
        optional + 16,
        4,
    )?;
    reader.field(
        &mut result,
        "Optional.SizeOfImage",
        memory_size,
        optional + 56,
        4,
    )?;
    reader.field(
        &mut result,
        "Optional.SizeOfHeaders",
        headers_size,
        optional + 60,
        4,
    )?;
    reader.field(
        &mut result,
        "Optional.NumberOfRvaAndSizes",
        declared_directories,
        directory_offset - 4,
        4,
    )?;
    add_summary_fields(reader, &mut result, pe, &header, optional, &bytes)?;
    reader.region(
        &mut result,
        Region {
            name: "headers".into(),
            file: reader.range(0, headers_size)?,
            address: VirtualAddress::new(base),
            memory_size: headers_size,
            readable: true,
            writable: false,
            executable: false,
            header: reader.range(optional, optional_size)?,
        },
    )?;
    let mut section_coff = Vec::with_capacity(count);
    result.pe_sections.reserve(count);
    for index in 0..count {
        let at = table + index as u64 * SECTION_HEADER_SIZE;
        let section = reader.read::<40>(at)?;
        let virtual_size = u64::from(u32_at(&section, 8, Endian::Little));
        let rva = u64::from(u32_at(&section, 12, Endian::Little));
        let raw_size = u64::from(u32_at(&section, 16, Endian::Little));
        let raw_offset = u64::from(u32_at(&section, 20, Endian::Little));
        let flags = u32_at(&section, 36, Endian::Little);
        let mut descriptors = [0; 12];
        descriptors.copy_from_slice(&section[24..36]);
        section_coff.push(CoffSectionTables {
            descriptors,
            extended_relocations: flags & 0x0100_0000 != 0,
        });
        let file = reader.range(raw_offset, raw_size).ok();
        let fits_image = rva <= memory_size && virtual_size <= memory_size - rva;
        let unavailable = if file.is_none() {
            Some("section raw span is outside the file")
        } else if !fits_image {
            Some("section virtual span exceeds the declared image size")
        } else {
            None
        };
        let section_name = name(&section[..8]);
        let header = reader.range(at, SECTION_HEADER_SIZE)?;
        if let Some(file) = file.filter(|_| fits_image) {
            reader.region(
                &mut result,
                Region {
                    name: section_name.clone(),
                    file,
                    address: VirtualAddress::new(base + rva),
                    memory_size: virtual_size,
                    readable: flags & 0x4000_0000 != 0,
                    writable: flags & 0x8000_0000 != 0,
                    executable: flags & 0x2000_0000 != 0,
                    header,
                },
            )?;
        }
        result.pe_sections.push(PeSection {
            name: section_name,
            rva: Rva::new(rva),
            virtual_size,
            raw_offset: FileOffset::new(raw_offset),
            raw_size,
            characteristics: flags,
            header,
            unavailable,
        });
        for (label, offset, width, value) in [
            ("VirtualSize", 8, 4, virtual_size),
            ("VirtualAddress", 12, 4, rva),
            ("SizeOfRawData", 16, 4, raw_size),
            ("PointerToRawData", 20, 4, raw_offset),
            ("Characteristics", 36, 4, u64::from(flags)),
            (
                "PointerToRelocations",
                24,
                4,
                u64::from(u32_at(&descriptors, 0, Endian::Little)),
            ),
            (
                "PointerToLinenumbers",
                28,
                4,
                u64::from(u32_at(&descriptors, 4, Endian::Little)),
            ),
            (
                "NumberOfRelocations",
                32,
                2,
                u64::from(u16_at(&descriptors, 8, Endian::Little)),
            ),
            (
                "NumberOfLinenumbers",
                34,
                2,
                u64::from(u16_at(&descriptors, 10, Endian::Little)),
            ),
            ("Name", 0, 8, u64_at(&section, 0, Endian::Big)),
        ] {
            reader.field(
                &mut result,
                format!("Section[{index}].{label}"),
                value,
                at + offset,
                width,
            )?;
        }
    }
    exclude_damaged_sections(reader, &mut result, headers_size, memory_size);
    if stored_directories < declared_directories {
        directories::mark_missing(
            reader,
            &mut result,
            directory_offset,
            directory_bytes,
            stored_directories..declared_directories,
        )?;
    }
    if stored_directories > 4 {
        let at = directory_offset + 4 * Directory::SIZE;
        let entry = reader.read::<8>(at)?;
        let offset = u64::from(u32_at(&entry, 0, Endian::Little));
        let len = u64::from(u32_at(&entry, 4, Endian::Little));
        if offset != 0 || len != 0 {
            let certificates = (offset != 0 && len != 0)
                .then(|| reader.range(offset, len).ok())
                .flatten();
            result.file_inventory.incomplete |= certificates.is_none();
            result.signature = Some(ImageSignature::Pe {
                checksum: reader.range(optional + 64, 4)?,
                directory: reader.range(at, 8)?,
                certificates,
            });
        }
    }
    let symbol_offset = u64::from(u32_at(&header, 12, Endian::Little));
    let symbol_count = u64::from(u32_at(&header, 16, Endian::Little));
    let symbols = if symbol_offset != 0 || symbol_count != 0 {
        let target = (symbol_offset >= table + count as u64 * SECTION_HEADER_SIZE
            && symbol_count <= crate::symbols::MAX_SYMBOLS as u64
            && symbol_count != 0)
            .then(|| reader.range(symbol_offset, symbol_count * 18).ok())
            .flatten();
        let coverage = if target.is_some() {
            "open Symbols for names and definitions"
        } else {
            "no checked nonempty symbol entry range"
        };
        reader.record(
            &mut result,
            StructureRecord {
                name: "PE.COFF.SymbolTable".into(),
                kind: StructureKind::DataDirectory,
                record: reader.range(pe + 12, 8)?,
                target,
                status: if target.is_some() {
                    StructureStatus::Interpreted
                } else {
                    StructureStatus::Unsupported
                },
                detail: format!(
                    "file offset 0x{symbol_offset:X}; {symbol_count} entries; {coverage}"
                ),
            },
        )?;
        if let Some(target) = target {
            result.pe_file_metadata.push(target);
        } else {
            result.file_inventory.incomplete = true;
        }
        target
    } else {
        None
    };
    directories::inspect(
        reader,
        &mut result,
        directory_offset,
        stored_directories,
        raw_machine,
    )?;
    if let Some(symbols) = symbols {
        coff_strings(reader, &mut result, symbol_offset + symbols.len)?;
    }
    let reserve_directory_suffix = stored_directories > directories::STANDARD_COUNT as u64;
    let record_limit = MAX_FORMAT_RECORDS - usize::from(reserve_directory_suffix);
    inspect_section_coff_tables(reader, &mut result, table, section_coff, record_limit)?;
    inspect_unavailable_sections(reader, &mut result, record_limit)?;
    directories::inspect_unrecognized(reader, &mut result, directory_offset, stored_directories)?;
    Ok(result)
}

fn exclude_damaged_sections<S: ByteSource>(
    reader: &Reader<'_, S>,
    image: &mut Executable,
    headers_size: u64,
    memory_size: u64,
) {
    let sections = &mut image.pe_sections;
    let mut pending: Vec<_> = (0..sections.len())
        .filter(|&index| sections[index].unavailable.is_some())
        .collect();
    if pending.is_empty() {
        return;
    }

    // Include the header mapping in both address domains as the last graph node.
    let headers = sections.len();
    let mut neighbors = vec![Vec::new(); headers + 1];
    let mut spans = Vec::with_capacity(headers + 1);
    spans.push((0..headers_size, headers));
    spans.extend(sections.iter().enumerate().map(|(index, section)| {
        let start = section.raw_offset.get();
        (
            start..(start + section.raw_size).min(reader.slice.len),
            index,
        )
    }));
    connect_overlapping_spans(&mut spans, &mut neighbors);
    spans.clear();
    spans.push((0..headers_size, headers));
    spans.extend(sections.iter().enumerate().map(|(index, section)| {
        let start = section.rva.get();
        let size = section.virtual_size.max(section.raw_size);
        (start..(start + size).min(memory_size), index)
    }));
    connect_overlapping_spans(&mut spans, &mut neighbors);

    // Removing a bad mapping must not make another mapping claiming the same
    // bytes appear unique. Keep all mappings connected to the damage excluded.
    let mut excluded = vec![false; headers + 1];
    while let Some(index) = pending.pop() {
        if !std::mem::replace(&mut excluded[index], true) {
            pending.extend(neighbors[index].iter().copied());
        }
    }
    image.regions.retain(|region| {
        let index = sections
            .binary_search_by_key(&region.header.offset, |section| section.header.offset)
            .unwrap_or(headers);
        !excluded[index]
    });
    image.file_inventory.incomplete = true;
    for (index, section) in sections.iter_mut().enumerate() {
        if excluded[index] {
            section
                .unavailable
                .get_or_insert("section mapping overlaps an unavailable section");
            image
                .file_inventory
                .claim(reader.range(section.raw_offset.get(), section.raw_size));
        }
    }
    if excluded[headers] {
        image.file_inventory.claim(reader.range(0, headers_size));
    }
}

fn connect_overlapping_spans(spans: &mut [(Range<u64>, usize)], neighbors: &mut [Vec<usize>]) {
    spans.sort_unstable_by_key(|(span, _)| span.start);
    // The span with the farthest end represents the active overlap chain.
    // One edge per span preserves connectivity without enumerating all pairs.
    let (mut end, mut tail) = (0, 0);
    for (span, index) in spans.iter().filter(|(span, _)| !span.is_empty()) {
        if span.start < end {
            neighbors[*index].push(tail);
            neighbors[tail].push(*index);
        }
        if span.end > end {
            (end, tail) = (span.end, *index);
        }
    }
}

fn inspect_unavailable_sections<S: ByteSource>(
    reader: &Reader<'_, S>,
    image: &mut Executable,
    record_limit: usize,
) -> Result<(), FormatError> {
    let mut unavailable = 0;
    let mut omitted = 0;
    for index in 0..image.pe_sections.len() {
        let section = &image.pe_sections[index];
        let Some(reason) = section.unavailable else {
            continue;
        };
        unavailable += 1;
        if image.records.len() >= record_limit {
            omitted += 1;
            continue;
        }
        reader.record(
            image,
            StructureRecord {
                name: format!("PE.Section[{index}] {}", section.name),
                kind: StructureKind::Section,
                record: section.header,
                target: None,
                status: StructureStatus::Unsupported,
                detail: reason.into(),
            },
        )?;
    }
    if unavailable != 0 {
        reader.note(
            image,
            format!(
                "{unavailable} PE section mappings unavailable. All stored fields remain in the object table and header fields ({omitted} structure records omitted)."
            ),
        )?;
    }
    Ok(())
}

struct CoffSectionTables {
    descriptors: [u8; 12],
    extended_relocations: bool,
}

fn inspect_section_coff_tables<S: ByteSource>(
    reader: &Reader<'_, S>,
    image: &mut Executable,
    table: u64,
    sections: Vec<CoffSectionTables>,
    record_limit: usize,
) -> Result<(), FormatError> {
    let first_payload = table + sections.len() as u64 * 40;
    let mut omitted = 0;
    for (index, section) in sections.into_iter().enumerate() {
        let descriptor = table + index as u64 * 40 + 24;
        for (name, kind, pointer, count, entry_size, extended_count) in [
            (
                "Relocations",
                StructureKind::Relocation,
                0,
                8,
                10,
                section.extended_relocations,
            ),
            ("LineNumbers", StructureKind::DebugData, 4, 10, 6, false),
        ] {
            let offset = u64::from(u32_at(&section.descriptors, pointer, Endian::Little));
            let entries = u64::from(u16_at(&section.descriptors, count, Endian::Little));
            if offset == 0 && entries == 0 && !extended_count {
                continue;
            }

            // In an image these legacy descriptors can describe file data.
            // They do not establish loader relocations or virtual mappings.
            let (target, explanation) = if extended_count {
                (
                    None,
                    "extended COFF relocation counts are unsupported in PE images",
                )
            } else if offset < first_payload || entries == 0 {
                (None, "invalid COFF table pointer or empty count")
            } else if let Ok(range) = reader.range(offset, entries * entry_size) {
                (Some(range), "checked raw payload")
            } else {
                (None, "COFF table extends past the file")
            };
            if let Some(target) = target {
                image.pe_file_metadata.push(target);
            } else {
                image.file_inventory.incomplete = true;
            }
            if image.records.len() >= record_limit {
                omitted += 1;
                continue;
            }
            reader.record(
                image,
                StructureRecord {
                    name: format!("PE.Section[{index}].COFF.{name}"),
                    kind,
                    record: reader.range(descriptor + pointer as u64, 4)?,
                    target,
                    status: StructureStatus::Unsupported,
                    detail: format!(
                        "file offset 0x{offset:X}; {entries} declared entries of {entry_size} bytes; {explanation}"
                    ),
                },
            )?;
        }
    }
    if omitted != 0 {
        reader.note(
            image,
            format!(
                "PE structure record limit reached; {omitted} section COFF descriptors omitted. Checked file spans remain in the image range map."
            ),
        )?;
    }
    Ok(())
}

fn coff_strings<S: ByteSource>(
    reader: &mut Reader<'_, S>,
    image: &mut Executable,
    at: u64,
) -> Result<(), FormatError> {
    let field = match reader.range(at, 4) {
        Ok(field) => field,
        Err(error) => {
            image.file_inventory.incomplete = true;
            return reader.note(image, format!("PE COFF string table: {error}"));
        }
    };
    let span = reader.read::<4>(at).and_then(|bytes| {
        let length = u64::from(u32_at(&bytes, 0, Endian::Little));
        if length < 4 {
            return Err(reader.invalid("PE COFF string table is shorter than its size word", at));
        }
        reader.range(at, length)
    });
    let (target, status, detail) = match span {
        Ok(range) => (
            Some(range),
            StructureStatus::Interpreted,
            format!(
                "stored size 0x{:X} including the four-byte size field",
                range.len
            ),
        ),
        Err(error @ FormatError::Document(_)) => return Err(error),
        Err(error) => (None, StructureStatus::Unsupported, error.to_string()),
    };
    image.file_inventory.incomplete |= target.is_none();
    image.pe_file_metadata.push(target.unwrap_or(field));
    if image.records.len() >= MAX_FORMAT_RECORDS {
        return reader.note(
            image,
            "PE structure record limit reached; COFF string-table details were omitted.",
        );
    }
    reader.record(
        image,
        StructureRecord {
            name: "PE.COFF.StringTable".into(),
            kind: StructureKind::DataDirectory,
            record: field,
            target,
            status,
            detail,
        },
    )
}

fn add_summary_fields<S: ByteSource>(
    reader: &Reader<'_, S>,
    result: &mut Executable,
    pe: u64,
    coff: &[u8; 24],
    optional: u64,
    bytes: &[u8; 112],
) -> Result<(), FormatError> {
    reader.field(
        result,
        "COFF.Characteristics",
        u64::from(u16_at(coff, 22, Endian::Little)),
        pe + 22,
        2,
    )?;
    for (offset, name) in [
        (8, "COFF.TimeDateStamp"),
        (12, "COFF.PointerToSymbolTable"),
        (16, "COFF.NumberOfSymbols"),
    ] {
        let value = u64::from(u32_at(coff, offset, Endian::Little));
        reader.field(result, name, value, pe + offset as u64, 4)?;
    }
    for (offset, name) in [
        (2, "Optional.MajorLinkerVersion"),
        (3, "Optional.MinorLinkerVersion"),
    ] {
        reader.field(
            result,
            name,
            u64::from(bytes[offset]),
            optional + offset as u64,
            1,
        )?;
    }
    for (offset, name) in [
        (4, "Optional.SizeOfCode"),
        (8, "Optional.SizeOfInitializedData"),
        (12, "Optional.SizeOfUninitializedData"),
        (20, "Optional.BaseOfCode"),
        (36, "Optional.FileAlignment"),
        (52, "Optional.Win32VersionValue"),
        (64, "Optional.CheckSum"),
    ] {
        let value = u64::from(u32_at(bytes, offset, Endian::Little));
        reader.field(result, name, value, optional + offset as u64, 4)?;
    }
    if result.bitness == 32 {
        let value = u64::from(u32_at(bytes, 24, Endian::Little));
        reader.field(result, "Optional.BaseOfData", value, optional + 24, 4)?;
    }
    for (offset, name) in [
        (40, "Optional.MajorOperatingSystemVersion"),
        (42, "Optional.MinorOperatingSystemVersion"),
        (44, "Optional.MajorImageVersion"),
        (46, "Optional.MinorImageVersion"),
        (48, "Optional.MajorSubsystemVersion"),
        (50, "Optional.MinorSubsystemVersion"),
        (68, "Optional.Subsystem"),
        (70, "Optional.DllCharacteristics"),
    ] {
        let value = u64::from(u16_at(bytes, offset, Endian::Little));
        reader.field(result, name, value, optional + offset as u64, 2)?;
    }
    let width = if result.bitness == 64 { 8 } else { 4 };
    let loader_flags = 72 + 4 * width;
    reader.field(
        result,
        "Optional.LoaderFlags",
        u64::from(u32_at(bytes, loader_flags, Endian::Little)),
        optional + loader_flags as u64,
        4,
    )?;
    for (index, name) in [
        "Optional.SizeOfStackReserve",
        "Optional.SizeOfStackCommit",
        "Optional.SizeOfHeapReserve",
        "Optional.SizeOfHeapCommit",
    ]
    .into_iter()
    .enumerate()
    {
        let offset = 72 + index * width;
        let value = if width == 8 {
            u64_at(bytes, offset, Endian::Little)
        } else {
            u64::from(u32_at(bytes, offset, Endian::Little))
        };
        reader.field(result, name, value, optional + offset as u64, width as u64)?;
    }
    Ok(())
}

/// Values below the image's object alignment are relative to the current
/// section. A zero field supplies no threshold and preserves absolute goto.
pub(super) fn local_offset(
    image: &Executable,
    cursor: FileOffset,
    value: u64,
) -> Result<Option<FileOffset>, AddressError> {
    if !image
        .fields
        .iter()
        .any(|field| field.name == SECTION_ALIGNMENT && value < field.value)
    {
        return Ok(None);
    }
    // The image header mapping uses its optional header as provenance.
    let section = image
        .regions
        .iter()
        .filter(|region| region.header.len == SECTION_HEADER_SIZE)
        .find(|region| {
            cursor
                .get()
                .checked_sub(region.file.offset.get())
                .is_some_and(|delta| delta < region.file.len.min(region.memory_size))
        })
        .ok_or(AddressError::NoCurrentSection)?;
    let cursor_address = image.file_to_va(cursor)?;
    if image.va_to_file(cursor_address)? != cursor {
        return Err(AddressError::Ambiguous);
    }
    if value >= section.memory_size {
        return Err(AddressError::OutsideSection);
    }
    if value >= section.file.len {
        return Err(AddressError::ZeroFill);
    }
    let target = section
        .file
        .offset
        .get()
        .checked_add(value)
        .map(FileOffset::new)
        .ok_or(AddressError::Overflow)?;
    let target_address = section
        .address
        .get()
        .checked_add(value)
        .map(VirtualAddress::new)
        .ok_or(AddressError::Overflow)?;
    if image.file_to_va(target)? != target_address || image.va_to_file(target_address)? != target {
        return Err(AddressError::Ambiguous);
    }
    Ok(Some(target))
}
