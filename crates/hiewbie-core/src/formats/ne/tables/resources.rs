//! The Windows and OS/2 resource tables use different record and address domains.

use std::collections::BTreeMap;

use crate::formats::compressed::{LogicalLocation, LogicalOffset};

use super::{
    ByteSource, Executable, FormatError, MAX_FORMAT_ENTRIES, MAX_SECTOR_SHIFT, Reader,
    StructureKind, StructureRecord, StructureStatus, Table, word,
};

pub(super) fn os2(
    reader: &mut Reader<'_, impl ByteSource>,
    image: &mut Executable,
    table: Table,
    count: usize,
) -> Result<(), FormatError> {
    reader.table(table.start, count, 4)?;
    let range = table.range(reader, table.start, (count * 4) as u64)?;
    image.file_inventory.claim_independent(Ok(range));
    let first_segment = image.regions.len().checked_sub(count).ok_or_else(|| {
        reader.invalid("NE resource count exceeds the segment count", table.start)
    })?;
    for index in 0..count {
        let at = table.start + (index * 4) as u64;
        let row = table.read::<4>(reader, at)?;
        let segment = first_segment + index;
        let backing = &image.records[segment];
        let target = backing.target;
        let status = backing.status;
        let iterated = image.ne_segments()[segment].is_iterated();
        let location = if iterated {
            "iterated data"
        } else if target.is_some() {
            "file-backed"
        } else {
            "allocation only"
        };
        let logical = image
            .compressed_sections
            .iter()
            .find(|source| source.index == segment + 1)
            .map(|source| LogicalLocation {
                section: source.index,
                offset: LogicalOffset::new(0),
                len: source.decoded_len,
            });
        let index = image.records.len();
        reader.record(
            image,
            StructureRecord {
                name: format!("Resource type #{} / id #{}", word(&row, 0), word(&row, 2)),
                kind: StructureKind::ResourceData,
                record: table.range(reader, at, 4)?,
                target,
                status,
                detail: format!("OS/2 segment {}, {location}", segment + 1),
            },
        )?;
        if let Some(logical) = logical {
            image.logical_targets.insert(index, logical);
        }
    }
    Ok(())
}

pub(super) fn windows(
    reader: &mut Reader<'_, impl ByteSource>,
    image: &mut Executable,
    table: Table,
    payload_floor: u64,
) -> Result<(), FormatError> {
    let shift = u16::from_le_bytes(table.read(reader, table.start)?);
    if shift > MAX_SECTOR_SHIFT {
        return Err(reader.invalid(
            "NE resource alignment shift overflows a file offset",
            table.start,
        ));
    }
    let mut at = table.start + 2;
    let mut rows = Vec::new();
    let mut type_count = 0;
    loop {
        let kind = u16::from_le_bytes(table.read(reader, at)?);
        if kind == 0 {
            at += 2;
            break;
        }
        type_count += 1;
        let header = table.read::<8>(reader, at)?;
        let count = usize::from(word(&header, 2));
        if type_count > MAX_FORMAT_ENTRIES || rows.len() + count > MAX_FORMAT_ENTRIES {
            return Err(FormatError::Limit {
                resource: "NE resources",
                limit: MAX_FORMAT_ENTRIES,
            });
        }
        at += 8;
        table.range(reader, at, (count * 12) as u64)?;
        for _ in 0..count {
            let row = table.read::<12>(reader, at)?;
            rows.push((at, kind, row));
            at += 12;
        }
    }
    let mut names = BTreeMap::new();
    let last_name_offset = rows
        .iter()
        .flat_map(|(_, kind, row)| [*kind, word(row, 6)])
        .filter(|&id| id & 0x8000 == 0)
        .map(u64::from)
        .max();
    while at < table.end && last_name_offset.is_some_and(|last| at - table.start <= last) {
        let [len] = table.read::<1>(reader, at)?;
        if len == 0 {
            at += 1;
            break;
        }
        if names.len() == MAX_FORMAT_ENTRIES {
            return Err(FormatError::Limit {
                resource: "NE resource names",
                limit: MAX_FORMAT_ENTRIES,
            });
        }
        let name = table.name(reader, at + 1, len)?;
        names.insert((at - table.start) as u16, name);
        at += u64::from(len) + 1;
    }
    image
        .file_inventory
        .claim_independent(table.range(reader, table.start, at - table.start));
    for (at, kind, row) in rows {
        let id = word(&row, 6);
        let start = u64::from(word(&row, 0)) << shift;
        let len = u64::from(word(&row, 2)) << shift;
        let kind_name = resource_id(&names, kind);
        let id_name = resource_id(&names, id);
        let metadata_valid = kind_name.is_some() && id_name.is_some();
        let (target, status, location) = if !metadata_valid {
            (
                None,
                StructureStatus::Unsupported,
                "invalid resource identifier",
            )
        } else if len == 0 {
            (None, StructureStatus::Interpreted, "empty payload")
        } else if start < payload_floor {
            (
                None,
                StructureStatus::Unsupported,
                "payload overlaps loader tables",
            )
        } else if let Ok(target) = reader.range(start, len) {
            (Some(target), StructureStatus::Interpreted, "file-backed")
        } else {
            (None, StructureStatus::Unsupported, "payload exceeds file")
        };
        if status == StructureStatus::Unsupported {
            image.file_inventory.incomplete = true;
        }
        if let Some(target) = target {
            // A resource can name bytes already covered by a load region.
            image.file_inventory.claim(Ok(target));
        }
        let kind_name = kind_name.unwrap_or_else(|| format!("?{kind:04X}"));
        let id_name = id_name.unwrap_or_else(|| format!("?{id:04X}"));
        let flags = word(&row, 4);
        reader.record(
            image,
            StructureRecord {
                name: format!("Resource type {kind_name} / id {id_name}"),
                kind: StructureKind::ResourceData,
                record: table.range(reader, at, 12)?,
                target,
                status,
                detail: format!("Windows flags {flags:04X}, stored length {len:X}, {location}"),
            },
        )?;
    }
    Ok(())
}

fn resource_id(names: &BTreeMap<u16, String>, id: u16) -> Option<String> {
    if id & 0x8000 != 0 {
        Some(format!("#{}", id & 0x7fff))
    } else {
        names.get(&id).map(|name| format!("{name:?}"))
    }
}
