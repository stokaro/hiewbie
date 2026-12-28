//! Bounded load commands and section metadata from Apple's published layouts.

use std::ops::Range;

use super::super::mapping_conflicts::connected_to_invalid;
use super::super::{
    BinaryFormat, Endian, Executable, FileRange, FormatError, MAX_FORMAT_ENTRIES,
    MAX_FORMAT_RECORDS, Machine, Reader, Region, StructureKind, StructureRecord, StructureStatus,
    VirtualAddress, image, name, u32_at, u64_at,
};
use super::{machine, relocations, threads};
use crate::ByteSource;

pub(super) struct Section {
    pub label: String,
    pub name: String,
    pub address: u64,
    pub size: u64,
    pub file: Option<FileRange>,
    pub header: FileRange,
    pub record_index: usize,
    pub relocations: u64,
    pub relocation_count: usize,
    pub geometry_verified: bool,
    pub instructions: bool,
    zero_fill: bool,
}

#[derive(Default)]
pub(super) struct SectionInventory {
    pub entries: Vec<Section>,
    first_unknown_ordinal: Option<usize>,
    pub uninspected_virtual_ranges: Vec<Range<u64>>,
    damaged_segment_claims: Vec<(Range<u64>, Range<u64>)>,
    damaged_text_segment: bool,
}

impl SectionInventory {
    pub fn ordinal_available(&self, ordinal: usize) -> bool {
        self.first_unknown_ordinal
            .is_none_or(|first_unknown| ordinal < first_unknown)
    }

    fn exclude_unavailable_mappings(&self, regions: &mut Vec<Region>, object_file: bool) -> bool {
        let section_ranges = if object_file {
            self.uninspected_virtual_ranges.as_slice()
        } else {
            &[]
        };
        let damaged_count = self.damaged_segment_claims.len() + section_ranges.len();
        if damaged_count == 0 {
            return false;
        }

        let original_len = regions.len();
        let mapping_count = original_len + damaged_count;
        let file_ranges = regions.iter().map(|region| {
            let start = region.file.offset.get();
            start..start + region.file.len.min(region.memory_size)
        });
        let virtual_ranges = regions.iter().map(|region| {
            let start = region.address.get();
            start..start + region.memory_size
        });
        let excluded = connected_to_invalid(
            mapping_count,
            file_ranges
                .chain(
                    self.damaged_segment_claims
                        .iter()
                        .map(|(range, _)| range.clone()),
                )
                .chain(std::iter::repeat_n(0..0, section_ranges.len())),
            virtual_ranges
                .chain(
                    self.damaged_segment_claims
                        .iter()
                        .map(|(_, range)| range.clone()),
                )
                .chain(section_ranges.iter().cloned()),
            (original_len..mapping_count).collect(),
        );
        let mut keep = 0;
        regions.retain(|_| {
            let available = !excluded[keep];
            keep += 1;
            available
        });
        regions.len() != original_len
    }
}

pub(super) struct Symtab {
    pub offset: u64,
    pub count: usize,
    pub strings: u64,
    pub strings_size: u64,
    pub unavailable: Option<String>,
}

pub(super) struct DynamicRelocations {
    pub name: &'static str,
    pub offset: u64,
    pub count: usize,
    pub record_index: usize,
}

struct Segment {
    name: String,
    address: u64,
    memory_size: u64,
    file: FileRange,
    protection: u32,
    flags: u32,
    header: FileRange,
    // Stored command values for the segment table, before any clipping.
    stored_offset: u64,
    stored_file_size: u64,
    stored_sections: u32,
    stored_max_protection: u32,
}

impl Segment {
    fn backed_address(&self) -> u64 {
        self.address
            + if self.flags & 1 == 0 {
                0
            } else {
                self.memory_size - self.file.len
            }
    }
}

