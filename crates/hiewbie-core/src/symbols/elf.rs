//! Section-backed symbols and static ELF loader inventories.

use crate::file_text;
use std::collections::{BTreeMap, BTreeSet};

use super::{
    ArmMapping, ArmMappingKind, BinaryFormat, ElfSymbolRow, Endian, Executable, FormatError,
    MAX_SYMBOL_NAME_BYTES, MAX_SYMBOLS, Reader, Symbol, SymbolKind, SymbolTable, SymbolTarget,
    VirtualAddress, cut_name, merged_spans, row, u16_at, u32_at, u64_at,
};
use crate::document::MAX_READ_BYTES;
use crate::formats::compressed::{LogicalLocation, LogicalOffset};
use crate::formats::elf::metadata::{Contents, Metadata};
use crate::formats::elf::sections::Section;
use crate::formats::elf::{DynamicMetadata, Layout, SHN_LORESERVE, SHN_XINDEX};
use crate::formats::{FileRange, MAX_FORMAT_ENTRIES, Machine};
use crate::{ByteSource, FileOffset};

mod arm_mapping;
pub(crate) use arm_mapping::{ArmMappingInventory, ElfMappingLoad};
mod dynamic;
mod powerpc;
pub(crate) use dynamic::{ElfBranchPointers, ElfReferenceLoad, ElfReferenceMetadata};

use arm_mapping::Marker;

/// HIEW 8.63 shows an entry whose name cannot be read this way.
const UNREADABLE_NAME: &str = "*BADPTR*";

const SHT_SYMTAB: u32 = 2;
const SHT_STRTAB: u32 = 3;
const SHT_NOBITS: u32 = 8;
const SHT_DYNSYM: u32 = 11;
const SHT_SYMTAB_SHNDX: u32 = 18;
const SHF_ALLOC: u64 = 2;
const SHF_COMPRESSED: u64 = 0x800;
const SHN_ABS: u16 = 0xfff1;
const SHN_COMMON: u16 = 0xfff2;

#[derive(Clone, Copy)]
enum SectionEncoding {
    Plain,
    LegacyCompressed,
    Unavailable,
}

struct TargetSections<'a> {
    sections: &'a [Section],
    names: Option<&'a Section>,
    layout: &'a Layout,
    metadata: Metadata,
    decoded_names: Option<Contents>,
    loader_records: BTreeSet<FileOffset>,
    arm_markers: Vec<Marker>,
    encodings: BTreeMap<usize, SectionEncoding>,
}

impl TargetSections<'_> {
    fn contents<S: ByteSource>(
        &mut self,
        reader: &mut Reader<'_, S>,
        section: &Section,
    ) -> Result<Contents, FormatError> {
        let legacy = section.flags & SHF_COMPRESSED == 0
            && matches!(
                self.encoding(reader, section.index)?,
                SectionEncoding::LegacyCompressed
            );
        let canceled = reader.canceled;
        self.metadata.contents(
            self.layout,
            section,
            legacy,
            reader.slice,
            canceled,
            |at, bytes| reader.read_into(at, bytes),
        )
    }

    fn encoding<S: ByteSource>(
        &mut self,
        reader: &mut Reader<'_, S>,
        index: usize,
    ) -> Result<SectionEncoding, FormatError> {
        if let Some(&encoding) = self.encodings.get(&index) {
            return Ok(encoding);
        }
        let encoding = match self.read_encoding(reader, index) {
            Ok(encoding) => encoding,
            Err(error @ FormatError::Document(_)) => return Err(error),
            Err(_) => SectionEncoding::Unavailable,
        };
        self.encodings.insert(index, encoding);
        Ok(encoding)
    }

    fn read_encoding<S: ByteSource>(
        &self,
        reader: &mut Reader<'_, S>,
        index: usize,
    ) -> Result<SectionEncoding, FormatError> {
        let name = u64::from(self.sections[index].name);
        if name == 0 {
            return Ok(SectionEncoding::Plain);
        }
        if let Some(contents) = &self.decoded_names {
            let (bytes, _) = contents.string_prefix(name as u32, MAX_SYMBOL_NAME_BYTES)?;
            return Ok(if bytes.starts_with(b".zdebug") {
                SectionEncoding::LegacyCompressed
            } else {
                SectionEncoding::Plain
            });
        }
        let Some(names) = self.names.filter(|names| {
            names.kind == SHT_STRTAB && names.flags & SHF_COMPRESSED == 0 && name < names.size
        }) else {
            return Ok(SectionEncoding::Unavailable);
        };
        reader.range(names.offset, names.size)?;
        if reader.read::<1>(names.offset)?[0] != 0
            || reader.read::<1>(names.offset + names.size - 1)?[0] != 0
        {
            return Ok(SectionEncoding::Unavailable);
        }
        // GNU compression is identified by the section-name prefix, without
        // SHF_COMPRESSED. Cache only referenced sections and read at most seven
        // name bytes; corrupt ZLIB payloads must not acquire raw file targets.
        let mut prefix = [0; 7];
        let length = (names.size - name).min(prefix.len() as u64) as usize;
        reader.read_into(names.offset + name, &mut prefix[..length])?;
        Ok(if prefix == *b".zdebug" {
            SectionEncoding::LegacyCompressed
        } else {
            SectionEncoding::Plain
        })
    }
}

