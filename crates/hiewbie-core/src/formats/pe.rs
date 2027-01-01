use super::{
    AddressError, BinaryFormat, Endian, Executable, FileRange, FormatError, HeaderInspection,
    ImageSignature, InspectedField, MAX_FORMAT_ENTRIES, MAX_FORMAT_RECORDS, Machine, Reader,
    Region, Rva, StructureKind, StructureRecord, StructureStatus, VirtualAddress, image, name,
    u16_at, u32_at, u64_at,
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

/// A named or numeric key from the PE resource directory.
#[derive(Clone, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub enum PeResourceId {
    /// The characters of the file. Show them with [`Self::text`].
    Name(String),
    Number(u32),
}

impl PeResourceId {
    /// The name in the form of [`crate::file_text_utf16`], or the number.
    #[must_use]
    pub fn text(&self) -> String {
        match self {
            Self::Name(name) => crate::file_text_utf16(name.encode_utf16()),
            Self::Number(id) => id.to_string(),
        }
    }
}

impl std::fmt::Display for PeResourceId {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Name(_) => write!(f, "\"{}\"", self.text()),
            Self::Number(id) => write!(f, "#{id}"),
        }
    }
}

/// Typed identity and stored size of a PE resource's backing structure row.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PeResource {
    pub record_index: usize,
    pub kind: PeResourceId,
    pub name: Option<PeResourceId>,
    pub language: Option<PeResourceId>,
    /// The stored address of the payload, relative to the image base.
    pub rva: u32,
    pub size: u32,
}

/// What an entry of a PE exception table stores.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum PeExceptionKind {
    /// An AMD64 or AArch64 runtime function.
    Function,
    /// An AArch64 entry that refers to another entry of the table.
    Link,
    /// An x86 handler that the load configuration declares.
    SafeSeh,
}

/// The stored RVAs of one PE exception entry and its backing records. A
/// missing value was not stored or its layout is not supported.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct PeException {
    pub kind: PeExceptionKind,
    /// The table entry in [`Executable::records`].
    pub record_index: usize,
    /// The unwind information in [`Executable::records`].
    pub unwind_index: Option<usize>,
    pub begin: Option<Rva>,
    pub end: Option<Rva>,
    pub unwind: Option<Rva>,
    pub handler: Option<Rva>,
}

/// The stored fields of one data directory. Index 4 holds a file offset, the
/// other indices hold RVAs.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct PeDirectoryRow {
    pub index: usize,
    pub address: u64,
    pub size: u64,
    /// The row's place in `Executable::records`.
    pub record_index: usize,
    pub record: FileRange,
}

impl Executable {
    /// The entries of the exception directory, or the SafeSEH handlers of an
    /// x86 image, in stored order.
    pub fn pe_exceptions(&self) -> &[PeException] {
        &self.pe_exceptions
    }

    /// A PE or TE image for IA-64. Its entry point and exported functions are
    /// addresses of descriptors, which hold the addresses of the code and of
    /// the global data. A linker puts them into a section without code, but
    /// nothing requires that.
    pub(crate) fn is_ia64_image(&self) -> bool {
        const IMAGE_FILE_MACHINE_IA64: u32 = 0x0200;
        self.machine == Machine::Other(IMAGE_FILE_MACHINE_IA64)
            && matches!(
                self.format,
                BinaryFormat::Pe32 | BinaryFormat::Pe64 | BinaryFormat::TeUnknown
            )
    }

    /// The data directories whose eight bytes are in the optional header, in
    /// stored order.
    pub fn pe_directories(&self) -> impl Iterator<Item = PeDirectoryRow> + '_ {
        self.records
            .iter()
            .enumerate()
            .filter_map(|(record_index, record)| match record.kind {
                StructureKind::PeDirectory {
                    index,
                    address,
                    size,
                    ..
                } => Some(PeDirectoryRow {
                    index,
                    address,
                    size,
                    record_index,
                    record: record.record,
                }),
                _ => None,
            })
    }

    pub fn pe_resources(&self) -> &[PeResource] {
        &self.pe_resources
    }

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