pub(in crate::formats) fn parse<S: ByteSource>(
    reader: &mut Reader<'_, S>,
    magic: [u8; 4],
    generation: u64,
) -> Result<Executable, FormatError> {
    let endian = if magic[0] == 0xfe {
        Endian::Big
    } else {
        Endian::Little
    };
    let bitness = if matches!(magic, [0xcf, 0xfa, 0xed, 0xfe] | [0xfe, 0xed, 0xfa, 0xcf]) {
        64
    } else {
        32
    };
    let header_size = if bitness == 64 { 32 } else { 28 };
    let mut header = [0; 32];
    reader.read_into(0, &mut header[..header_size as usize])?;
    let cpu = u32_at(&header, 4, endian);
    if matches!(
        (machine(cpu), bitness),
        (Machine::X86_64 | Machine::Aarch64, 32) | (Machine::X86 | Machine::Arm, 64)
    ) {
        return Err(reader.invalid("Mach-O CPU and header width disagree", 4));
    }
    let count = u32_at(&header, 16, endian) as usize;
    if count > MAX_FORMAT_ENTRIES {
        return Err(FormatError::Limit {
            resource: "load commands",
            limit: MAX_FORMAT_ENTRIES,
        });
    }
    let commands_size = u64::from(u32_at(&header, 20, endian));
    reader.range(header_size, commands_size)?;
    let commands_end = header_size + commands_size;
    let format = if bitness == 64 {
        BinaryFormat::MachO64
    } else {
        BinaryFormat::MachO32
    };
    let mut result = image(reader, generation, format, machine(cpu), endian, bitness);
    result.add_decode_header("Mach-O header", reader.range(0, header_size));
    result.add_decode_header(
        "Mach-O load commands",
        reader.range(header_size, commands_size),
    );
    let cpu_subtype = u32_at(&header, 8, endian);
    result.mach_o_dyld.arm64e =
        cpu == 0x0100_000c && cpu_subtype & 0x00ff_ffff == 2 && endian == Endian::Little;
    result.file_inventory.claim(reader.range(0, commands_end));
    let file_type = u32_at(&header, 12, endian);
    for (label, value, offset) in [
        ("CpuType", cpu, 4),
        ("CpuSubtype", cpu_subtype, 8),
        ("FileType", file_type, 12),
        ("CommandCount", count as u32, 16),
        ("CommandBytes", commands_size as u32, 20),
        ("Flags", u32_at(&header, 24, endian), 24),
        ("Magic", u32_at(&header, 0, endian), 0),
    ] {
        reader.field(
            &mut result,
            format!("MachO.{label}"),
            u64::from(value),
            offset,
            4,
        )?;
    }
    if bitness == 64 {
        reader.field(
            &mut result,
            "MachO.Reserved",
            u64::from(u32_at(&header, 28, endian)),
            28,
            4,
        )?;
    }
    let mut sections = SectionInventory::default();
    let mut segments = Vec::new();
    let mut symbols = None;
    let mut symtab_record: Option<usize> = None;
    let mut dynamic = Vec::new();
    let mut dysymtab_tables = Vec::new();
    let mut dysymtab = None;
    let mut dysymtab_record: Option<usize> = None;
    let mut main = None;
    let mut main_record: Option<usize> = None;
    let mut unix_entry = None;
    let mut unixthread_record: Option<usize> = None;
    let mut thread_targets = Vec::new();
    let mut inline_commands = Vec::new();
    let mut data_commands = Vec::new();
    let mut at = header_size;
    for index in 0..count {
        let mut segment_row = None;
        if commands_end - at < 8 {
            return Err(reader.invalid("Mach-O load-command header is truncated", at));
        }
        let command = reader.read::<8>(at)?;
        let kind = u32_at(&command, 0, endian);
        let size = u64::from(u32_at(&command, 4, endian));
        let alignment = if bitness == 64 { 8 } else { 4 };
        if size < 8 || size % alignment != 0 || size > commands_end - at {
            return Err(reader.invalid("Mach-O load command has invalid size or alignment", at + 4));
        }
        reader.field(
            &mut result,
            format!("Command[{index}].Type"),
            u64::from(kind),
            at,
            4,
        )?;
        reader.field(
            &mut result,
            format!("Command[{index}].Size"),
            size,
            at + 4,
            4,
        )?;
        let mut record = StructureRecord {
            name: format!("Command[{index}] 0x{kind:X}"),
            kind: StructureKind::LoadCommand,
            record: reader.range(at, size)?,
            target: None,
            status: StructureStatus::Interpreted,
            detail: String::new(),
        };
        let unique_command = match kind {
            2 => Some(("LC_SYMTAB", Some(24), &mut symtab_record)),
            5 => Some(("LC_UNIXTHREAD", None, &mut unixthread_record)),
            0xb => Some(("LC_DYSYMTAB", Some(80), &mut dysymtab_record)),
            0x8000_0028 => Some(("LC_MAIN", Some(24), &mut main_record)),
            _ => None,
        };
        if let Some((name, expected_size, seen)) = unique_command {
            record.name = format!("Command[{index}] {name}");
            let problem = if let Some(previous) = seen.replace(result.records.len()) {
                let previous = &mut result.records[previous];
                previous.target = None;
                previous.status = StructureStatus::Unsupported;
                previous.detail = format!("Mach-O {name} is duplicated. Command bytes remain raw.");
                Some("is duplicated")
            } else if expected_size.is_some_and(|expected| size != expected) {
                Some("has the wrong size")
            } else {
                None
            };
            if let Some(problem) = problem {
                record.status = StructureStatus::Unsupported;
                record.detail = format!("Mach-O {name} {problem}. Command bytes remain raw.");
                if matches!(kind, 2 | 0xb) {
                    result.file_inventory.incomplete = true;
                }
            }
        }
        match kind {
            1 | 0x19 => {
                record.name = format!(
                    "Command[{index}] {}",
                    if kind == 0x19 {
                        "LC_SEGMENT_64"
                    } else {
                        "LC_SEGMENT"
                    }
                );
                if let Some(segment) = segment(
                    reader,
                    &mut result,
                    at,
                    size,
                    index,
                    kind,
                    (file_type == 1).then_some(commands_end),
                    &mut sections,
                    &mut record,
                )? {
                    result.file_inventory.claim(Ok(segment.file));
                    record.target = Some(segment.file);
                    record.detail = format!(
                        "{} VA=0x{:X} memory=0x{:X} file=0x{:X}+0x{:X} protection=0x{:X} flags=0x{:X}{}",
                        segment.name,
                        segment.address,
                        segment.memory_size,
                        segment.file.offset.get(),
                        segment.file.len,
                        segment.protection,
                        segment.flags,
                        if segment.flags & 1 == 0 {
                            ""
                        } else {
                            "; SG_HIGHVM: zero-fill prefix, file-backed suffix"
                        },
                    );
                    segment_row = Some(crate::formats::MachOSegment {
                        name: segment.name.clone(),
                        address: segment.address,
                        memory_size: segment.memory_size,
                        offset: segment.stored_offset,
                        file_size: segment.stored_file_size,
                        max_protection: segment.stored_max_protection,
                        protection: segment.protection,
                        flags: segment.flags,
                        sections: segment.stored_sections,
                        record: 0,
                    });
                    segments.push(segment);
                }
            }
            2 if record.status == StructureStatus::Unsupported => symbols = None,
            2 => {
                let bytes = reader.read::<24>(at)?;
                let table = Symtab {
                    offset: u64::from(u32_at(&bytes, 8, endian)),
                    count: u32_at(&bytes, 12, endian) as usize,
                    strings: u64::from(u32_at(&bytes, 16, endian)),
                    strings_size: u64::from(u32_at(&bytes, 20, endian)),
                    unavailable: None,
                };
                let width = if bitness == 64 { 16 } else { 12 };
                if table.count != 0 {
                    result
                        .file_inventory
                        .claim(reader.range(table.offset, table.count as u64 * width));
                }
                if table.strings_size != 0 {
                    result
                        .file_inventory
                        .claim(reader.range(table.strings, table.strings_size));
                }
                let mut table = table;
                if let Err(error) = reader
                    .table(table.offset, table.count, width)
                    .and_then(|()| reader.range(table.strings, table.strings_size).map(|_| ()))
                {
                    table.unavailable = Some(error.to_string());
                }
                for (label, value, relative) in [
                    ("SymbolOffset", table.offset, 8),
                    ("SymbolCount", table.count as u64, 12),
                    ("StringOffset", table.strings, 16),
                    ("StringBytes", table.strings_size, 20),
                ] {
                    reader.field(
                        &mut result,
                        format!("Symtab.{label}"),
                        value,
                        at + relative,
                        4,
                    )?;
                }
                if let Some(error) = &table.unavailable {
                    record.status = StructureStatus::Unsupported;
                    record.detail = format!(
                        "nlist/string tables unavailable: {error}; descriptor remains raw; other image mappings are retained"
                    );
                } else {
                    record.target = Some(reader.range(table.offset, table.count as u64 * width)?);
                    record.detail = format!(
                        "{} bounded nlist records; string table 0x{:X}+0x{:X}; relocation references retain nlist provenance",
                        table.count,
                        reader.range(table.strings, 0)?.offset.get(),
                        table.strings_size
                    );
                }
                symbols = Some(table);
            }
            0xb if record.status == StructureStatus::Unsupported => {
                dynamic.clear();
                dysymtab_tables.clear();
                dysymtab = None;
            }
            0xb => {
                let bytes = reader.read::<80>(at)?;
                let mut descriptor =
                    super::dysymtab::Descriptor::new(result.records.len(), &bytes, endian);
                for (word, label) in [
                    "LocalSymbolIndex",
                    "LocalSymbolCount",
                    "ExternalSymbolIndex",
                    "ExternalSymbolCount",
                    "UndefinedSymbolIndex",
                    "UndefinedSymbolCount",
                    "TocOffset",
                    "TocCount",
                    "ModuleOffset",
                    "ModuleCount",
                    "ExternalReferenceOffset",
                    "ExternalReferenceCount",
                    "IndirectSymbolOffset",
                    "IndirectSymbolCount",
                    "ExternalRelocationOffset",
                    "ExternalRelocationCount",
                    "LocalRelocationOffset",
                    "LocalRelocationCount",
                ]
                .into_iter()
                .enumerate()
                {
                    let relative = 8 + word * 4;
                    reader.field(
                        &mut result,
                        format!("Dysymtab.{label}"),
                        u64::from(u32_at(&bytes, relative, endian)),
                        at + relative as u64,
                        4,
                    )?;
                }
                record.status = StructureStatus::Unsupported;
                record.detail = "Stored table descriptors and checked raw ranges. Dynamic relocation bases require loader state. Open Symbols for indirect bindings.".into();
                for (relative, label, width, relocation) in [
                    (32, "TableOfContents", 8, None),
                    (40, "Modules", if bitness == 64 { 56 } else { 52 }, None),
                    (48, "ExternalReferences", 4, None),
                    (56, "IndirectSymbols", 4, None),
                    (64, "ExternalRelocations", 8, Some("External")),
                    (72, "LocalRelocations", 8, Some("Local")),
                ] {
                    let offset = u64::from(u32_at(&bytes, relative, endian));
                    let count = u32_at(&bytes, relative + 4, endian) as usize;
                    if count == 0 {
                        continue;
                    }
                    let descriptor_field = at + relative as u64;
                    let raw_span = if offset < commands_end {
                        Err(reader.invalid(
                            "table overlaps the Mach-O header or load commands",
                            descriptor_field,
                        ))
                    } else {
                        reader
                            .table(offset, count, width)
                            .and_then(|()| reader.range(offset, count as u64 * width))
                    };
                    let (target, detail) = match raw_span {
                        Ok(span) => {
                            result.file_inventory.claim(Ok(span));
                            descriptor.table(label, offset, count, width);
                            if let Some(name) = relocation {
                                dynamic.push(DynamicRelocations {
                                    name,
                                    offset,
                                    count,
                                    record_index: result.records.len(),
                                });
                            }
                            (
                                Some(span),
                                format!("{count} entries of {width} bytes. Checked raw file span."),
                            )
                        }
                        Err(error) => {
                            result.file_inventory.incomplete = true;
                            let table = relocation.map_or_else(
                                || format!("{label} table"),
                                |name| format!("{name} relocation table"),
                            );
                            record
                                .detail
                                .push_str(&format!(" Dysymtab.{table} unavailable: {error}."));
                            (
                                None,
                                format!(
                                    "{count} entries of {width} bytes. Table unavailable: {error}."
                                ),
                            )
                        }
                    };
                    dysymtab_tables.push(StructureRecord {
                        name: format!("Dysymtab.{label}"),
                        kind: StructureKind::DataDirectory,
                        record: reader.range(descriptor_field, 8)?,
                        target,
                        status: StructureStatus::Unsupported,
                        detail,
                    });
                }
                dysymtab = Some(descriptor);
            }
            4 => {
                record.name = format!("Command[{index}] LC_THREAD");
                if let Some(entry) = threads::describe(reader, &mut result, at, index, &mut record)?
                {
                    thread_targets.push((result.records.len(), entry.address, entry.mode));
                    record
                        .detail
                        .push_str(". Thread context does not select the process entry point.");
                }
            }
            5 if record.status == StructureStatus::Unsupported => unix_entry = None,
            5 => {
                unix_entry = threads::describe(reader, &mut result, at, index, &mut record)?
                    .map(|entry| (result.records.len(), entry));
            }
            0x1d => {
                record.name = format!("Command[{index}] LC_CODE_SIGNATURE");
                super::signature::inspect(
                    reader,
                    &mut result,
                    at,
                    commands_end,
                    &mut record,
                    index,
                )?;
                if let Some(target) = record.target {
                    result.file_inventory.claim(Ok(target));
                } else {
                    result.file_inventory.incomplete = true;
                }
            }
            0x8000_0028 if record.status == StructureStatus::Unsupported => main = None,
            0x8000_0028 => {
                let bytes = reader.read::<24>(at)?;
                let offset = u64_at(&bytes, 8, endian);
                let stack = u64_at(&bytes, 16, endian);
                reader.field(&mut result, "Main.EntryOffset", offset, at + 8, 8)?;
                reader.field(&mut result, "Main.StackSize", stack, at + 16, 8)?;
                record.detail = format!("entry file offset=0x{offset:X}; stack size=0x{stack:X}");
                main = Some((offset, result.records.len()));
            }
            0x29 => {
                let table = super::data_in_code::describe(reader, &mut result, &mut record, at)?;
                data_commands.push((result.records.len(), table));
            }
            super::dyld::LC_DYLD_INFO
            | super::dyld::LC_DYLD_INFO_ONLY
            | super::dyld::LC_DYLD_EXPORTS_TRIE
            | super::dyld::LC_DYLD_CHAINED_FIXUPS => {
                super::dyld::describe(reader, &mut result, &mut record, at, size, kind)?;
            }
            _ => {
                record.status = StructureStatus::Unsupported;
                record.detail = if kind & 0x8000_0000 == 0 {
                    "Payload interpretation is unsupported; complete bounded raw command remains available".into()
                } else {
                    "Required-by-dyld command is not interpreted; raw inspection does not establish loadability".into()
                };
                if let Some(inline) =
                    super::inline_metadata::Command::new(kind, result.records.len(), index, at)
                {
                    inline_commands.push(inline);
                } else {
                    super::file_payload::describe(
                        reader,
                        &mut result,
                        &mut record,
                        at,
                        kind,
                        index,
                    )?;
                }
            }
        }
        let segment_row = segment_row.map(|row| crate::formats::MachOSegment {
            record: result.records.len(),
            ..row
        });
        reader.record(&mut result, record)?;
        result.macho_segments.extend(segment_row);
        at += size;
    }
    if at != commands_end {
        return Err(reader.invalid(
            "Mach-O command count does not consume the command table",
            at,
        ));
    }
    if sections.exclude_unavailable_mappings(&mut result.regions, file_type == 1) {
        reader.note(
            &mut result,
            "Mach-O mappings overlapping an unavailable section or segment, directly or through another mapping, are omitted. Checked physical records remain available.",
        )?;
    }
    if let Some((offset, index)) = main {
        let target = if sections.damaged_text_segment {
            Err("a __TEXT segment has invalid bounds")
        } else {
            main_target(&result, &segments, offset)
        };
        match target {
            Ok((address, file)) => {
                result.entry = Some(address);
                result.records[index].target = Some(file);
            }
            Err(reason) => {
                let record = &mut result.records[index];
                record.status = StructureStatus::Unsupported;
                record
                    .detail
                    .push_str(&format!(". Entry unavailable: {reason}."));
            }
        }
    }
    if let Some((index, entry)) = unix_entry {
        let address = VirtualAddress::new(entry.address);
        if main_record.is_none() {
            result.entry = Some(address);
            result.entry_mode = entry.mode;
        } else {
            result.records[index]
                .detail
                .push_str(". LC_MAIN takes precedence for the process entry");
        }
        if let Err(error) = result.unique_va_to_file(address) {
            result.records[index].detail.push_str(&format!(
                ". PC at file 0x{:X} cannot be followed: {error}.",
                reader.range(entry.field, 0)?.offset.get()
            ));
        }
        thread_targets.push((index, entry.address, entry.mode));
    }
    for (index, address, mode) in thread_targets {
        if threads::aligned(address, mode)
            && let Ok(offset) = result.unique_va_to_file(VirtualAddress::new(address))
        {
            result.records[index].target = Some(FileRange { offset, len: 1 });
        }
    }
    let available = MAX_FORMAT_RECORDS - result.records.len();
    let omitted = dysymtab_tables.len().saturating_sub(available);
    if omitted != 0
        && let Some(index) = dysymtab_record
    {
        result.records[index].detail.push_str(&format!(
            " The structure limit omitted {omitted} raw table rows. Their offset and count fields remain available."
        ));
    }
    for record in dysymtab_tables.into_iter().take(available) {
        reader.record(&mut result, record)?;
    }
    if let Some(descriptor) = dysymtab {
        super::dysymtab::inspect(reader, &mut result, descriptor, symbols.as_ref())?;
    }
    relocations::parse(reader, &mut result, &sections, symbols.as_ref(), &dynamic)?;
    super::data_in_code::inspect(
        reader,
        &mut result,
        &sections,
        file_type == 1,
        &data_commands,
    )?;
    super::inline_metadata::inspect(reader, &mut result, &inline_commands)?;
    Ok(result)
}

