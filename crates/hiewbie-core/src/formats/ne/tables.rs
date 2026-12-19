//! Bounded inspection of optional NE loader tables.

use super::{MAX_SECTOR_SHIFT, NeAddress, NeExport, Reader, logical_segment_address};
use crate::ByteSource;
use crate::formats::compressed::LogicalLocation;
use crate::formats::{
    AddressError, Endian, Executable, FileRange, FormatError, MAX_FORMAT_ENTRIES, StructureKind,
    StructureRecord, StructureStatus, name, u16_at, u32_at,
};

mod fixups;
mod resources;
mod self_loading;

fn word(bytes: &[u8], at: usize) -> u16 {
    u16_at(bytes, at, Endian::Little)
}

#[derive(Clone, Copy)]
struct Table {
    start: u64,
    end: u64,
}

impl Table {
    fn range(
        self,
        reader: &Reader<'_, impl ByteSource>,
        at: u64,
        len: u64,
    ) -> Result<FileRange, FormatError> {
        if at < self.start || at > self.end || len > self.end - at {
            return Err(reader.invalid("NE record exceeds its table", at));
        }
        reader.range(at, len)
    }

    fn read<const N: usize>(
        self,
        reader: &mut Reader<'_, impl ByteSource>,
        at: u64,
    ) -> Result<[u8; N], FormatError> {
        self.range(reader, at, N as u64)?;
        reader.read(at)
    }

    fn name(
        self,
        reader: &mut Reader<'_, impl ByteSource>,
        at: u64,
        len: u8,
    ) -> Result<String, FormatError> {
        let len = usize::from(len);
        self.range(reader, at, len as u64)?;
        let mut bytes = [0; 255];
        reader.read_into(at, &mut bytes[..len])?;
        Ok(name(&bytes[..len]))
    }
}

struct Layout {
    floor: u64,
    ceiling: u64,
    starts: [u64; 6],
}

impl Layout {
    fn table(
        &self,
        reader: &Reader<'_, impl ByteSource>,
        index: usize,
    ) -> Result<Table, FormatError> {
        let start = self.starts[index];
        if start < self.floor || start > self.ceiling {
            return Err(reader.invalid("NE table starts outside the loader area", start));
        }
        let end = self
            .starts
            .iter()
            .enumerate()
            .filter(|&(other, &offset)| offset > start || (offset == start && other > index))
            .map(|(_, &offset)| offset)
            .fold(self.ceiling, u64::min);
        Ok(Table { start, end })
    }
}

const RESOURCE: usize = 0;
const RESIDENT: usize = 1;
const MODULE: usize = 2;
const IMPORT: usize = 3;
const ENTRY: usize = 4;
const NONRESIDENT: usize = 5;