/// F7 and F9 availability in the PE summary. Neither flag authorizes navigation.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct PeSymbolRows {
    /// A stored ordinary or delay descriptor has a nonzero first lookup entry.
    pub imports: bool,
    /// The checked prefix of the export address table has a nonzero entry.
    pub exports: bool,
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
mod clr;
pub(super) mod directories;
pub(super) use directories::relocations::Table as Relocations;
mod version;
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
    result.add_decode_header("DOS header", reader.range(0, 64));
    result.add_decode_header("PE headers", reader.range(pe, table - pe));
    result.add_decode_header(
        "PE section table",
        reader.range(table, count as u64 * SECTION_HEADER_SIZE),
    );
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
    let unavailable: Vec<_> = (0..sections.len())
        .filter(|&index| sections[index].unavailable.is_some())
        .collect();
    if unavailable.is_empty() {
        return;
    }

    // Include the header mapping in both address domains as the last graph node.
    let headers = sections.len();
    let file_ranges = sections
        .iter()
        .map(|section| {
            let start = section.raw_offset.get();
            start..(start + section.raw_size).min(reader.slice.len)
        })
        .chain(std::iter::once(0..headers_size));
    let virtual_ranges = sections
        .iter()
        .map(|section| {
            let start = section.rva.get();
            let size = section.virtual_size.max(section.raw_size);
            start..(start + size).min(memory_size)
        })
        .chain(std::iter::once(0..headers_size));
    let excluded = super::mapping_conflicts::connected_to_invalid(
        headers + 1,
        file_ranges,
        virtual_ranges,
        unavailable,
    );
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

/// The PE signature and COFF file header: name, offset from the signature
/// and length.
const COFF_FIELDS: [(&str, u64, usize); 8] = [
    ("PE.Signature", 0, 4),
    ("COFF.Machine", 4, 2),
    ("COFF.NumberOfSections", 6, 2),
    ("COFF.TimeDateStamp", 8, 4),
    ("COFF.PointerToSymbolTable", 12, 4),
    ("COFF.NumberOfSymbols", 16, 4),
    ("COFF.SizeOfOptionalHeader", 20, 2),
    ("COFF.Characteristics", 22, 2),
];

/// The optional header fields that the PE window shows, for PE32 or PE32+.
fn optional_fields(wide: bool) -> Vec<(&'static str, u64, usize)> {
    let width = if wide { 8 } else { 4 };
    let mut fields = vec![
        ("Magic", 0, 2),
        ("MajorLinkerVersion", 2, 1),
        ("MinorLinkerVersion", 3, 1),
        ("SizeOfCode", 4, 4),
        ("SizeOfInitializedData", 8, 4),
        ("SizeOfUninitializedData", 12, 4),
        ("AddressOfEntryPoint", 16, 4),
        ("BaseOfCode", 20, 4),
    ];
    if wide {
        fields.push(("ImageBase", 24, 8));
    } else {
        fields.extend([("BaseOfData", 24, 4), ("ImageBase", 28, 4)]);
    }
    fields.extend([
        ("SectionAlignment", 32, 4),
        ("FileAlignment", 36, 4),
        ("MajorOperatingSystemVersion", 40, 2),
        ("MinorOperatingSystemVersion", 42, 2),
        ("MajorImageVersion", 44, 2),
        ("MinorImageVersion", 46, 2),
        ("MajorSubsystemVersion", 48, 2),
        ("MinorSubsystemVersion", 50, 2),
        ("Win32VersionValue", 52, 4),
        ("SizeOfImage", 56, 4),
        ("SizeOfHeaders", 60, 4),
        ("CheckSum", 64, 4),
        ("Subsystem", 68, 2),
        ("DllCharacteristics", 70, 2),
    ]);
    for (index, name) in [
        "SizeOfStackReserve",
        "SizeOfStackCommit",
        "SizeOfHeapReserve",
        "SizeOfHeapCommit",
    ]
    .into_iter()
    .enumerate()
    {
        fields.push((name, 72 + index as u64 * width, width as usize));
    }
    fields.extend([
        ("LoaderFlags", 72 + 4 * width, 4),
        ("NumberOfRvaAndSizes", 76 + 4 * width, 4),
    ]);
    fields
}

/// The PE signature offset that `e_lfanew` names, when the file stores the
/// whole signature there (UX register HDR-05).
pub(super) fn signature_offset<S: ByteSource>(
    reader: &mut Reader<'_, S>,
) -> Result<Option<u64>, FormatError> {
    if reader.slice.len < 64 {
        return Ok(None);
    }
    let offset = u64::from(u32_at(&reader.read::<4>(60)?, 0, Endian::Little));
    let stored = reader
        .slice
        .len
        .checked_sub(offset)
        .is_some_and(|rest| rest >= 4);
    Ok((stored && reader.read::<4>(offset)? == *b"PE\0\0").then_some(offset))
}

/// HIEW 8.63's text for a PE whose declared section table ends past
/// `SizeOfHeaders` (UX register HDR-08).
pub(super) const SECTIONS_COUNT_STRANGE: &str = "Sections count strange";