fn main_target(
    image: &Executable,
    segments: &[Segment],
    offset: u64,
) -> Result<(VirtualAddress, FileRange), &'static str> {
    let mut text = segments.iter().filter(|segment| segment.name == "__TEXT");
    let segment = text.next().ok_or("no __TEXT mapping")?;
    if text.next().is_some() {
        return Err("ambiguous __TEXT mappings");
    }
    if segment.file.offset != image.slice.offset {
        return Err("nonzero __TEXT file offset is unsupported");
    }
    if offset >= segment.file.len {
        return Err("offset is outside stored __TEXT bytes");
    }
    let address = segment
        .backed_address()
        .checked_add(offset)
        .map(VirtualAddress::new)
        .ok_or("entry address overflow")?;
    let file = image
        .unique_va_to_file(address)
        .map_err(|_| "entry address is unmapped, zero-fill, or ambiguous")?;
    if file.get().checked_sub(segment.file.offset.get()) != Some(offset) {
        return Err("entry address does not map to the declared __TEXT offset");
    }
    Ok((
        address,
        FileRange {
            offset: file,
            len: 1,
        },
    ))
}

#[allow(clippy::too_many_arguments)]
fn segment<S: ByteSource>(
    reader: &mut Reader<'_, S>,
    image: &mut Executable,
    at: u64,
    size: u64,
    index: usize,
    kind: u32,
    object_headers_end: Option<u64>,
    sections: &mut SectionInventory,
    record: &mut StructureRecord,
) -> Result<Option<Segment>, FormatError> {
    let wide = kind == 0x19;
    let wrong_width = wide != (image.bitness == 64);
    let segment_size = if wide { 72 } else { 56 };
    let section_size = if wide { 80 } else { 68 };
    let available = size.min(segment_size) as usize;
    let mut bytes = [0; 72];
    reader.read_into(at, &mut bytes[..available])?;
    let e = image.endian;
    let (address, memory_size, offset, file_size, protection, count, flags) = if wide {
        (
            u64_at(&bytes, 24, e),
            u64_at(&bytes, 32, e),
            u64_at(&bytes, 40, e),
            u64_at(&bytes, 48, e),
            u32_at(&bytes, 60, e),
            u32_at(&bytes, 64, e),
            u32_at(&bytes, 68, e),
        )
    } else {
        (
            u64::from(u32_at(&bytes, 24, e)),
            u64::from(u32_at(&bytes, 28, e)),
            u64::from(u32_at(&bytes, 32, e)),
            u64::from(u32_at(&bytes, 36, e)),
            u32_at(&bytes, 44, e),
            u32_at(&bytes, 48, e),
            u32_at(&bytes, 52, e),
        )
    };
    let section_table_matches =
        !wrong_width && size == segment_size + u64::from(count) * section_size;
    if section_table_matches
        && sections
            .entries
            .len()
            .checked_add(count as usize)
            .is_none_or(|count| count > MAX_FORMAT_ENTRIES)
    {
        return Err(FormatError::Limit {
            resource: "Mach-O sections",
            limit: MAX_FORMAT_ENTRIES,
        });
    }
    let name_bytes = &bytes[8..available.min(24)];
    let segment_name = name(name_bytes);
    if let Ok(stored_name) = name_bytes.try_into() {
        reader.raw_header_field(image, format!("Segment[{index}].Name"), stored_name, at + 8)?;
    }
    let scalar = if wide { 8 } else { 4 };
    for (label, value, relative) in [
        ("VirtualAddress", address, 24),
        ("MemorySize", memory_size, if wide { 32 } else { 28 }),
        ("FileOffset", offset, if wide { 40 } else { 32 }),
        ("FileSize", file_size, if wide { 48 } else { 36 }),
    ] {
        if relative + scalar <= available as u64 {
            reader.field(
                image,
                format!("Segment[{index}].{label}"),
                value,
                at + relative,
                scalar,
            )?;
        }
    }
    for (label, relative) in [
        ("MaxProtection", if wide { 56 } else { 40 }),
        ("InitialProtection", if wide { 60 } else { 44 }),
        ("SectionCount", if wide { 64 } else { 48 }),
        ("Flags", if wide { 68 } else { 52 }),
    ] {
        if relative + 4 <= available {
            reader.field(
                image,
                format!("Segment[{index}].{label}"),
                u64::from(u32_at(&bytes, relative, e)),
                at + relative as u64,
                4,
            )?;
        }
    }
    let max_end = if wide { u64::MAX } else { 1_u64 << 32 };
    let geometry = (|| {
        if wrong_width {
            return Err(reader.invalid("Mach-O segment and header widths disagree", at));
        }
        if size < segment_size {
            return Err(reader.invalid("Mach-O segment command is too short", at));
        }
        if file_size > memory_size {
            return Err(reader.invalid("Mach-O segment has more file bytes than memory", at));
        }
        let end = address
            .checked_add(memory_size)
            .ok_or_else(|| reader.invalid("Mach-O virtual range overflow", at))?;
        if end > max_end {
            return Err(reader.invalid("Mach-O32 virtual range exceeds 32 bits", at));
        }
        Ok((end, reader.range(offset, file_size)?))
    })();
    let (end, file) = match geometry {
        Ok(bounds) => bounds,
        Err(error) => {
            record.status = StructureStatus::Unsupported;
            record.detail = format!(
                "Segment bounds are unavailable: {error}. Raw descriptor and fields remain available."
            );
            image.file_inventory.incomplete = true;
            image.pointer_relocations_incomplete = true;
            sections.damaged_text_segment |=
                segment_name == "__TEXT" || (available < 24 && b"__TEXT".starts_with(name_bytes));
            if count != 0 || !section_table_matches {
                sections
                    .first_unknown_ordinal
                    .get_or_insert(sections.entries.len() + 1);
            }
            let virtual_end = address.saturating_add(memory_size).min(max_end);
            let virtual_claim = if available as u64 >= 24 + 2 * scalar && address < virtual_end {
                address..virtual_end
            } else {
                0..0
            };
            let stored = file_size.min(reader.slice.len.saturating_sub(offset));
            let file_claim = if available as u64 >= 24 + 4 * scalar && stored != 0 {
                let claimed = reader.range(offset, stored)?;
                claimed.offset.get()..claimed.offset.get() + claimed.len
            } else {
                0..0
            };
            if !file_claim.is_empty() || !virtual_claim.is_empty() {
                sections
                    .damaged_segment_claims
                    .push((file_claim, virtual_claim));
            }
            return Ok(None);
        }
    };
    let segment = Segment {
        name: segment_name,
        address,
        memory_size,
        file,
        protection,
        flags,
        header: record.record,
        stored_offset: offset,
        stored_file_size: file_size,
        stored_sections: count,
        stored_max_protection: u32_at(&bytes, if wide { 56 } else { 40 }, e),
    };
    let backed = segment.backed_address();
    let map_segment = object_headers_end.is_none() || (section_table_matches && count == 0);
    if map_segment && backed > address {
        reader.region(
            image,
            Region {
                name: format!("{} (zero-fill prefix)", segment.name),
                file: reader.range(offset, 0)?,
                address: VirtualAddress::new(address),
                memory_size: backed - address,
                readable: protection & 1 != 0,
                writable: protection & 2 != 0,
                executable: protection & 4 != 0,
                header: segment.header,
            },
        )?;
    }
    if map_segment {
        reader.region(
            image,
            Region {
                name: segment.name.clone(),
                file: segment.file,
                address: VirtualAddress::new(backed),
                memory_size: if flags & 1 != 0 {
                    file_size
                } else {
                    memory_size
                },
                readable: protection & 1 != 0,
                writable: protection & 2 != 0,
                executable: protection & 4 != 0,
                header: segment.header,
            },
        )?;
    }
    if !section_table_matches {
        sections
            .first_unknown_ordinal
            .get_or_insert(sections.entries.len() + 1);
        if address < end {
            sections.uninspected_virtual_ranges.push(address..end);
        }
        image.file_inventory.incomplete = true;
        image.pointer_relocations_incomplete = true;
        let payload = if size == segment_size {
            reader.range(at + if wide { 64 } else { 48 }, 4)?
        } else {
            reader.range(at + segment_size, size - segment_size)?
        };
        let mapping = if object_headers_end.is_some() {
            "section-based mappings unavailable for this command"
        } else {
            "verified segment mapping retained"
        };
        reader.record(
            image,
            StructureRecord {
                name: format!("Command[{index}].Sections"),
                kind: StructureKind::Section,
                record: payload,
                target: None,
                status: StructureStatus::Unsupported,
                detail: format!(
                    "Mach-O section count does not match command size (count={count}, size=0x{size:X}); section table remains raw; {mapping}"
                ),
            },
        )?;
        return Ok(Some(segment));
    }
    for section_index in 0..count {
        let cursor = at + segment_size + u64::from(section_index) * section_size;
        let label = if sections.first_unknown_ordinal.is_some() {
            format!("Command[{index}].Section[{}]", section_index + 1)
        } else {
            format!("Section[{}]", sections.entries.len() + 1)
        };
        let section = section(reader, image, &segment, cursor, object_headers_end, label)?;
        // Relocatable objects retain section identity. Their compact on-disk
        // layout need not share the segment's file-to-VM displacement.
        if object_headers_end.is_some() {
            if !section.geometry_verified {
                let start = section.address.max(address);
                let end = section.address.saturating_add(section.size).min(end);
                if start < end {
                    sections.uninspected_virtual_ranges.push(start..end);
                }
            } else if section.file.is_some() || section.zero_fill {
                reader.region(
                    image,
                    Region {
                        name: section.name.clone(),
                        file: section.file.unwrap_or(reader.range(0, 0)?),
                        address: VirtualAddress::new(section.address),
                        memory_size: section.size,
                        readable: protection & 1 != 0,
                        writable: protection & 2 != 0,
                        executable: protection & 4 != 0,
                        header: section.header,
                    },
                )?;
            }
        }
        sections.entries.push(section);
    }
    Ok(Some(segment))
}

