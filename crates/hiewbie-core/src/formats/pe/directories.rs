//! PE image directory inventory and bounded, read-only structure traversal.

use std::ops::Range;

use super::Directory;

mod arm64_exception;
mod codeview;
mod exception;
mod load_config;
mod resources;
mod symbol_rows;
mod tls;

use crate::ByteSource;
use crate::formats::base_relocation::{pointer_relocation, relocation_type};
use crate::formats::{
    DebugEntry, Endian, Executable, FileRange, FormatError, MAX_FORMAT_READ_BYTES,
    MAX_FORMAT_RECORDS, Machine, Reader, Rva, StructureKind, StructureRecord, StructureStatus,
    VirtualAddress, u16_at, u32_at,
};

const NAMES: [&str; 16] = [
    "Export",
    "Import",
    "Resource",
    "Exception",
    "Security",
    "BaseRelocation",
    "Debug",
    "Architecture",
    "GlobalPointer",
    "TLS",
    "LoadConfiguration",
    "BoundImport",
    "ImportAddress",
    "DelayImport",
    "CLR",
    "Reserved",
];

pub(super) const STANDARD_COUNT: usize = NAMES.len();

pub(super) fn mark_missing<S: ByteSource>(
    reader: &Reader<'_, S>,
    image: &mut Executable,
    at: u64,
    directory_bytes: u64,
    missing: Range<u64>,
) -> Result<(), FormatError> {
    image.file_inventory.incomplete = true;
    image.pe_imports.incomplete = [1, 12, 13].iter().any(|index| missing.contains(index));
    if missing.contains(&5) {
        image.base_relocations.incomplete = true;
    }
    let detail = format!(
        "{} declared; {} complete in the optional header; remaining directories are unavailable",
        missing.end, missing.start,
    );
    reader.note(image, format!("PE data directory table: {detail}."))?;
    reader.record(
        image,
        StructureRecord {
            name: "PE.DirectoryTable.Count".into(),
            kind: StructureKind::DataDirectory,
            record: reader.range(at - 4, 4)?,
            target: None,
            status: StructureStatus::Unsupported,
            detail,
        },
    )?;
    let partial = directory_bytes % Directory::SIZE;
    if partial != 0 {
        reader.record(
            image,
            StructureRecord {
                name: format!("PE.Directory[{}] Partial", missing.start),
                kind: StructureKind::DataDirectory,
                record: reader.range(at + missing.start * Directory::SIZE, partial)?,
                target: None,
                status: StructureStatus::Unsupported,
                detail: format!("{partial} of {} descriptor bytes", Directory::SIZE),
            },
        )?;
    }
    Ok(())
}

pub(super) fn inspect<S: ByteSource>(
    reader: &mut Reader<'_, S>,
    image: &mut Executable,
    at: u64,
    count: u64,
    machine: u16,
) -> Result<(), FormatError> {
    let first = image.records.len();
    let mut relocation_rva = 0;
    let mut exception_rva = 0;
    let amd64 = machine == 0x8664 && image.bitness == 64;
    let arm64 = machine == 0xaa64 && image.bitness == 64;
    let standard_count = (count as usize).min(NAMES.len());
    for index in 0..standard_count {
        let directory = descriptor(reader, image, at, index)?;
        match index {
            0 => image.pe_exports = directory,
            1 => image.pe_imports.ordinary = directory,
            3 => exception_rva = directory.rva,
            5 => relocation_rva = directory.rva,
            12 => image.pe_imports.iat = directory,
            13 => image.pe_imports.delay = directory,
            _ => {}
        }
    }

    for index in [2, 3, 4, 5, 6, 9, 10] {
        if index >= standard_count || (index == 3 && !(amd64 || arm64)) {
            continue;
        }
        let row = first + index;
        let Some(span) = image.records[row].target else {
            continue;
        };
        let result = match index {
            2 => resources::inspect(reader, image, span),
            3 if amd64 => exception::inspect(reader, image, span),
            3 => arm64_exception::inspect(reader, image, span, exception_rva),
            4 => certificates(reader, image, span),
            5 => relocations(reader, image, span, relocation_rva, machine),
            6 => debug_entries(reader, image, span),
            9 => tls::inspect(reader, image, span),
            10 => load_config::inspect(reader, image, span),
            _ => unreachable!(),
        };
        match result {
            Ok(()) => image.records[row].status = StructureStatus::Interpreted,
            Err(error @ (FormatError::Invalid { .. } | FormatError::Limit { .. })) => {
                // Retain the descriptor and every already checked row for inspection.
                if index == 5 {
                    image.pointer_relocations.clear();
                    image.pointer_relocations_incomplete = true;
                    image.base_relocations.incomplete = true;
                }
                if index == 6 {
                    image.file_inventory.incomplete = true;
                }
                image.records[row].detail.push_str(&format!("; {error}"));
            }
            Err(error) => return Err(error),
        }
    }
    Ok(())
}