pub(super) fn inspect(
    reader: &mut Reader<'_, impl ByteSource>,
    image: &mut Executable,
    header: &[u8],
    base: u64,
    metadata_end: u64,
) -> Result<(), FormatError> {
    let target_os = header.get(0x36).copied().unwrap_or(0);
    let early = (1..=4).contains(&header[2]) && target_os == 0;
    if !early && !matches!(target_os, 1 | 2) {
        image.file_inventory.incomplete = true;
        return reader.note(
            image,
            format!("NE loader tables for target OS {target_os} are unsupported"),
        );
    }
    let nonresident_size = u64::from(word(header, 0x20));
    let nonresident = if nonresident_size == 0 {
        0
    } else {
        u64::from(u32_at(header, 0x2c, Endian::Little))
    };
    let relative = |at| base + u64::from(word(header, at));
    let ceiling = image
        .regions
        .iter()
        .map(|region| region.file.offset.get())
        .filter(|&start| start != 0)
        .fold(reader.slice.len, u64::min);
    let layout = Layout {
        floor: metadata_end,
        ceiling,
        starts: [
            relative(0x24),
            relative(0x26),
            relative(0x28),
            relative(0x2a),
            relative(0x04),
            nonresident,
        ],
    };
    let mut entries = Vec::new();
    let entry_size = u64::from(word(header, 0x06));
    if entry_size != 0 {
        let result = layout.table(reader, ENTRY).and_then(|table| {
            let range = table.range(reader, table.start, entry_size)?;
            image.file_inventory.claim_independent(Ok(range));
            let table = Table {
                end: table.start + entry_size,
                ..table
            };
            entry_points(reader, image, table, target_os == 2, &mut entries)
        });
        report_table(reader, image, "entry table", result)?;
    }
    if word(header, 0x26) != 0 {
        let result = layout
            .table(reader, RESIDENT)
            .and_then(|table| export_names(reader, image, table, &entries, true));
        report_table(reader, image, "resident names", result)?;
    }
    let mut nonresident_names = None;
    if nonresident_size != 0 {
        let result =
            nonresident_table(reader, image, &layout, nonresident_size).and_then(|table| {
                image.file_inventory.claim_independent(table.range(
                    reader,
                    table.start,
                    nonresident_size,
                ));
                nonresident_names = Some(table);
                export_names(reader, image, table, &entries, false)
            });
        report_table(reader, image, "nonresident names", result)?;
    }
    let module_count = usize::from(word(header, 0x1e));
    let mut modules = Vec::new();
    if module_count != 0 {
        let result = layout.table(reader, MODULE).and_then(|table| {
            let imports = layout.table(reader, IMPORT)?;
            module_references(reader, image, table, imports, module_count, &mut modules)
        });
        report_table(reader, image, "module references", result)?;
    }
    let resource_offset = word(header, 0x24);
    let has_resources = resource_offset != 0 && layout.starts[RESOURCE] != layout.starts[RESIDENT];
    let windows_resources = target_os == 2
        || (early
            && modules
                .iter()
                .flatten()
                .any(|name| name.eq_ignore_ascii_case("KERNEL")));
    let resources = if target_os == 1 && word(header, 0x34) != 0 {
        layout
            .table(reader, RESOURCE)
            .and_then(|table| resources::os2(reader, image, table, usize::from(word(header, 0x34))))
    } else if has_resources && windows_resources {
        layout.table(reader, RESOURCE).and_then(|table| {
            let payload_floor = layout.starts[..NONRESIDENT]
                .iter()
                .copied()
                .filter(|&start| start >= layout.floor && start <= layout.ceiling)
                .max()
                .unwrap_or(table.end)
                .max(table.end)
                .max(
                    layout.starts[ENTRY]
                        .saturating_add(entry_size)
                        .min(layout.ceiling),
                );
            resources::windows(reader, image, table, payload_floor)
        })
    } else if early && has_resources {
        image.file_inventory.incomplete = true;
        reader.note(image, "NE early resource layout is undetermined")
    } else {
        Ok(())
    };
    report_table(reader, image, "resources", resources)?;
    let mut self_loader = if target_os == 2 && word(header, 0x0c) & 0x0800 != 0 {
        match self_loading::read(reader, image, base + 0x0c) {
            Ok(loader) => loader,
            Err(error) => {
                report_table(reader, image, "self-loader", Err(error))?;
                None
            }
        }
    } else {
        None
    };
    let result = fixups::inspect(
        reader,
        image,
        &entries,
        &modules,
        layout.table(reader, IMPORT).ok(),
        nonresident_names,
        self_loader.as_mut(),
    );
    image.pointer_relocations_incomplete |= result.is_err();
    image.ne_modules = modules.into_iter().flatten().collect();
    report_table(reader, image, "fixups", result)?;
    if let Some(loader) = self_loader {
        let result = loader.record_pointers(reader, image);
        report_table(reader, image, "self-loader slots", result)?;
    }
    Ok(())
}

fn report_table(
    reader: &Reader<'_, impl ByteSource>,
    image: &mut Executable,
    table: &str,
    result: Result<(), FormatError>,
) -> Result<(), FormatError> {
    match result {
        Ok(()) => Ok(()),
        Err(error @ FormatError::Document(_)) => Err(error),
        Err(error) => {
            image.file_inventory.incomplete = true;
            reader.note(image, format!("NE {table}: {error}"))
        }
    }
}

fn nonresident_table(
    reader: &Reader<'_, impl ByteSource>,
    image: &Executable,
    layout: &Layout,
    size: u64,
) -> Result<Table, FormatError> {
    let start = layout.starts[NONRESIDENT];
    reader.range(start, size)?;
    let end = start + size;
    let overlaps_loader = layout.starts[..NONRESIDENT]
        .iter()
        .any(|&offset| offset >= layout.floor && offset < layout.ceiling && offset >= start);
    let overlaps_segment = image
        .ne_segments()
        .iter()
        .filter_map(|segment| segment.stored())
        .any(|stored| {
            let segment = stored.offset.get() - reader.slice.offset.get();
            start < segment + stored.len && end > segment
        });
    if start < layout.floor || overlaps_loader || overlaps_segment {
        return Err(reader.invalid("NE nonresident names overlap another structure", start));
    }
    Ok(Table { start, end })
}