#[derive(Clone, Copy, Debug)]
struct Entry {
    name: u32,
    value: u64,
    size: u64,
    binding: u8,
    kind: u8,
    other: u8,
    section: u16,
}

pub(super) fn parse<S: ByteSource>(
    reader: &mut Reader<'_, S>,
    image: &Executable,
) -> Result<SymbolTable, FormatError> {
    let mut layout = Layout::read(reader.slice, |at, bytes| reader.read_into(at, bytes))?;
    if layout.format != image.format || layout.endian != image.endian {
        return Err(reader.invalid("ELF header disagrees with executable metadata", 0));
    }
    let file_type = layout.file_type;
    let mut result = SymbolTable::new(image);
    let has_arm_mappings = ArmMapping::applies_to(image);
    let has_loader = matches!(file_type, 2 | 3) && image.elf_dynamic.is_some();
    let sections = if let Some(error) = layout.section_problem.take() {
        Err(error)
    } else if !matches!(file_type, 1..=3) && layout.sections.count() != 0 {
        return Err(FormatError::Unsupported("symbols for this ELF file type"));
    } else {
        read_sections(reader, &layout)
    };
    let sections = match sections {
        Ok(sections) => sections,
        Err(error @ FormatError::Document(_)) => return Err(error),
        Err(error) if has_loader => {
            result.arm_mappings_incomplete = has_arm_mappings;
            reader.note(
                &mut result,
                &format!("ELF symbol sections unavailable: {error}"),
            )?;
            Vec::new()
        }
        Err(error) => return Err(error),
    };
    if let Some(error) = &layout.section_name_problem {
        reader.note(
            &mut result,
            &format!("ELF section names unavailable: {error}"),
        )?;
    }
    let mut targets = TargetSections {
        sections: &sections,
        names: layout
            .section_name_index()
            .and_then(|index| sections.get(index)),
        encodings: BTreeMap::new(),
        layout: &layout,
        metadata: Metadata::default(),
        decoded_names: None,
        loader_records: BTreeSet::new(),
        arm_markers: Vec::new(),
    };
    if let Some(names) = targets
        .names
        .filter(|names| names.kind == SHT_STRTAB && names.flags & SHF_COMPRESSED != 0)
    {
        match targets.contents(reader, names) {
            Ok(logical) => targets.decoded_names = Some(logical),
            Err(error @ FormatError::Document(_)) => return Err(error),
            Err(error) => reader.note(
                &mut result,
                &format!("ELF decoded section names unavailable: {error}"),
            )?,
        }
    }
    let (loader_complete, mut records) = match &image.elf_dynamic {
        Some(DynamicMetadata::Table(table)) if has_loader => {
            let compressed = compressed_spans(reader, image, &mut targets)?;
            dynamic::parse(reader, image, &mut result, table, &compressed)?
        }
        Some(DynamicMetadata::Unavailable) if has_loader => {
            let message = image
                .notes
                .iter()
                .find(|note| note.starts_with("ELF PT_DYNAMIC unavailable"));
            reader.note(
                &mut result,
                message.map_or(
                    "ELF PT_DYNAMIC unavailable; use remaining section or raw bytes.",
                    String::as_str,
                ),
            )?;
            (false, 0)
        }
        _ => (false, 0),
    };
    if !has_loader && !sections.is_empty() {
        reader.note(&mut result, "ELF section-backed symbol coverage; runtime library bindings and relocation slots are unresolved.")?;
    }
    if !loader_complete
        && sections
            .iter()
            .any(|section| matches!(section.kind, 0x6fff_fffd..=0x6fff_ffff))
    {
        reader.note(
            &mut result,
            "ELF version sections are present; section-backed base names can have different unresolved symbol versions.",
        )?;
    }
    let extended = match extended_index_tables(reader, &sections) {
        Ok(tables) => Some(tables),
        Err(error) if has_loader => {
            result.arm_mappings_incomplete |=
                has_arm_mappings && sections.iter().any(|section| section.kind == SHT_SYMTAB);
            reader.note(
                &mut result,
                &format!("ELF section-backed symbol indices unavailable: {error}"),
            )?;
            None
        }
        Err(error) => return Err(error),
    };
    targets.loader_records = result
        .entries
        .iter()
        .map(|symbol| symbol.record.offset)
        .collect();
    let mut found_table = false;
    if let Some(extended) = extended {
        for (index, section) in sections.iter().enumerate() {
            if !matches!(section.kind, SHT_SYMTAB | SHT_DYNSYM)
                || (section.kind == SHT_DYNSYM && loader_complete)
            {
                continue;
            }
            found_table = true;
            let indices = extended.get(&index).map(|&at| &sections[at]);
            let mut encoded = false;
            for candidate in [Some(section), indices, sections.get(section.link as usize)]
                .into_iter()
                .flatten()
            {
                encoded |= candidate.flags & SHF_COMPRESSED != 0
                    || matches!(
                        targets.encoding(reader, candidate.index)?,
                        SectionEncoding::LegacyCompressed
                    );
            }

            let (entries_start, text_start, notes_start, records_start, markers_start) = (
                result.entries.len(),
                reader.text_bytes,
                result.notes.len(),
                records,
                targets.arm_markers.len(),
            );
            let parsed = parse_table(
                reader,
                image,
                &mut result,
                &mut targets,
                (section, indices),
                file_type,
                &mut records,
            );
            match parsed {
                Ok(()) => {}
                Err(error @ FormatError::Document(_)) => return Err(error),
                Err(error) if has_loader || encoded => {
                    result.arm_mappings_incomplete |=
                        has_arm_mappings && section.kind == SHT_SYMTAB;
                    targets.arm_markers.truncate(markers_start);
                    result.entries.truncate(entries_start);
                    result.logical_records.retain(|&row, _| row < entries_start);
                    result.logical_targets.retain(|&row, _| row < entries_start);
                    result.notes.truncate(notes_start);
                    reader.text_bytes = text_start;
                    records = records_start;
                    reader.note(
                        &mut result,
                        &format!("ELF symbol section {index} unavailable: {error}"),
                    )?;
                }
                Err(error) => return Err(error),
            }
        }
    }
    if !found_table && !has_loader {
        reader.note(
            &mut result,
            "No ELF symbol-table sections or usable PT_DYNAMIC were found; no dynamic inventory is established.",
        )?;
    } else if found_table && result.entries.is_empty() {
        reader.note(
            &mut result,
            "ELF symbol tables contain no available named records.",
        )?;
    }
    let (mappings, incomplete) = arm_mapping::ranges(
        reader,
        image,
        targets.sections,
        &mut targets.arm_markers,
        file_type,
    );
    result.arm_mappings = mappings;
    result.arm_mappings_incomplete |= incomplete;
    dynamic::library_rows(reader, image, &mut result, &sections)?;
    Ok(result)
}