pub(super) fn inspect_unrecognized<S: ByteSource>(
    reader: &mut Reader<'_, S>,
    image: &mut Executable,
    at: u64,
    count: u64,
) -> Result<(), FormatError> {
    let count = count as usize;
    let first = STANDARD_COUNT;
    if count <= first {
        return Ok(());
    }
    // Standard payloads and the independent COFF records already have their rows.
    let available_rows = MAX_FORMAT_RECORDS - image.records.len();
    let available_reads = (MAX_FORMAT_READ_BYTES - reader.read_bytes) / Directory::SIZE as usize;
    let unknown = count - first;
    let detailed = if unknown <= available_rows.min(available_reads) {
        unknown
    } else {
        available_rows.saturating_sub(1).min(available_reads)
    };
    let end = first + detailed;
    for index in first..end {
        descriptor(reader, image, at, index)?;
    }
    if end == count {
        return Ok(());
    }
    image.file_inventory.incomplete = true;
    let range = reader.range(
        at + end as u64 * Directory::SIZE,
        (count - end) as u64 * Directory::SIZE,
    )?;
    let detail = format!(
        "directories {end} through {} retained as raw bytes at FO {:016X}+{:X} because the inspection budget was reached",
        count - 1,
        range.offset.get(),
        range.len,
    );
    reader.note(image, format!("PE data directory table: {detail}."))?;
    if image.records.len() < MAX_FORMAT_RECORDS {
        reader.record(
            image,
            StructureRecord {
                name: "PE.DirectoryTable.RawSuffix".into(),
                kind: StructureKind::DataDirectory,
                record: range,
                target: None,
                status: StructureStatus::Unsupported,
                detail,
            },
        )?;
    }
    Ok(())
}

fn descriptor<S: ByteSource>(
    reader: &mut Reader<'_, S>,
    image: &mut Executable,
    at: u64,
    index: usize,
) -> Result<Directory, FormatError> {
    let offset = at + index as u64 * Directory::SIZE;
    let fields = reader.read::<8>(offset)?;
    let address = le32(&fields, 0);
    let size = le32(&fields, 4);
    let domain = if index == 4 { "file offset" } else { "RVA" };
    let name = NAMES.get(index).copied().unwrap_or("Unknown");
    let mut point = None;
    let mapped = match (index, address, size) {
        (_, 0, 0) => Ok(None),
        (8, _, 0) => rva_span(reader, image, address, 1).map(|backing| {
            point = Some(backing.offset);
            None
        }),
        (8, _, _) => Err("global pointer size must be zero"),
        (_, 0, _) | (_, _, 0) => Err("directory has no complete nonempty range"),
        (4, _, _) => reader
            .range(address, size)
            .map(Some)
            .map_err(|_| "certificate range exceeds the file"),
        _ => rva_span(reader, image, address, size).map(Some),
    };
    let mut detail = format!("{domain} 0x{address:X}; size 0x{size:X}");
    let (status, target) = match mapped {
        Ok(None) => {
            detail.push_str(if address != 0 {
                "; global pointer RVA has no declared payload"
            } else {
                "; absent"
            });
            (StructureStatus::Interpreted, None)
        }
        Ok(Some(span)) => {
            let coverage = match index {
                0 => "symbol records in the Exports view",
                1 => "symbol records in the Imports view",
                2 | 4 | 5 | 6 => "raw directory range",
                3 if image.machine == Machine::X86_64 => {
                    "AMD64 runtime functions and checked unwind metadata"
                }
                3 if image.machine == Machine::Aarch64 => {
                    "AArch64 packed unwind, .xdata and .pdata links"
                }
                3 => "raw range; runtime-function layout for this machine remains unsupported",
                9 => "preferred VAs, template bytes, loader index, and stored callbacks",
                10 => "versioned SDK fields, checked storage, and RVA tables",
                11 => "bound DLL and forwarder records in the Symbols view",
                13 => "delay import thunks in Imports; DLL descriptors in Symbols",
                _ => "raw range; payload layout not decoded",
            };
            detail.push_str("; ");
            detail.push_str(coverage);
            (StructureStatus::Unsupported, Some(span))
        }
        Err(reason) => {
            if index == 5 {
                image.pointer_relocations_incomplete = true;
                image.base_relocations.incomplete = true;
            }
            if index == 6 {
                image.file_inventory.incomplete = true;
            }
            detail.push_str("; ");
            detail.push_str(reason);
            (StructureStatus::Unsupported, None)
        }
    };
    reader.record(
        image,
        StructureRecord {
            name: format!("PE.Directory[{index}] {name}"),
            kind: StructureKind::PeDirectory {
                index,
                address,
                size,
                point,
            },
            record: reader.range(offset, 8)?,
            target,
            status,
            detail,
        },
    )?;
    Ok(Directory { rva: address, size })
}

