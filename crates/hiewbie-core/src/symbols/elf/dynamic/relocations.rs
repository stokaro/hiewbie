//! Relocation records establish file-backed pointer slots, never runtime code.

use std::collections::{BTreeMap, BTreeSet};

use super::{
    ByteSource, FileRange, FormatError, Loader, MAX_SYMBOLS, Machine, Reader, u32_at, u64_at,
};
use crate::formats::elf::dynamic::{
    DT_JMPREL, DT_PLTREL, DT_PLTRELSZ, DT_REL, DT_RELA, DT_RELAENT, DT_RELASZ, DT_RELENT, DT_RELR,
    DT_RELRENT, DT_RELRSZ, DT_RELSZ, is_relative_pointer,
};

use crate::formats::{Endian, PointerRelocation, RelocatedValue, VirtualAddress};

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
    addend: Option<VirtualAddress>,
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
            if tables.iter().any(|&(other, length, stride)| {
                at < other + length && other < at + size && width != stride
            }) {
                return Err(reader.invalid(
                    "ELF dynamic relocation tables overlap with incompatible entry widths",
                    at,
                ));
            }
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
                addend: (width == 3 * word)
                    .then(|| VirtualAddress::new(value(&bytes[(2 * word) as usize..], endian))),
            });
        }
    }
    Ok(records)
}

pub(super) fn pointers<S: ByteSource>(
    loader: &Loader<'_>,
    reader: &mut Reader<'_, S>,
) -> Result<(Vec<PointerRelocation>, bool), FormatError> {
    if let Some(packed) = loader.get(DT_RELR)
        && [DT_REL, DT_RELA, DT_JMPREL]
            .iter()
            .any(|&tag| loader.get(tag) == Some(packed))
    {
        return Ok((Vec::new(), true));
    }
    let records = match read(loader, reader) {
        Ok(records) => records,
        Err(error @ FormatError::Document(_)) => return Err(error),
        // A missing binding table prevents ruling out a conflicting relocation.
        Err(_) => return Ok((Vec::new(), true)),
    };
    let width = u64::from(loader.image.bitness / 8);
    let mut pointers = PointerSources {
        loader,
        width,
        pointers: Vec::new(),
        incomplete: false,
    };
    for record in records {
        let eligible_alignment = !matches!(loader.image.machine, Machine::Arm | Machine::Aarch64)
            || record.address.is_multiple_of(width);
        let value = if !eligible_alignment {
            continue;
        } else if record.symbol == 0
            && is_relative_pointer(loader.image.machine, loader.image.bitness, record.kind)
        {
            record
                .addend
                .map_or(RelocatedValue::Stored, RelocatedValue::Preferred)
        } else if slot_kind(loader.image.machine, width, record.kind).is_some()
            || matches!(
                (loader.image.machine, loader.image.bitness, record.kind),
                (Machine::X86, 32, 42)
                    | (Machine::X86_64, 32 | 64, 37)
                    | (Machine::Arm, 32, 160)
                    | (Machine::Aarch64, 64, 1032)
            )
        {
            RelocatedValue::RuntimeDependent
        } else {
            continue;
        };
        pointers.add(reader, record.address, record.record, value)?;
    }

    let committed = pointers.pointers.len();
    if let Err(error) = pointers.packed(reader) {
        if matches!(error, FormatError::Document(_)) {
            return Err(error);
        }
        pointers.pointers.truncate(committed);
        pointers.incomplete = true;
    }
    Ok((pointers.pointers, pointers.incomplete))
}

struct PointerSources<'a> {
    loader: &'a Loader<'a>,
    width: u64,
    pointers: Vec<PointerRelocation>,
    incomplete: bool,
}

impl PointerSources<'_> {
    fn add<S: ByteSource>(
        &mut self,
        reader: &Reader<'_, S>,
        address: u64,
        record: FileRange,
        value: RelocatedValue,
    ) -> Result<(), FormatError> {
        let at = match self.loader.mapped(reader, address, self.width) {
            Ok(at) => at,
            Err(error @ FormatError::Limit { .. }) => return Err(error),
            Err(_) => return Ok(()),
        };
        self.pointers.push(PointerRelocation {
            source: reader.range(at, self.width)?,
            record,
            value,
        });
        Ok(())
    }

    fn packed<S: ByteSource>(&mut self, reader: &mut Reader<'_, S>) -> Result<(), FormatError> {
        let loader = self.loader;
        let width = self.width;
        let (address, size) = match (
            loader.get(DT_RELR),
            loader.get(DT_RELRSZ),
            loader.get(DT_RELRENT),
        ) {
            (None, None, None) => return Ok(()),
            (Some(address), Some(size), Some(entry))
                if entry == width && size.is_multiple_of(width) =>
            {
                (address, size)
            }
            _ => return Err(reader.invalid("invalid ELF dynamic RELR table geometry", 0)),
        };
        if size == 0 {
            return Ok(());
        }
        let mut remaining = MAX_RELOCATIONS - self.pointers.len();
        let limit = || FormatError::Limit {
            resource: "ELF dynamic pointer relocation records",
            limit: MAX_RELOCATIONS,
        };
        if size / width > remaining as u64 {
            return Err(limit());
        }
        let at = loader.table_at(reader, address, size)?;
        let bytes = reader.bytes(at, size as usize)?;
        let mut next = None;
        for (index, word) in bytes.chunks_exact(width as usize).enumerate() {
            let at = at + index as u64 * width;
            let record = reader.range(at, width)?;
            let word = value(word, loader.image.endian);
            let overflow = || reader.invalid("ELF dynamic RELR offset overflows", at);
            let (base, mut bits, advance) = if word & 1 == 0 {
                (word, 1, width)
            } else {
                let base =
                    next.ok_or_else(|| reader.invalid("ELF dynamic RELR bitmap has no base", at))?;
                (base, word >> 1, (width * 8 - 1) * width)
            };
            let span_end = base.checked_add(advance).ok_or_else(overflow)?;
            if width == 4 && span_end > (1_u64 << 32) {
                return Err(overflow());
            }
            next = Some(span_end);
            remaining = remaining
                .checked_sub(bits.count_ones() as usize)
                .ok_or_else(limit)?;
            while bits != 0 {
                let offset = u64::from(bits.trailing_zeros()) * width;
                self.add(reader, base + offset, record, RelocatedValue::Stored)?;
                bits &= bits - 1;
            }
        }
        Ok(())
    }
}

fn value(bytes: &[u8], endian: Endian) -> u64 {
    if bytes.len() == 4 {
        u64::from(u32_at(bytes, 0, endian))
    } else {
        u64_at(bytes, 0, endian)
    }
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
        ..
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
