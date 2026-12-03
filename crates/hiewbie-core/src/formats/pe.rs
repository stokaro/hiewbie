use super::{
    AddressError, BinaryFormat, Endian, Executable, FormatError, ImageSignature, MAX_FORMAT_FIELDS,
    MAX_FORMAT_RECORDS, Machine, Reader, Region, StructureKind, StructureRecord, StructureStatus,
    VirtualAddress, image, name, u16_at, u32_at, u64_at,
};
use crate::{ByteSource, FileOffset};

const SECTION_ALIGNMENT: &str = "Optional.SectionAlignment";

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
    reader.table(table, count, 40)?;
    let headers_size = u64::from(u32_at(&bytes, 60, Endian::Little));
    let memory_size = u64::from(u32_at(&bytes, 56, Endian::Little));
    if headers_size < table + count as u64 * 40 || headers_size > memory_size {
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
    // Reserve room for every section's mapping fields before recording the
    // object-only relocation and line-number descriptors.
    let extra_sections =
        (MAX_FORMAT_FIELDS.saturating_sub(result.fields.len() + count * 5) / 4).min(count);
    if extra_sections < count {
        reader.note(&mut result, format!("PE header field limit: COFF relocation and line-number fields are omitted for sections {extra_sections} through {}.", count - 1))?;
    }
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
    for index in 0..count {
        let at = table + index as u64 * 40;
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
        if rva > memory_size || virtual_size > memory_size - rva {
            return Err(reader.invalid("PE section exceeds the declared image size", at + 8));
        }
        reader.region(
            &mut result,
            Region {
                name: name(&section[..8]),
                file: reader.range(raw_offset, raw_size)?,
                address: VirtualAddress::new(base + rva),
                memory_size: virtual_size,
                readable: flags & 0x4000_0000 != 0,
                writable: flags & 0x8000_0000 != 0,
                executable: flags & 0x2000_0000 != 0,
                header: reader.range(at, 40)?,
            },
        )?;
        for (label, value, offset) in [
            ("VirtualSize", virtual_size, 8),
            ("VirtualAddress", rva, 12),
            ("SizeOfRawData", raw_size, 16),
            ("PointerToRawData", raw_offset, 20),
            ("Characteristics", u64::from(flags), 36),
        ] {
            reader.field(
                &mut result,
                format!("Section[{index}].{label}"),
                value,
                at + offset,
                4,
            )?;
        }
        if index < extra_sections {
            for (label, offset, width) in [
                ("PointerToRelocations", 24, 4),
                ("PointerToLinenumbers", 28, 4),
                ("NumberOfRelocations", 32, 2),
                ("NumberOfLinenumbers", 34, 2),
            ] {
                let value = if width == 4 {
                    u64::from(u32_at(&section, offset, Endian::Little))
                } else {
                    u64::from(u16_at(&section, offset, Endian::Little))
                };
                reader.field(
                    &mut result,
                    format!("Section[{index}].{label}"),
                    value,
                    at + offset as u64,
                    width,
                )?;
            }
        }
    }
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
        let target = (symbol_offset >= table + count as u64 * 40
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
    inspect_section_coff_tables(
        reader,
        &mut result,
        table,
        section_coff,
        MAX_FORMAT_RECORDS - usize::from(reserve_directory_suffix),
    )?;
    directories::inspect_unrecognized(reader, &mut result, directory_offset, stored_directories)?;
    Ok(result)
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
    // The first PE region is the header mapping. The rest are section rows.
    let section = image
        .regions
        .iter()
        .skip(1)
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