fn le32(data: &[u8], at: usize) -> u64 {
    u64::from(u32_at(data, at, Endian::Little))
}

fn relative<S: ByteSource>(reader: &Reader<'_, S>, span: FileRange) -> u64 {
    span.offset.get() - reader.slice.offset.get()
}

/// Check all overlaps in the entire span and the initialized bytes in its one
/// selected region. Raw padding beyond VirtualSize is outside the RVA mapping.
fn rva_span<S: ByteSource>(
    reader: &Reader<'_, S>,
    image: &Executable,
    rva: u64,
    size: u64,
) -> Result<FileRange, &'static str> {
    if size == 0 || rva >= 1 << 32 || size > (1 << 32) - rva {
        return Err("invalid RVA extent");
    }
    let address = image
        .rva_to_va(Rva::new(rva))
        .map_err(|_| "RVA translation overflow")?
        .get();
    let end = address.checked_add(size).ok_or("RVA extent overflow")?;
    let mut target = None;
    for (index, region) in image.regions.iter().enumerate() {
        let start = region.address.get();
        let region_end = start + region.memory_size;
        if address >= region_end || start >= end {
            continue;
        }
        if target.is_some() || address < start || end > region_end {
            return Err("RVA extent is ambiguous or crosses mappings");
        }
        let delta = address - start;
        if delta >= region.file.len || size > region.file.len - delta {
            return Err("RVA extent contains zero-fill or unbacked memory");
        }
        let span = reader
            .range(relative(reader, region.file) + delta, size)
            .map_err(|_| "RVA extent exceeds the file")?;
        target = Some((index, span));
    }
    let (index, span) = target.ok_or("RVA extent has no file-backed mapping")?;
    let file_start = span.offset.get();
    let file_end = file_start + span.len;
    if image.regions.iter().enumerate().any(|(other, region)| {
        let start = region.file.offset.get();
        let backed = region.memory_size.min(region.file.len);
        other != index && backed != 0 && start < file_end && file_start < start + backed
    }) {
        return Err("RVA extent has ambiguous physical backing");
    }
    Ok(span)
}

fn va_span(
    reader: &Reader<'_, impl ByteSource>,
    image: &Executable,
    address: u64,
    size: u64,
) -> Result<FileRange, &'static str> {
    let rva = image
        .va_to_rva(VirtualAddress::new(address))
        .map_err(|_| "VA lies below the preferred image base")?;
    rva_span(reader, image, rva.get(), size)
}

fn describe_target(
    detail: &mut String,
    target: Result<Option<FileRange>, &'static str>,
) -> (StructureStatus, Option<FileRange>) {
    match target {
        Ok(target) => (StructureStatus::Interpreted, target),
        Err(reason) => {
            detail.push_str("; ");
            detail.push_str(reason);
            (StructureStatus::Unsupported, None)
        }
    }
}

fn relocations<S: ByteSource>(
    reader: &mut Reader<'_, S>,
    image: &mut Executable,
    span: FileRange,
    directory_rva: u64,
    machine: u16,
) -> Result<(), FormatError> {
    let start = relative(reader, span);
    let mut position = 0;
    let mut block = 0;
    while position < span.len {
        let at = start + position;
        if span.len - position < 8 || !(directory_rva + position).is_multiple_of(4) {
            return Err(reader.invalid("PE relocation block is truncated or unaligned", at));
        }
        let fields = reader.read::<8>(at)?;
        let page = le32(&fields, 0);
        let size = le32(&fields, 4);
        if size < 8 || !size.is_multiple_of(2) || size > span.len - position {
            return Err(reader.invalid("invalid PE relocation block size", at + 4));
        }
        if !page.is_multiple_of(0x1000) {
            return Err(reader.invalid("PE relocation page RVA is not page aligned", at));
        }
        let slots = (size - 8) / 2;
        reader.table(at + 8, slots as usize, 2)?;
        reader.record(
            image,
            StructureRecord {
                name: format!("PE.RelocationBlock[{block}]"),
                kind: StructureKind::Relocation,
                record: reader.range(at, 8)?,
                target: (slots != 0).then_some(reader.range(at + 8, size - 8)?),
                status: StructureStatus::Interpreted,
                detail: format!("page RVA 0x{page:X}; block size 0x{size:X}"),
            },
        )?;
        let mut slot = 0;
        while slot < slots {
            let entry = at + 8 + slot * 2;
            let word = u16_at(&reader.read::<2>(entry)?, 0, Endian::Little);
            let kind = word >> 12;
            let rva = page + u64::from(word & 0xFFF);
            let (label, width) = relocation_type(machine, kind);
            let mut detail = format!("type {kind}; {label}; RVA 0x{rva:X}");
            let slots_used = if kind == 4 {
                if slots - slot < 2 {
                    return Err(reader.invalid("PE HIGHADJ is missing its adjustment word", entry));
                }
                let adjustment = u16_at(&reader.read::<2>(entry + 2)?, 0, Endian::Little);
                detail.push_str(&format!("; low adjustment 0x{adjustment:04X}"));
                2
            } else {
                1
            };
            let mapped = match width {
                Some(0) => Ok(None),
                Some(len) => rva_span(reader, image, rva, len).map(Some),
                None => Err("patch width is unknown"),
            };
            let (status, target) = describe_target(&mut detail, mapped);
            let record = reader.range(entry, slots_used * 2)?;
            let record_index = image.records.len();
            reader.record(
                image,
                StructureRecord {
                    name: format!("PE.Relocation[{block}:{slot}] {label}"),
                    kind: StructureKind::Relocation,
                    record,
                    target,
                    status,
                    detail,
                },
            )?;
            if target.is_some() {
                image.relocation_write_records.push((record_index, label));
            }
            pointer_relocation(image, kind, rva, width, record, target);
            slot += slots_used;
        }
        position += size;
        block += 1;
    }
    Ok(())
}

