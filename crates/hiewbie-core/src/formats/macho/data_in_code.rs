//! Mach-O LC_DATA_IN_CODE records and checked instruction-stream boundaries.

use super::super::{
    Executable, FileRange, FormatError, MAX_FORMAT_ENTRIES, MAX_FORMAT_READ_BYTES,
    MAX_FORMAT_RECORDS, Reader, StructureKind, StructureRecord, StructureStatus, u16_at, u32_at,
};
use super::commands::SectionInventory;
use crate::{ByteSource, FileOffset};

const ENTRY_BYTES: u64 = 8;

pub(super) fn describe<S: ByteSource>(
    reader: &mut Reader<'_, S>,
    image: &mut Executable,
    record: &mut StructureRecord,
    at: u64,
) -> Result<Option<FileRange>, FormatError> {
    record.name.push_str(" LC_DATA_IN_CODE");
    if record.record.len != 16 {
        record.status = StructureStatus::Unsupported;
        record.detail = "LC_DATA_IN_CODE has the wrong command size.".into();
        return Ok(None);
    }
    let bytes = reader.read::<16>(at)?;
    let offset = u64::from(u32_at(&bytes, 8, image.endian));
    let size = u64::from(u32_at(&bytes, 12, image.endian));
    reader.field(image, "DataInCode.TableOffset", offset, at + 8, 4)?;
    reader.field(image, "DataInCode.TableBytes", size, at + 12, 4)?;
    match reader.range(offset, size) {
        Ok(range) => {
            image.file_inventory.claim(Ok(range));
            record.target = (size != 0).then_some(range);
            record.detail = format!(
                "Data-in-code table at file 0x{:X}, 0x{size:X} bytes.",
                range.offset.get()
            );
            Ok(Some(range))
        }
        Err(error) => {
            image.file_inventory.incomplete = true;
            record.status = StructureStatus::Unsupported;
            record.detail = format!("Data-in-code table is unavailable: {error}.");
            Ok(None)
        }
    }
}

pub(super) fn inspect<S: ByteSource>(
    reader: &mut Reader<'_, S>,
    image: &mut Executable,
    sections: &SectionInventory,
    object: bool,
    commands: &[(usize, Option<FileRange>)],
) -> Result<(), FormatError> {
    let [(command, table)] = commands else {
        for &(command, _) in commands {
            incomplete(image, command, "Duplicate LC_DATA_IN_CODE commands.");
        }
        return Ok(());
    };
    let command = *command;
    let Some(table) = table else {
        image.macho_code_data_incomplete = true;
        return Ok(());
    };
    let count = table.len / ENTRY_BYTES;
    if table.len % ENTRY_BYTES != 0 {
        incomplete(
            image,
            command,
            "The table has an incomplete eight-byte entry.",
        );
        return Ok(());
    }
    if count > MAX_FORMAT_ENTRIES as u64
        || count > (MAX_FORMAT_RECORDS - image.records.len()) as u64
        || table.len > (MAX_FORMAT_READ_BYTES - reader.read_bytes) as u64
    {
        incomplete(
            image,
            command,
            "The table exceeds the metadata inspection budget.",
        );
        return Ok(());
    }
    if count == 0 {
        return Ok(());
    }
    let base = if object {
        // MH_OBJECT records use the original section address domain.
        Some(0)
    } else {
        // The linked offset is relative to mach_header's VA, not its file position.
        image
            .unique_file_to_va(image.slice.offset)
            .ok()
            .map(|address| address.get())
    };
    let local = table.offset.get() - image.slice.offset.get();
    let mut bytes = vec![0; table.len as usize];
    if let Err(error) = reader.read_into(local, &mut bytes) {
        incomplete(
            image,
            command,
            &format!("The table could not be read: {error}."),
        );
        return Ok(());
    }
    let mut claims = Vec::new();
    let (entries, _) = bytes.as_chunks::<{ ENTRY_BYTES as usize }>();
    for (index, bytes) in entries.iter().enumerate() {
        let relative = u64::from(u32_at(bytes, 0, image.endian));
        let length = u64::from(u16_at(bytes, 4, image.endian));
        let kind = u16_at(bytes, 6, image.endian);
        let name = match kind {
            1 => Some("Data"),
            2 => Some("8-bit jump table"),
            3 => Some("16-bit jump table"),
            4 => Some("32-bit jump table"),
            5 => Some("Absolute 32-bit jump table"),
            _ => None,
        };
        let target = base
            .and_then(|base| base.checked_add(relative))
            .ok_or("Code address is unavailable or overflows")
            .and_then(|address| target(image, sections, address, length));
        let mut detail = format!("Offset=0x{relative:X}, length=0x{length:X}, kind=0x{kind:X}.");
        let status = if let (Ok(range), Some(name)) = (target, name) {
            detail.push_str(&format!(" {name} at file 0x{:X}.", range.offset.get()));
            StructureStatus::Interpreted
        } else {
            let reason = target.err().unwrap_or("Unknown data-in-code kind");
            detail.push_str(&format!(" {reason}."));
            image.macho_code_data_incomplete = true;
            StructureStatus::Unsupported
        };
        if let Ok(range) = target {
            claims.push((range, image.records.len()));
        }
        reader.record(
            image,
            StructureRecord {
                name: format!("DataInCode[{index}]"),
                kind: StructureKind::DataInCode,
                record: reader.range(local + index as u64 * ENTRY_BYTES, ENTRY_BYTES)?,
                target: target
                    .ok()
                    .filter(|_| status == StructureStatus::Interpreted),
                status,
                detail,
            },
        )?;
    }
    // Unknown kinds still make physical claims. Do not mask instructions using
    // a known entry when another entry also claims any of the same bytes.
    claims.sort_unstable_by_key(|(range, _)| range.offset);
    let mut first = 0;
    while let Some(&(range, record)) = claims.get(first) {
        let mut end = range.offset.get() + range.len;
        let mut after = first + 1;
        while let Some(&(next, _)) = claims
            .get(after)
            .filter(|(next, _)| next.offset.get() < end)
        {
            end = end.max(next.offset.get() + next.len);
            after += 1;
        }
        if after == first + 1 {
            if image.records[record].status == StructureStatus::Interpreted {
                image.macho_code_data.push(range);
            }
        } else {
            image.macho_code_data_incomplete = true;
            for &(_, record) in &claims[first..after] {
                let record = &mut image.records[record];
                record.status = StructureStatus::Unsupported;
                record.target = None;
                record.detail.push_str(" Overlapping data-in-code ranges.");
            }
        }
        first = after;
    }
    if image.macho_code_data_incomplete {
        incomplete(
            image,
            command,
            "Some inline data ranges could not be verified.",
        );
    }
    Ok(())
}