fn section<S: ByteSource>(
    reader: &mut Reader<'_, S>,
    image: &mut Executable,
    segment: &Segment,
    at: u64,
    object_headers_end: Option<u64>,
    label: String,
) -> Result<Section, FormatError> {
    let wide = image.bitness == 64;
    let width = if wide { 80 } else { 68 };
    let mut bytes = [0; 80];
    if wide {
        bytes = reader.read::<80>(at)?;
    } else {
        bytes[..68].copy_from_slice(&reader.read::<68>(at)?);
    }
    let e = image.endian;
    let (address, size, tail) = if wide {
        (u64_at(&bytes, 32, e), u64_at(&bytes, 40, e), 48)
    } else {
        (
            u64::from(u32_at(&bytes, 32, e)),
            u64::from(u32_at(&bytes, 36, e)),
            40,
        )
    };
    let offset = u64::from(u32_at(&bytes, tail, e));
    let alignment = u32_at(&bytes, tail + 4, e);
    let relocations = u64::from(u32_at(&bytes, tail + 8, e));
    let relocation_count = u32_at(&bytes, tail + 12, e) as usize;
    let flags = u32_at(&bytes, tail + 16, e);
    let section_type = flags & 0xff;
    image.mach_o_dyld.pointer_fixups |= matches!(section_type, 6 | 7 | 0x10 | 0x14);
    let zero_fill = matches!(section_type, 1 | 0xc | 0x12);
    let type_name = section_type_name(section_type);
    let geometry = (|| {
        let end = address
            .checked_add(size)
            .ok_or_else(|| reader.invalid("Mach-O section virtual range overflow", at + 32))?;
        if !wide && end > 1_u64 << 32 {
            return Err(reader.invalid("Mach-O32 section virtual range exceeds 32 bits", at + 32));
        }
        if size != 0 && (address < segment.address || end > segment.address + segment.memory_size) {
            return Err(reader.invalid(
                "Mach-O section is outside its segment's virtual range",
                at + 32,
            ));
        }
        if zero_fill || type_name.is_none() {
            return Ok(None);
        }
        let range = reader.range(offset, size)?;
        if size == 0 {
            return Ok(Some(range));
        }
        let offset_field = at + tail as u64;
        let delta = range
            .offset
            .get()
            .checked_sub(segment.file.offset.get())
            .ok_or_else(|| {
                reader.invalid(
                    "Mach-O section precedes its segment's file bytes",
                    offset_field,
                )
            })?;
        if delta > segment.file.len || size > segment.file.len - delta {
            return Err(reader.invalid(
                "Mach-O section exceeds its segment's file bytes",
                offset_field,
            ));
        }
        if object_headers_end.is_none()
            && segment.backed_address().checked_add(delta) != Some(address)
        {
            return Err(reader.invalid(
                "Mach-O section file and virtual mappings disagree",
                offset_field,
            ));
        }
        if object_headers_end.is_some_and(|end| offset < end) {
            return Err(reader.invalid(
                "Mach-O object section overlaps its header or load commands",
                offset_field,
            ));
        }
        Ok(Some(range))
    })();
    let (file, problem) = match geometry {
        Ok(file) => (file, None),
        // Keep the ordinal and the descriptor independently of section backing.
        Err(error) => (None, Some(error)),
    };
    image.file_inventory.incomplete |= type_name.is_none() || problem.is_some();
    image.pointer_relocations_incomplete |= problem.is_some();
    let section = Section {
        label,
        name: format!("{},{}", name(&bytes[16..32]), name(&bytes[..16])),
        address,
        size,
        file,
        header: reader.range(at, width)?,
        record_index: image.records.len(),
        relocations,
        relocation_count,
        geometry_verified: problem.is_none(),
        instructions: flags & 0x8000_0400 != 0,
        zero_fill,
    };
    for (offset, field) in [(0, "Name"), (16, "SegmentName")] {
        let mut name_bytes = [0; 16];
        name_bytes.copy_from_slice(&bytes[offset..offset + 16]);
        reader.raw_header_field(
            image,
            format!("{}.{field}", section.label),
            name_bytes,
            at + offset as u64,
        )?;
    }
    reader.field(
        image,
        format!("{}.Address", section.label),
        address,
        at + 32,
        if wide { 8 } else { 4 },
    )?;
    reader.field(
        image,
        format!("{}.Size", section.label),
        size,
        at + if wide { 40 } else { 36 },
        if wide { 8 } else { 4 },
    )?;
    for (word, label) in [
        "FileOffset",
        "Alignment",
        "RelocationOffset",
        "RelocationCount",
        "Flags",
        "Reserved1",
        "Reserved2",
        "Reserved3",
    ]
    .into_iter()
    .take(if wide { 8 } else { 7 })
    .enumerate()
    {
        let relative = tail + word * 4;
        reader.field(
            image,
            format!("{}.{label}", section.label),
            u64::from(u32_at(&bytes, relative, e)),
            at + relative as u64,
            4,
        )?;
    }
    let invalid_firmware_starts = object_headers_end.is_none()
        && segment.name == "__TEXT"
        && section.name == "__TEXT,__chain_starts"
        && !super::dyld::firmware_chains(
            image,
            offset,
            size,
            section_type == 0 && file.is_some(),
            u32_at(&bytes, tail + 20, e),
            (
                segment.file.offset.get() - image.slice.offset.get(),
                segment.address,
            ),
        );
    let kind = type_name.unwrap_or("unknown section type; backing semantics unsupported");
    let mut detail = format!(
        "{kind}; flags=0x{flags:08X}; VA=0x{address:X}; size=0x{size:X}; alignment=2^{alignment}; relocations={relocation_count}"
    );
    if zero_fill {
        detail.push_str("; zero-fill: no file bytes");
    }
    if section.instructions {
        detail.push_str("; instructions");
    }
    if invalid_firmware_starts {
        detail.push_str(
            "; invalid or unsupported firmware chain starts; raw descriptor remains available",
        );
    }
    if let Some(error) = problem {
        detail.push_str(&format!(
            "; section target unavailable: {error}; descriptor remains raw"
        ));
    }
    let (segment_name, section_name) = section
        .name
        .split_once(',')
        .unwrap_or(("", section.name.as_str()));
    let row = crate::formats::MachOSection {
        segment: segment_name.to_owned(),
        name: section_name.to_owned(),
        address,
        size,
        offset: u32_at(&bytes, tail, e),
        alignment,
        flags,
        record: image.records.len(),
    };
    reader.record(
        image,
        StructureRecord {
            name: format!("{} {}", section.label, section.name),
            kind: StructureKind::Section,
            record: section.header,
            target: file,
            status: if type_name.is_some() && section.geometry_verified && !invalid_firmware_starts
            {
                StructureStatus::Interpreted
            } else {
                StructureStatus::Unsupported
            },
            detail,
        },
    )?;
    image.macho_sections.push(row);
    Ok(section)
}

