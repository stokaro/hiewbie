//! Relocation records establish file-backed pointer slots, never runtime code.

use std::collections::{BTreeMap, BTreeSet};

use super::{
    ByteSource, FileRange, FormatError, Loader, MAX_SYMBOLS, Machine, Reader, u32_at, u64_at,
};
use crate::formats::elf::dynamic::{
    DT_JMPREL, DT_PLTREL, DT_PLTRELSZ, DT_REL, DT_RELA, DT_RELAENT, DT_RELASZ, DT_RELENT, DT_RELSZ,
};

const MAX_RELOCATIONS: usize = 4 * MAX_SYMBOLS;

pub(super) enum Slot {
    Unique {
        address: u64,
        record: FileRange,
        kind: &'static str,
    },
    Ambiguous,
}

#[derive(Clone, Copy)]
pub(super) struct Relocation {
    pub(super) symbol: usize,
    address: u64,
    kind: u32,
    record: FileRange,
}

pub(super) fn read<S: ByteSource>(
    loader: &Loader<'_>,
    reader: &mut Reader<'_, S>,
) -> Result<Vec<Relocation>, FormatError> {
    let mut tables = Vec::new();
    for (address, size, entry, layout) in [
        (DT_RELA, DT_RELASZ, DT_RELAENT, DT_RELA),
        (DT_REL, DT_RELSZ, DT_RELENT, DT_REL),
        (DT_JMPREL, DT_PLTRELSZ, DT_PLTREL, 0),
    ] {
        let (address, size) = match (loader.get(address), loader.get(size)) {
            (None, None) if layout != 0 || loader.get(entry).is_none() => continue,
            (Some(address), Some(size)) => (address, size),
            _ => return Err(reader.invalid("incomplete ELF dynamic relocation table tags", 0)),
        };
        let word = u64::from(loader.image.bitness / 8);
        let width = match (layout, loader.get(entry)) {
            (DT_REL, Some(width)) if width == 2 * word => width,
            (DT_RELA, Some(width)) if width == 3 * word => width,
            (0, Some(DT_REL)) => 2 * word,
            (0, Some(DT_RELA)) => 3 * word,
            _ => return Err(reader.invalid("invalid ELF dynamic relocation entry size or kind", 0)),
        };
        if !size.is_multiple_of(width) {
            return Err(reader.invalid("truncated ELF dynamic relocation record", 0));
        }
        if size != 0 {
            let at = loader.table_at(reader, address, size)?;
            tables.push((at, size, width));
        }
    }
    let mut records = Vec::new();
    let mut seen = BTreeSet::new();
    let mut remaining = MAX_RELOCATIONS;
    let endian = loader.image.endian;
    let word = u64::from(loader.image.bitness / 8);
    for (at, size, width) in tables {
        let count = size / width;
        if count > remaining as u64 {
            return Err(FormatError::Limit {
                resource: "ELF dynamic relocation records",
                limit: MAX_RELOCATIONS,
            });
        }
        remaining -= count as usize;
        let bytes = reader.bytes(at, size as usize)?;
        for (index, bytes) in bytes.chunks_exact(width as usize).enumerate() {
            let record = at + index as u64 * width;
            if !seen.insert(record) {
                continue;
            }
            let (address, symbol, kind) = if word == 8 {
                let info = u64_at(bytes, 8, endian);
                (u64_at(bytes, 0, endian), (info >> 32) as usize, info as u32)
            } else {
                let info = u32_at(bytes, 4, endian);
                (
                    u64::from(u32_at(bytes, 0, endian)),
                    (info >> 8) as usize,
                    info & 0xff,
                )
            };
            records.push(Relocation {
                symbol,
                address,
                kind,
                record: reader.range(record, width)?,
            });
        }
    }
    Ok(records)
}

pub(super) fn slots<S: ByteSource>(
    loader: &Loader<'_>,
    reader: &Reader<'_, S>,
    records: Vec<Relocation>,
    symbols: usize,
) -> Result<BTreeMap<usize, Slot>, FormatError> {
    let mut slots = BTreeMap::new();
    let word = u64::from(loader.image.bitness / 8);
    for Relocation {
        symbol,
        address,
        kind,
        record,
    } in records
    {
        if symbol >= symbols {
            return Err(FormatError::Invalid {
                message: "ELF dynamic relocation symbol index is out of range",
                offset: record.offset,
            });
        }
        let Some(kind) = slot_kind(loader.image.machine, word, kind).filter(|_| symbol != 0) else {
            continue;
        };
        if !address.is_multiple_of(word) {
            continue;
        }
        match loader.mapped(reader, address, word) {
            Ok(_) => {}
            Err(error @ FormatError::Limit { .. }) => return Err(error),
            Err(_) => continue,
        }
        match slots.entry(symbol) {
            std::collections::btree_map::Entry::Occupied(mut existing) => {
                if matches!(existing.get(), Slot::Unique { address: old, .. } if *old != address) {
                    existing.insert(Slot::Ambiguous);
                }
            }
            std::collections::btree_map::Entry::Vacant(existing) => {
                existing.insert(Slot::Unique {
                    address,
                    record,
                    kind,
                });
            }
        }
    }
    Ok(slots)
}

fn slot_kind(machine: Machine, width: u64, kind: u32) -> Option<&'static str> {
    match (machine, width, kind) {
        (Machine::X86, 4, 6)
        | (Machine::X86_64, 8, 6)
        | (Machine::Arm, 4, 21)
        | (Machine::Aarch64, 8, 1025) => Some("GLOB_DAT"),
        (Machine::X86, 4, 7)
        | (Machine::X86_64, 8, 7)
        | (Machine::Arm, 4, 22)
        | (Machine::Aarch64, 8, 1026)
        | (Machine::Other(243), 4 | 8, 5) => Some("JUMP_SLOT"),
        _ => None,
    }
}