fn incomplete(image: &mut Executable, command: usize, note: &str) {
    image.macho_code_data_incomplete = true;
    let record = &mut image.records[command];
    record.status = StructureStatus::Unsupported;
    if !record.detail.is_empty() {
        record.detail.push(' ');
    }
    record.detail.push_str(note);
}

fn target(
    image: &Executable,
    sections: &SectionInventory,
    address: u64,
    length: u64,
) -> Result<FileRange, &'static str> {
    let end = address
        .checked_add(length)
        .filter(|&end| end > address)
        .ok_or("Empty or overflowing data range")?;
    let mut sections_at_address = sections.entries.iter().filter(|section| {
        section.size != 0
            && section.address < end
            && address < section.address.saturating_add(section.size)
    });
    let section = sections_at_address
        .next()
        .ok_or("No instruction section backs this range")?;
    if sections_at_address.next().is_some() {
        return Err("The range crosses or overlaps Mach-O sections");
    }
    let file = section
        .file
        .filter(|_| section.geometry_verified && section.instructions)
        .ok_or("The instruction section has no verified stored bytes")?;
    let delta = address
        .checked_sub(section.address)
        .filter(|&delta| delta <= file.len && length <= file.len - delta)
        .ok_or("The range exceeds its instruction section")?;
    let start = file
        .offset
        .get()
        .checked_add(delta)
        .ok_or("File offset overflows")?;
    let file_end = start.checked_add(length).ok_or("File range overflows")?;
    if sections.entries.iter().any(|other| {
        !std::ptr::eq(other, section)
            && other.file.is_some_and(|other| {
                other.len != 0
                    && other.offset.get() < file_end
                    && start < other.offset.get().saturating_add(other.len)
            })
    }) {
        return Err("Overlapping sections claim the stored bytes");
    }
    let mut regions = image.regions.iter().filter(|region| {
        (region.memory_size != 0
            && region.address.get() < end
            && address < region.address.get().saturating_add(region.memory_size))
            || (region.file.len != 0
                && region.file.offset.get() < file_end
                && start < region.file.offset.get().saturating_add(region.file.len))
    });
    let region = regions.next().ok_or("The range is not mapped")?;
    if regions.next().is_some() {
        return Err("Overlapping image mappings claim the range");
    }
    let relative = address
        .checked_sub(region.address.get())
        .ok_or("The range begins outside the mapped bytes")?;
    if !region.executable
        || end > region.address.get().saturating_add(region.memory_size)
        || file_end > region.file.offset.get().saturating_add(region.file.len)
        || region.file.offset.get().checked_add(relative) != Some(start)
    {
        return Err("The range does not map to contiguous stored instruction bytes");
    }
    Ok(FileRange {
        offset: FileOffset::new(start),
        len: length,
    })
}