pub(super) fn section_type_name(kind: u32) -> Option<&'static str> {
    [
        "S_REGULAR",
        "S_ZEROFILL",
        "S_CSTRING_LITERALS",
        "S_4BYTE_LITERALS",
        "S_8BYTE_LITERALS",
        "S_LITERAL_POINTERS",
        "S_NON_LAZY_SYMBOL_POINTERS",
        "S_LAZY_SYMBOL_POINTERS",
        "S_SYMBOL_STUBS",
        "S_MOD_INIT_FUNC_POINTERS",
        "S_MOD_TERM_FUNC_POINTERS",
        "S_COALESCED",
        "S_GB_ZEROFILL",
        "S_INTERPOSING",
        "S_16BYTE_LITERALS",
        "S_DTRACE_DOF",
        "S_LAZY_DYLIB_SYMBOL_POINTERS",
        "S_THREAD_LOCAL_REGULAR",
        "S_THREAD_LOCAL_ZEROFILL",
        "S_THREAD_LOCAL_VARIABLES",
        "S_THREAD_LOCAL_VARIABLE_POINTERS",
        "S_THREAD_LOCAL_INIT_FUNCTION_POINTERS",
        "S_INIT_FUNC_OFFSETS",
    ]
    .get(kind as usize)
    .copied()
}