/// Whether HIEW 8.63 shows [`SECTIONS_COUNT_STRANGE`] when it opens the file
/// (UX register HDR-08). Measured: HIEW reads a PE whose optional header
/// magic is 10Bh or 20Bh, and shows the alert when `NumberOfSections` is not
/// zero and the table that `e_lfanew`, `SizeOfOptionalHeader` and the count
/// declare ends past `SizeOfHeaders`. It reads a byte past the end of the
/// file as zero for this check, so a file cut before `SizeOfHeaders` shows
/// the alert too. The count alone, `FileAlignment` and the section data play
/// no part.
pub(super) fn sections_count_strange<S: ByteSource>(
    reader: &mut Reader<'_, S>,
) -> Result<bool, FormatError> {
    let Some(pe) = signature_offset(reader)? else {
        return Ok(false);
    };
    // As HIEW reads them: a missing byte is zero.
    let mut value = |offset: u64, len: usize| -> Result<u64, FormatError> {
        let bytes = reader.stored(offset, len)?;
        Ok(bytes
            .iter()
            .rev()
            .fold(0, |value, byte| (value << 8) | u64::from(byte.unwrap_or(0))))
    };
    let count = value(pe + 6, 2)?;
    let optional_size = value(pe + 20, 2)?;
    let magic = value(pe + 24, 2)?;
    let header_size = value(pe + 24 + 0x3c, 4)?;
    // HIEW shows another alert for any other magic.
    if !matches!(magic, 0x10b | 0x20b) || count == 0 {
        return Ok(false);
    }
    // At most 2^32 + 2^16 + 40 * 2^16, so the sum does not overflow.
    Ok(pe + 24 + optional_size + count * SECTION_HEADER_SIZE > header_size)
}