pub(super) fn start_reference_load<S: ByteSource>(
    reader: &mut Reader<'_, S>,
    image: &Executable,
) -> Result<ElfReferenceLoad, FormatError> {
    let Some(DynamicMetadata::Table(table)) = &image.elf_dynamic else {
        return Err(FormatError::Unsupported(
            "ELF dynamic relocation metadata is unavailable",
        ));
    };
    ElfReferenceLoad::new(reader, image, table, relocation_compressed_spans(image))
}

/// The names of the libraries that the image needs, in its order.
pub(super) fn libraries<S: ByteSource>(
    reader: &mut Reader<'_, S>,
    image: &Executable,
) -> Result<Vec<String>, FormatError> {
    match &image.elf_dynamic {
        Some(DynamicMetadata::Table(table)) => {
            dynamic::libraries(reader, image, table, &relocation_compressed_spans(image))
        }
        // The notes of the image say why a table is unavailable.
        Some(DynamicMetadata::Unavailable) | None => Ok(Vec::new()),
    }
}

pub(super) fn branch_pointers<S: ByteSource>(
    reader: &mut Reader<'_, S>,
    image: &Executable,
) -> Result<ElfBranchPointers, FormatError> {
    let Some(DynamicMetadata::Table(table)) = &image.elf_dynamic else {
        return Err(FormatError::Unsupported(
            "ELF dynamic relocation metadata is unavailable",
        ));
    };
    dynamic::branch_pointers(reader, image, table, &relocation_compressed_spans(image))
}