fn certificates<S: ByteSource>(
    reader: &mut Reader<'_, S>,
    image: &mut Executable,
    span: FileRange,
) -> Result<(), FormatError> {
    let start = relative(reader, span);
    let mut position = 0;
    let mut index = 0;
    while position < span.len {
        let at = start + position;
        if span.len - position < 8 || !at.is_multiple_of(8) {
            return Err(reader.invalid("certificate header is truncated or unaligned", at));
        }
        let header = reader.read::<8>(at)?;
        let size = le32(&header, 0);
        let padded = (size + 7) & !7;
        if size < 8 || padded > span.len - position {
            return Err(reader.invalid("certificate length or padding exceeds its directory", at));
        }
        let revision = u16_at(&header, 4, Endian::Little);
        let kind = u16_at(&header, 6, Endian::Little);
        reader.record(
            image,
            StructureRecord {
                name: format!("PE.Certificate[{index}]"),
                kind: StructureKind::Certificate,
                record: reader.range(at, 8)?,
                target: (size > 8).then_some(reader.range(at + 8, size - 8)?),
                status: StructureStatus::Interpreted,
                detail: format!(
                    "file-only certificate; revision 0x{revision:04X}; type 0x{kind:04X}; length {size}; signature not verified"
                ),
            },
        )?;
        index += 1;
        position += padded;
    }
    Ok(())
}

fn debug_entries<S: ByteSource>(
    reader: &mut Reader<'_, S>,
    image: &mut Executable,
    span: FileRange,
) -> Result<(), FormatError> {
    let start = relative(reader, span);
    if !span.len.is_multiple_of(28) {
        return Err(reader.invalid("debug directory size is not a multiple of 28", start));
    }
    let count = (span.len / 28) as usize;
    reader.table(start, count, 28)?;
    for index in 0..count {
        let at = start + (index as u64) * 28;
        let fields = reader.read::<28>(at)?;
        let kind = le32(&fields, 12);
        let size = le32(&fields, 16);
        let rva = le32(&fields, 20);
        let file = le32(&fields, 24);
        let mut detail =
            format!("type {kind}; size 0x{size:X}; RVA 0x{rva:X}; file offset 0x{file:X}");
        let mapped = match (size, rva, file) {
            (0, _, _) => Ok(None),
            (_, 0, 0) => Err("debug data has no declared location"),
            (_, _, 0) => rva_span(reader, image, rva, size).map(Some),
            _ => reader
                .range(file, size)
                .map_err(|_| "debug payload exceeds the file")
                .and_then(|raw| {
                    if rva == 0 || rva_span(reader, image, rva, size).ok() == Some(raw) {
                        Ok(Some(raw))
                    } else {
                        Err("debug RVA and file pointer disagree")
                    }
                }),
        };
        image.file_inventory.incomplete |= mapped.is_err();
        let (_, target) = describe_target(&mut detail, mapped);
        if rva == 0
            && let Some(payload) = target
        {
            image.pe_file_metadata.push(payload);
        }
        image.debug_entries.push(DebugEntry {
            kind,
            payload: target,
        });
        let status = if let Some(payload) = target
            && kind == DebugEntry::CODE_VIEW
        {
            codeview::describe(reader, payload, &mut detail)?
        } else {
            detail.push_str("; payload kept raw");
            StructureStatus::Unsupported
        };
        reader.record(
            image,
            StructureRecord {
                name: format!("PE.Debug[{index}]"),
                kind: StructureKind::DebugDirectory,
                record: reader.range(at, 28)?,
                target,
                status,
                detail,
            },
        )?;
    }
    Ok(())
}