/// Read the PE headers and section table that the file stores, after strict
/// parsing refused the image with `problem` (UX register HDR-05). Each stored
/// value is checked on its own; bytes past the end of the file stay unknown.
pub(super) fn inspect<S: ByteSource>(
    reader: &mut Reader<'_, S>,
    generation: u64,
    pe: u64,
    problem: &str,
) -> Result<Executable, FormatError> {
    const LIMIT: u64 = 1 << 32;
    let stored = reader.slice.len;
    let mut inspection = HeaderInspection::new(problem);
    let lfanew = reader.stored(60, 4)?;
    inspection.add("DOS.", 60, &lfanew, &[("e_lfanew", 0, 4)]);
    let coff = reader.stored(pe, 24)?;
    inspection.add("", pe, &coff, &COFF_FIELDS);
    let optional = pe + 24;
    let magic = reader.stored(optional, 2)?;
    let magic = match (magic[0], magic[1]) {
        (Some(low), Some(high)) => Some(u16::from_le_bytes([low, high])),
        _ => None,
    };
    let wide = magic == Some(0x20b);
    let layout = optional_fields(wide);
    let minimum = if wide { 112 } else { 96 };
    let bytes = reader.stored(optional, minimum)?;
    inspection.add("Optional.", optional, &bytes, &layout);

    if magic.is_some_and(|magic| !matches!(magic, 0x10b | 0x20b)) {
        inspection.reject("Optional.Magic", "is neither PE32 nor PE32+");
    }
    let raw_machine = inspection.valid("COFF.Machine");
    let machine_wide = match raw_machine {
        Some(0x8664 | 0xaa64) => Some(true),
        Some(0x14c | 0x1c0 | 0x1c2 | 0x1c4) => Some(false),
        _ => None,
    };
    if magic.is_some_and(|magic| matches!(magic, 0x10b | 0x20b))
        && machine_wide.is_some_and(|machine_wide| machine_wide != wide)
    {
        inspection.reject("Optional.Magic", "disagrees with the machine");
    }
    let declared = inspection
        .field("COFF.SizeOfOptionalHeader")
        .and_then(InspectedField::value);
    if let Some(declared) = declared {
        if declared < minimum as u64 {
            inspection.reject(
                "COFF.SizeOfOptionalHeader",
                "is smaller than the optional header",
            );
        }
        for &(label, offset, len) in &layout {
            if offset + len as u64 > declared {
                inspection.reject(
                    &format!("Optional.{label}"),
                    "is outside the declared optional header",
                );
            }
        }
    }
    let count = inspection.valid("COFF.NumberOfSections").unwrap_or(0);
    let limit = MAX_FORMAT_ENTRIES as u64 - 1;
    if count > limit {
        inspection.reject("COFF.NumberOfSections", "exceeds the section limit");
    }
    let table = declared.map(|declared| optional + declared);
    let image_size = inspection.valid("Optional.SizeOfImage");
    let headers = inspection.valid("Optional.SizeOfHeaders");
    if let (Some(headers), Some(table)) = (headers, table)
        && (headers < table + count.min(limit) * SECTION_HEADER_SIZE
            || image_size.is_some_and(|size| headers > size))
    {
        inspection.reject(
            "Optional.SizeOfHeaders",
            "does not contain the headers or exceeds the image size",
        );
    }
    if let (Some(base), Some(size)) = (inspection.valid("Optional.ImageBase"), image_size)
        && base
            .checked_add(size)
            .is_none_or(|end| !wide && end > LIMIT)
    {
        // The strict parser names the image base for this range.
        inspection.reject(
            "Optional.ImageBase",
            "the image range exceeds the address space",
        );
    }
    let entry = inspection.valid("Optional.AddressOfEntryPoint");
    if let (Some(entry), Some(size)) = (entry, image_size)
        && entry != 0
        && entry >= size
    {
        inspection.reject("Optional.AddressOfEntryPoint", "exceeds the image");
    }

    let mut mapped = Vec::new();
    if let Some(table) = table {
        for index in 0..count.min(limit) {
            let at = table + index * SECTION_HEADER_SIZE;
            let bytes = reader.stored(at, SECTION_HEADER_SIZE as usize)?;
            let prefix = format!("Section[{index}].");
            inspection.add(&prefix, at, &bytes, &super::inspection::SECTION_FIELDS);
            let name = |label: &str| format!("{prefix}{label}");
            let value = |inspection: &HeaderInspection, label: &str| inspection.valid(&name(label));
            if let (Some(rva), Some(size)) = (
                value(&inspection, "VirtualAddress"),
                value(&inspection, "VirtualSize"),
            ) && (rva.saturating_add(size) > LIMIT
                || image_size.is_some_and(|image| rva.saturating_add(size) > image))
            {
                inspection.reject(&name("VirtualSize"), "exceeds the declared image size");
            }
            let (Some(raw), Some(pointer)) = (
                value(&inspection, "SizeOfRawData"),
                value(&inspection, "PointerToRawData"),
            ) else {
                continue;
            };
            if raw == 0 {
                continue;
            }
            if pointer.saturating_add(raw) > LIMIT {
                inspection.reject(&name("SizeOfRawData"), "the extent exceeds 32 bits");
            } else if pointer >= stored {
                inspection.reject(&name("PointerToRawData"), "is past the end of the file");
            } else if pointer + raw > stored {
                inspection.reject(&name("SizeOfRawData"), "ends past the end of the file");
            } else if let (Some(rva), Some(size)) = (
                value(&inspection, "VirtualAddress"),
                value(&inspection, "VirtualSize"),
            ) {
                mapped.push((rva, raw.min(if size == 0 { raw } else { size }), pointer));
            }
        }
    }
    inspection.entry_problem = match entry {
        Some(0) => Some("The image declares no entry point"),
        None => Some("The entry point is not stored or not valid"),
        Some(entry) => {
            let in_headers = headers
                .filter(|headers| entry < *headers && entry < stored)
                .map(|_| entry);
            let in_section = mapped.iter().find_map(|&(rva, len, pointer)| {
                entry
                    .checked_sub(rva)
                    .filter(|delta| *delta < len)
                    .map(|delta| pointer + delta)
            });
            match in_headers.or(in_section) {
                Some(offset) => {
                    inspection.entry = Some(FileOffset::new(offset));
                    None
                }
                None => Some("The entry point is in no section that the file stores"),
            }
        }
    };
    let machine = match raw_machine {
        Some(0x14c) => Machine::X86,
        Some(0x8664) => Machine::X86_64,
        Some(0x1c0) => Machine::Arm,
        Some(0x1c2 | 0x1c4) => Machine::Thumb,
        Some(0xaa64) => Machine::Aarch64,
        value => Machine::Other(value.map_or(0, |value| value as u32)),
    };
    let (format, bitness) = if wide {
        (BinaryFormat::Pe64, 64)
    } else {
        (BinaryFormat::Pe32, 32)
    };
    let mut result = image(reader, generation, format, machine, Endian::Little, bitness);
    // OldHdr reads the DOS stub, which `signature_offset` found stored.
    let stub = reader.read::<28>(0)?;
    let newer = reader.range(pe, 4)?.offset;
    result.dos_stub = Some(super::DosStub::new(&stub, reader.slice.offset, newer));
    result.inspection = Some(Box::new(inspection));
    Ok(result)
}