fn relocation_compressed_spans(image: &Executable) -> Vec<(u64, u64)> {
    merged_spans(
        image
            .compressed_sections()
            .iter()
            .filter_map(|section| {
                let start = section
                    .compression_header
                    .offset
                    .get()
                    .checked_sub(image.slice.offset.get())?;
                let end = section
                    .payload
                    .end()
                    .ok()?
                    .get()
                    .checked_sub(image.slice.offset.get())?;
                Some((start, end))
            })
            .collect(),
    )
}

// GNU .zdebug markers live in the section name table. Unavailable section
// names cannot invalidate an independent PT_LOAD mapping. Explicit compression
// and recognizable legacy compression still rule out raw interpreted spans.
fn compressed_spans<S: ByteSource>(
    reader: &mut Reader<'_, S>,
    image: &Executable,
    targets: &mut TargetSections<'_>,
) -> Result<Vec<(u64, u64)>, FormatError> {
    let mapped = merged_spans(
        image
            .regions
            .iter()
            .filter_map(|region| {
                let start = region
                    .file
                    .offset
                    .get()
                    .checked_sub(image.slice.offset.get())?;
                Some((start, start.checked_add(region.file.len)?))
            })
            .collect(),
    );
    let mut compressed = Vec::new();
    for (index, section) in targets.sections.iter().enumerate() {
        if matches!(section.kind, 0 | SHT_NOBITS) || section.size == 0 {
            continue;
        }
        let end = section.offset.saturating_add(section.size);
        let at = mapped.partition_point(|&(_, end)| end <= section.offset);
        if mapped.get(at).is_some_and(|&(start, _)| start < end)
            && (section.flags & SHF_COMPRESSED != 0
                || matches!(
                    targets.encoding(reader, index)?,
                    SectionEncoding::LegacyCompressed
                ))
        {
            compressed.push((section.offset, end));
        }
    }
    Ok(merged_spans(compressed))
}

/// The largest stride of section headers, in headers, whose padding is read.
const MAX_PADDED_STRIDE: usize = 4;

fn read_sections<S: ByteSource>(
    reader: &mut Reader<'_, S>,
    layout: &Layout,
) -> Result<Vec<Section>, FormatError> {
    let table = &layout.sections;
    let size = table.minimum_stride;
    let count = table.count();
    let mut sections = Vec::with_capacity(count);
    // The padding of a large table is read too, so that it does not take one
    // request for each entry. Wide padding costs more than the requests.
    let narrow = table.stride <= MAX_PADDED_STRIDE * size;
    let (width, batch) = if table.stride == size || count > MAX_FORMAT_ENTRIES && narrow {
        (table.stride, (MAX_READ_BYTES / table.stride).max(1))
    } else {
        (size, 1)
    };
    let mut buffer = vec![0; batch.min(count) * width];
    for first in (0..count).step_by(batch) {
        let bytes = &mut buffer[..batch.min(count - first) * width];
        let at = table.offset + first as u64 * table.stride as u64;
        if narrow {
            reader.read_into(at, bytes)?;
        } else {
            reader.read_apart(at, bytes)?;
        }
        for (index, bytes) in bytes.chunks_exact(width).enumerate() {
            sections.push(Section::from_header(&bytes[..size], first + index, layout));
        }
    }
    Ok(sections)
}

fn extended_index_tables<S: ByteSource>(
    reader: &Reader<'_, S>,
    sections: &[Section],
) -> Result<BTreeMap<usize, usize>, FormatError> {
    let mut tables = BTreeMap::new();
    for (index, section) in sections.iter().enumerate() {
        if section.kind != SHT_SYMTAB_SHNDX {
            continue;
        }
        let link = section.link as usize;
        if section.info != 0
            || !sections
                .get(link)
                .is_some_and(|linked| matches!(linked.kind, SHT_SYMTAB | SHT_DYNSYM))
        {
            return Err(reader.invalid(
                "ELF index table must link to a symbol table",
                section.header,
            ));
        }
        if tables.insert(link, index).is_some() {
            return Err(reader.invalid("duplicate ELF symbol section index table", section.header));
        }
    }
    Ok(tables)
}