type Entries = Vec<Option<usize>>;

fn entry_points(
    reader: &mut Reader<'_, impl ByteSource>,
    image: &mut Executable,
    table: Table,
    windows: bool,
    entries: &mut Entries,
) -> Result<(), FormatError> {
    let mut at = table.start;
    loop {
        let [count] = table.read::<1>(reader, at)?;
        if count == 0 {
            return Ok(());
        }
        let [segment] = table.read::<1>(reader, at + 1)?;
        let count = usize::from(count);
        let ordinal_end = entries.len() + count;
        if ordinal_end > MAX_FORMAT_ENTRIES {
            return Err(FormatError::Limit {
                resource: "NE entry ordinals",
                limit: MAX_FORMAT_ENTRIES,
            });
        }
        at += 2;
        let len = match segment {
            0 => {
                entries.resize(ordinal_end, None);
                continue;
            }
            0xff => 6,
            _ => 3,
        };
        table.range(reader, at, (len * count) as u64)?;
        for ordinal in entries.len() + 1..=ordinal_end {
            let (flags, detail, target, logical, status) = if segment == 0xff {
                let [flags, int, vector, segment, low, high] = table.read(reader, at)?;
                let offset = u16::from_le_bytes([low, high]);
                if [int, vector] == [0xcd, 0x3f] {
                    let (detail, target, logical, status) = segment_entry(image, segment, offset);
                    (flags, format!("movable {detail}"), target, logical, status)
                } else {
                    (
                        flags,
                        "invalid movable entry marker".to_owned(),
                        None,
                        None,
                        StructureStatus::Unsupported,
                    )
                }
            } else {
                let [flags, low, high] = table.read(reader, at)?;
                let offset = u16::from_le_bytes([low, high]);
                if windows && segment == 0xfe {
                    (
                        flags,
                        format!("constant {offset:04X}"),
                        None,
                        None,
                        StructureStatus::Interpreted,
                    )
                } else {
                    let (detail, target, logical, status) = segment_entry(image, segment, offset);
                    (flags, format!("fixed {detail}"), target, logical, status)
                }
            };
            let index = image.records.len();
            reader.record(
                image,
                StructureRecord {
                    name: format!("Entry #{ordinal}"),
                    kind: StructureKind::EntryPoint,
                    record: table.range(reader, at, len as u64)?,
                    target,
                    status,
                    detail: format!("{detail}, flags {flags:02X}"),
                },
            )?;
            if let Some(logical) = logical {
                image.logical_targets.insert(index, logical);
            }
            entries.push(Some(index));
            at += len as u64;
        }
    }
}

fn segment_entry(
    image: &Executable,
    segment: u8,
    offset: u16,
) -> (
    String,
    Option<FileRange>,
    Option<LogicalLocation>,
    StructureStatus,
) {
    let address = NeAddress {
        segment: u16::from(segment),
        offset,
    };
    if let Some(logical) = logical_segment_address(image, address, 1) {
        return (
            format!("{address}, decoded iteration"),
            None,
            Some(logical),
            StructureStatus::Interpreted,
        );
    }
    match image.va_to_file(address.packed()) {
        Ok(offset) => (
            address.to_string(),
            Some(FileRange { offset, len: 1 }),
            None,
            StructureStatus::Interpreted,
        ),
        Err(AddressError::ZeroFill) => (
            format!("{address}, allocation only at offset"),
            None,
            None,
            StructureStatus::Interpreted,
        ),
        Err(_) => {
            let iterated = usize::from(segment)
                .checked_sub(1)
                .and_then(|index| image.ne_segments().get(index))
                .is_some_and(|segment| segment.is_iterated());
            let reason = if iterated {
                "iterated segment"
            } else {
                "invalid segment address"
            };
            (
                format!("{address}, {reason}"),
                None,
                None,
                StructureStatus::Unsupported,
            )
        }
    }
}