fn parse_table<S: ByteSource>(
    reader: &mut Reader<'_, S>,
    image: &Executable,
    result: &mut SymbolTable,
    targets: &mut TargetSections<'_>,
    (section, indices): (&Section, Option<&Section>),
    file_type: u16,
    records: &mut u64,
) -> Result<(), FormatError> {
    let sections = targets.sections;
    let is_64 = image.format == BinaryFormat::Elf64;
    let entry_size = if is_64 { 24 } else { 16 };
    let encoded = section.flags & SHF_COMPRESSED != 0
        || matches!(
            targets.encoding(reader, section.index)?,
            SectionEncoding::LegacyCompressed
        );
    let decoded = if encoded {
        Some(targets.contents(reader, section)?)
    } else {
        None
    };
    let len = decoded.as_ref().map_or(section.size, Contents::len);
    if section.entry_size < entry_size || !len.is_multiple_of(section.entry_size) {
        return Err(reader.invalid("invalid ELF symbol table entry size", section.header));
    }
    if section.entry_size > entry_size {
        reader.note(
            result,
            "ELF symbol entries have an extended stride; record navigation covers the standard fields, and trailing bytes are not interpreted.",
        )?;
    }
    let count = len / section.entry_size;
    *records = records
        .checked_add(count)
        .filter(|total| *total <= MAX_SYMBOLS as u64)
        .ok_or(FormatError::Limit {
            resource: "ELF symbol records",
            limit: MAX_SYMBOLS,
        })?;
    let contents = match decoded {
        Some(contents) => contents,
        None => targets.contents(reader, section)?,
    };
    if u64::from(section.info) > count || (count != 0 && section.info == 0) {
        reader.note(
            result,
            "The ELF index of the first non-local symbol is out of range.",
        )?;
    }
    let indices = if let Some(indices) = indices {
        let store = targets.contents(reader, indices)?;
        if indices.entry_size != 4 || store.len() != count * 4 {
            return Err(reader.invalid(
                "ELF index table must contain one word per symbol",
                indices.header,
            ));
        }
        let mut bytes = vec![0; store.len() as usize];
        if let Contents::Stored { offset, .. } = store {
            bytes = reader.bytes(offset, bytes.len())?;
        } else {
            store.read(0, &mut bytes, |at, bytes| reader.read_into(at, bytes))?;
        }
        Some(bytes)
    } else {
        None
    };
    let strings = sections
        .get(section.link as usize)
        .filter(|strings| strings.kind == SHT_STRTAB)
        .ok_or_else(|| {
            reader.invalid("ELF symbols require a linked string table", section.header)
        })?;
    let strings = targets.contents(reader, strings)?;
    let powerpc = powerpc::Functions::new(image);
    for index in 0..count {
        let relative = index * section.entry_size;
        let (record, logical_record) = contents.record(relative, entry_size, reader.slice)?;
        let at = record.offset.get() - reader.slice.offset.get();
        let entry = if logical_record.is_some() {
            let mut bytes = [0; 24];
            contents.read(relative, &mut bytes[..entry_size as usize], |at, bytes| {
                reader.read_into(at, bytes)
            })?;
            decode_entry(&bytes, is_64, image.endian)
        } else {
            read_entry(reader, at, is_64, image.endian)?
        };
        // Every stored entry keeps a SymTbl row; the record limit above bounds them.
        let stored_row = result.elf_rows.len();
        result.elf_rows.push(ElfSymbolRow {
            table: section.index,
            index,
            name: String::new(),
            value: entry.value,
            size: entry.size,
            binding: entry.binding,
            kind: entry.kind,
            other: entry.other,
            section: entry.section,
            record,
            symbol: None,
        });
        if logical_record.is_none() && targets.loader_records.contains(&record.offset) {
            // The loader already supplied this symbol; the row still needs its name.
            result.elf_rows[stored_row].name = match row(entry_name(reader, &strings, entry.name))?
            {
                Ok(name) => name,
                Err(_) => UNREADABLE_NAME.to_owned(),
            };
            continue;
        }
        let extended_index = indices
            .as_deref()
            .map_or(0, |bytes| u32_at(bytes, index as usize * 4, image.endian));
        if index == 0 {
            if entry.name != 0
                || entry.value != 0
                || entry.size != 0
                || entry.binding != 0
                || entry.kind != 0
                || entry.other != 0
                || entry.section != 0
            {
                reader.note(result, "The reserved ELF symbol zero is not empty.")?;
            }
            continue;
        }
        if (index < u64::from(section.info)) != (entry.binding == 0) {
            reader.note(
                result,
                "Local ELF symbols disagree with the count in their section header.",
            )?;
        }
        if entry.name == 0 {
            reader.note(
                result,
                "Unnamed ELF entries, including section symbols, are omitted.",
            )?;
            continue;
        }
        let (name, name_problem) = match row(entry_name(reader, &strings, entry.name))? {
            Ok(name) => (name, None),
            Err(error) => (UNREADABLE_NAME.to_owned(), Some(error)),
        };
        result.elf_rows[stored_row].name.clone_from(&name);
        let visible = matches!(entry.other & 3, 0 | 3);
        let external = matches!(entry.binding, 1 | 2);
        let kind = if entry.section == 0 && external {
            SymbolKind::Import
        } else if section.kind == SHT_DYNSYM && external && visible && entry.section != 0 {
            SymbolKind::Export
        } else {
            SymbolKind::Defined
        };
        if entry.binding > 2 || entry.kind > 6 || powerpc.has_unknown_bits(entry) {
            reader.note(
                result,
                "ELF OS/processor-specific symbol attributes are shown numerically; their binding/type extensions are not resolved.",
            )?;
        }
        let (section_index, placed) =
            match symbol_section_index(entry.section, extended_index, sections.len()) {
                Ok(index) => {
                    let placed = target(reader, image, targets, index, entry, file_type);
                    (index, row(placed)?.map_err(|error| error.to_string()))
                }
                Err(message) => (None, Err(message.to_owned())),
            };
        let (target, interpretation) = match placed {
            Ok((target, interpretation)) => (target, interpretation.to_owned()),
            Err(problem) => (SymbolTarget::Unavailable, problem),
        };
        if section.kind == SHT_SYMTAB
            && ArmMapping::applies_to(image)
            && let Some(marker_kind) = Marker::kind(image.machine, &name)
        {
            if let Some(section_index) = section_index {
                let mapped = &sections[section_index];
                if mapped.kind != SHT_NOBITS && (file_type == 1 || mapped.flags & SHF_ALLOC != 0) {
                    targets.arm_markers.push(Marker::new(
                        image,
                        section_index,
                        entry,
                        marker_kind,
                        target,
                    ));
                }
            } else {
                // Without its section a marker cannot separate code from data.
                result.arm_mappings_incomplete = true;
            }
        }
        let table_name = if section.kind == SHT_DYNSYM {
            "dynsym"
        } else {
            "symtab"
        };
        let row = result.entries.len();
        let mut detail = format!(
            "ELF {table_name}; {}; {}; {}; value 0x{:X}; section {}; {interpretation}",
            binding_name(entry.binding),
            type_name(entry.kind),
            visibility_name(powerpc.plain(entry).other),
            entry.value,
            section_index.unwrap_or(usize::from(entry.section)),
        );
        detail += &powerpc.note(entry, target.file_offset(image).ok());
        if let Some(problem) = name_problem {
            use std::fmt::Write as _;
            let _ = write!(detail, "; name unavailable: {problem}");
            // The entry may have been a mapping symbol.
            result.arm_mappings_incomplete |= ArmMapping::applies_to(image);
            reader.note(
                result,
                "ELF symbols whose name cannot be read are shown as *BADPTR*.",
            )?;
        }
        if let Some(location) = logical_record {
            use std::fmt::Write as _;
            let _ = write!(
                detail,
                "; decoded symbol entry in section[{}] L+{:X}+{:X}",
                location.section,
                location.offset.get(),
                location.len
            );
            result.logical_records.insert(row, location);
        }
        if let Some(section) = section_index.filter(|_| matches!(target, SymbolTarget::Unavailable))
            && let Some(location) =
                logical_definition(reader, targets, section, entry, (file_type, image.machine))?
        {
            use std::fmt::Write as _;
            let _ = write!(
                detail,
                "; decoded target in section[{}] L+{:X}+{:X}",
                location.section,
                location.offset.get(),
                location.len
            );
            result.logical_targets.insert(row, location);
        }
        result.elf_rows[stored_row].symbol = Some(result.entries.len());
        reader.push(
            result,
            Symbol {
                name,
                label: false,
                kind,
                library: None,
                ordinal: None,
                target,
                record,
                size: Some(entry.size),
                detail,
            },
        )?;
    }
    Ok(())
}

fn entry_name<S: ByteSource>(
    reader: &mut Reader<'_, S>,
    strings: &Contents,
    name: u32,
) -> Result<String, FormatError> {
    Ok(match strings {
        Contents::Stored { offset, len } => {
            let at = *offset + u64::from(name);
            if u64::from(name) >= *len {
                return Err(reader.invalid("ELF symbol name is outside its string table", at));
            }
            reader.c_string(at, *offset + *len)?
        }
        Contents::Logical(_) => {
            let (bytes, longer) = strings.string_prefix(name, MAX_SYMBOL_NAME_BYTES)?;
            let mut bytes = bytes.to_vec();
            if longer {
                cut_name(&mut bytes);
            }
            file_text(&bytes)
        }
    })
}

// Resolve the standard and extended encodings before interpreting the symbol.
fn symbol_section_index(
    stored: u16,
    extended: u32,
    section_count: usize,
) -> Result<Option<usize>, &'static str> {
    match stored {
        SHN_XINDEX
            if extended >= u32::from(SHN_LORESERVE) && (extended as usize) < section_count =>
        {
            Ok(Some(extended as usize))
        }
        SHN_XINDEX => Err("missing or invalid ELF extended symbol section index"),
        _ if extended != 0 => Err("ELF index table has a value for a non-extended symbol"),
        1..SHN_LORESERVE if usize::from(stored) < section_count => Ok(Some(usize::from(stored))),
        1..SHN_LORESERVE => Err("ELF symbol section index is out of range"),
        _ => Ok(None),
    }
}