fn export_names(
    reader: &mut Reader<'_, impl ByteSource>,
    image: &mut Executable,
    table: Table,
    entries: &[Option<usize>],
    resident: bool,
) -> Result<(), FormatError> {
    let prefix = if resident {
        "ResidentName"
    } else {
        "NonresidentName"
    };
    let mut at = table.start;
    loop {
        let [len] = table.read::<1>(reader, at)?;
        if len == 0 {
            if resident {
                image.file_inventory.claim_independent(table.range(
                    reader,
                    table.start,
                    at - table.start + 1,
                ));
            }
            return Ok(());
        }
        let record = table.range(reader, at, u64::from(len) + 3)?;
        let name = table.name(reader, at + 1, len)?;
        let ordinal = u16::from_le_bytes(table.read(reader, at + 1 + u64::from(len))?);
        if resident {
            image.file_inventory.claim(Ok(record));
        }
        let entry_index = usize::from(ordinal)
            .checked_sub(1)
            .and_then(|index| entries.get(index).copied().flatten());
        let entry = entry_index.map(|index| &image.records[index]);
        let logical = entry_index.and_then(|index| image.logical_target(index));
        let (target, status, detail) = match entry {
            Some(row) => (
                row.target,
                row.status,
                format!("entry #{ordinal}, {}", row.detail),
            ),
            None if ordinal == 0 => (
                None,
                StructureStatus::Interpreted,
                "module identity".to_owned(),
            ),
            None => (
                None,
                StructureStatus::Unsupported,
                format!("unresolved entry #{ordinal}"),
            ),
        };
        let has_entry = entry.is_some();
        let record_index = image.records.len();
        reader.record(
            image,
            StructureRecord {
                name: format!("{prefix} {name}"),
                kind: StructureKind::Name,
                record,
                target,
                status,
                detail,
            },
        )?;
        if let Some(logical) = logical {
            image.logical_targets.insert(record_index, logical);
        }
        if has_entry {
            // HIEW 8.63 writes a resident entry's name in the Decode address
            // column; the first resident name of an entry is shown.
            if resident
                && !name.trim().is_empty()
                && let Some(target) = target
            {
                image
                    .ne_export_names
                    .entry(target.offset)
                    .or_insert(image.ne_exports.len());
            }
            image.ne_exports.push(NeExport {
                name,
                ordinal,
                resident,
                record_index,
            });
        }
        at += record.len;
    }
}

fn module_references(
    reader: &mut Reader<'_, impl ByteSource>,
    image: &mut Executable,
    table: Table,
    imports: Table,
    count: usize,
    modules: &mut Vec<Option<String>>,
) -> Result<(), FormatError> {
    reader.table(table.start, count, 2)?;
    let range = table.range(reader, table.start, (count * 2) as u64)?;
    image.file_inventory.claim_independent(Ok(range));
    for index in 0..count {
        let at = table.start + (index * 2) as u64;
        let offset = u16::from_le_bytes(table.read(reader, at)?);
        let ordinal = index + 1;
        let (label, module, target, status, detail) = match imported_name(reader, imports, offset) {
            Ok((name, target)) => {
                image.file_inventory.claim(Ok(target));
                (
                    format!("ModuleRef #{ordinal} {name}"),
                    Some(name),
                    Some(target),
                    StructureStatus::Interpreted,
                    format!("imported name table offset {offset:04X}"),
                )
            }
            Err(error @ (FormatError::Document(_) | FormatError::Limit { .. })) => {
                return Err(error);
            }
            Err(error) => {
                image.file_inventory.incomplete = true;
                (
                    format!("ModuleRef #{ordinal}"),
                    None,
                    None,
                    StructureStatus::Unsupported,
                    error.to_string(),
                )
            }
        };
        reader.record(
            image,
            StructureRecord {
                name: label,
                kind: StructureKind::Import,
                record: table.range(reader, at, 2)?,
                target,
                status,
                detail,
            },
        )?;
        modules.push(module);
    }
    Ok(())
}

fn imported_name(
    reader: &mut Reader<'_, impl ByteSource>,
    imports: Table,
    offset: u16,
) -> Result<(String, FileRange), FormatError> {
    let start = imports.start + u64::from(offset);
    let [len] = imports.read::<1>(reader, start)?;
    if len == 0 {
        return Err(reader.invalid("NE imported name is empty", start));
    }
    let record = imports.range(reader, start, u64::from(len) + 1)?;
    Ok((imports.name(reader, start + 1, len)?, record))
}