fn read_entry<S: ByteSource>(
    reader: &mut Reader<'_, S>,
    at: u64,
    is_64: bool,
    endian: Endian,
) -> Result<Entry, FormatError> {
    if is_64 {
        Ok(decode_entry(&reader.read::<24>(at)?, true, endian))
    } else {
        Ok(decode_entry(&reader.read::<16>(at)?, false, endian))
    }
}

fn decode_entry(bytes: &[u8], is_64: bool, endian: Endian) -> Entry {
    let (name, value, size, info, other, section) = if is_64 {
        (
            u32_at(bytes, 0, endian),
            u64_at(bytes, 8, endian),
            u64_at(bytes, 16, endian),
            bytes[4],
            bytes[5],
            u16_at(bytes, 6, endian),
        )
    } else {
        (
            u32_at(bytes, 0, endian),
            u64::from(u32_at(bytes, 4, endian)),
            u64::from(u32_at(bytes, 8, endian)),
            bytes[12],
            bytes[13],
            u16_at(bytes, 14, endian),
        )
    };
    Entry {
        name,
        value,
        size,
        binding: info >> 4,
        kind: info & 15,
        other,
        section,
    }
}

fn logical_definition<S: ByteSource>(
    reader: &mut Reader<'_, S>,
    targets: &mut TargetSections<'_>,
    index: usize,
    entry: Entry,
    (file_type, machine): (u16, Machine),
) -> Result<Option<LogicalLocation>, FormatError> {
    if file_type != 1 || !matches!(entry.kind, 0..=3) {
        return Ok(None);
    }
    let section = targets.sections[index];
    if section.flags & SHF_COMPRESSED == 0
        && !matches!(
            targets.encoding(reader, index)?,
            SectionEncoding::LegacyCompressed
        )
    {
        return Ok(None);
    }
    let contents = match targets.contents(reader, &section) {
        Ok(contents) => contents,
        Err(error @ FormatError::Document(_)) => return Err(error),
        Err(_) => return Ok(None),
    };
    let len = entry.size.max(1);
    let value = if machine == Machine::Arm && entry.kind == 2 {
        entry.value & !1
    } else {
        entry.value
    };
    if value >= contents.len() || len > contents.len() - value {
        return Ok(None);
    }
    Ok(Some(LogicalLocation {
        section: index,
        offset: LogicalOffset::new(value),
        len,
    }))
}

fn target<S: ByteSource>(
    reader: &mut Reader<'_, S>,
    image: &Executable,
    sections: &mut TargetSections<'_>,
    section_index: Option<usize>,
    entry: Entry,
    file_type: u16,
) -> Result<(SymbolTarget, &'static str), FormatError> {
    let unavailable = SymbolTarget::Unavailable;
    let Some(section_index) = section_index else {
        let detail = match entry.section {
            0 => "undefined; no resolved definition or import slot",
            SHN_ABS => "absolute value; no section-backed target",
            SHN_COMMON => "unallocated common; value is alignment",
            _ => "reserved section index; target not interpreted",
        };
        return Ok((unavailable, detail));
    };
    let section = sections.sections[section_index];
    if entry.kind == 6 {
        return Ok((unavailable, "TLS offset; no process-independent address"));
    }
    if entry.kind == 4 {
        return Ok((unavailable, "source-file symbol; not an address"));
    }
    if entry.kind == 5 && file_type == 1 {
        return Ok((
            unavailable,
            "relocatable common symbol; no allocated target",
        ));
    }
    if entry.kind > 6 {
        return Ok((
            unavailable,
            "OS/processor-specific symbol type; target not interpreted",
        ));
    }
    if section.kind == SHT_NOBITS {
        return Ok((unavailable, "zero-fill section; no file-backed target"));
    }
    if section.kind == 0 || section.flags & SHF_COMPRESSED != 0 {
        return Ok((
            unavailable,
            "null or compressed section; no direct file target",
        ));
    }
    match sections.encoding(reader, section_index)? {
        SectionEncoding::Plain => {}
        SectionEncoding::LegacyCompressed => {
            return Ok((
                unavailable,
                "GNU .zdebug compressed section; no direct file target",
            ));
        }
        SectionEncoding::Unavailable => {
            return Ok((
                unavailable,
                "section-name metadata unavailable; compression and file target not established",
            ));
        }
    }
    reader.range(section.offset, section.size)?;
    let arm_function = image.machine == Machine::Arm && entry.kind == 2;
    let thumb = arm_function && entry.value & 1 != 0;
    let state = mips_state(image.machine, entry.kind, entry.other);
    let value = if thumb || state == Some(true) {
        entry.value & !1
    } else {
        entry.value
    };
    let relative = if file_type == 1 {
        Some(value)
    } else if section.flags & SHF_ALLOC != 0 {
        value.checked_sub(section.address)
    } else {
        return Ok((
            unavailable,
            "non-allocated section; no mapped virtual target",
        ));
    };
    let Some(relative) = relative
        .filter(|relative| *relative < section.size && entry.size <= section.size - *relative)
    else {
        return Ok((
            unavailable,
            "section boundary or out-of-section value; no backed byte",
        ));
    };
    // The section extent is checked above, and relative is strictly inside it.
    let file = reader.range(section.offset + relative, 1)?.offset;
    if file_type == 1 {
        return Ok(if let Some(odd) = state {
            (
                SymbolTarget::StateFile { offset: file, odd },
                "relocatable section offset; no linked virtual address",
            )
        } else if thumb {
            (SymbolTarget::ThumbFile(file), "relocatable Thumb function")
        } else if arm_function && value.is_multiple_of(4) {
            (SymbolTarget::ArmFile(file), "relocatable ARM function")
        } else {
            (
                SymbolTarget::File(file),
                "relocatable section offset; no linked virtual address",
            )
        });
    }
    let address = VirtualAddress::new(value);
    if image.va_to_file(address).ok() != Some(file) {
        return Ok((
            unavailable,
            "section and load mapping do not provide the same unique file byte",
        ));
    }
    Ok((
        if let Some(odd) = state {
            SymbolTarget::State { address, odd }
        } else if thumb {
            SymbolTarget::Thumb(VirtualAddress::new(entry.value))
        } else if arm_function {
            SymbolTarget::Arm(address)
        } else {
            SymbolTarget::Virtual(address)
        },
        if state == Some(true) {
            mips_state_name(entry.other)
        } else if thumb {
            "Thumb function address"
        } else if arm_function {
            "ARM function address"
        } else {
            "link-time virtual address"
        },
    ))
}

/// Bit 0 of a pointer to a MIPS function: `st_other` marks MIPS16 and
/// microMIPS code, whose symbol values can have the bit or not.
fn mips_state(machine: Machine, kind: u8, other: u8) -> Option<bool> {
    const EM_MIPS: u32 = 8;
    const EM_MIPS_RS3_LE: u32 = 10;
    (kind == 2 && matches!(machine, Machine::Other(EM_MIPS | EM_MIPS_RS3_LE)))
        .then_some(other & 0xf0 == 0xf0 || other & 0xc0 == 0x80)
}

fn mips_state_name(other: u8) -> &'static str {
    if other & 0xf0 == 0xf0 {
        "MIPS16 function address"
    } else {
        "microMIPS function address"
    }
}

fn binding_name(binding: u8) -> String {
    match binding {
        0 => "local".to_owned(),
        1 => "global".to_owned(),
        2 => "weak".to_owned(),
        value => format!("binding {value}"),
    }
}

fn type_name(kind: u8) -> String {
    match kind {
        0 => "notype".to_owned(),
        1 => "object".to_owned(),
        2 => "function".to_owned(),
        3 => "section".to_owned(),
        4 => "file".to_owned(),
        5 => "common".to_owned(),
        6 => "TLS".to_owned(),
        value => format!("type {value}"),
    }
}

fn visibility_name(other: u8) -> String {
    let name = match other & 3 {
        0 => "default",
        1 => "internal",
        2 => "hidden",
        _ => "protected",
    };
    if other & !3 == 0 {
        name.to_owned()
    } else {
        format!("{name} (other 0x{other:02X})")
    }
}

#[cfg(test)]
#[path = "elf_tests.rs"]
mod tests;
