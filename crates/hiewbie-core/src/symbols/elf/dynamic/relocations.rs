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
use crate::symbols::merged_spans;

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

impl Relocation {
    fn pointer_value(self, machine: Machine, bits: u8) -> RelocatedValue {
        if self.symbol == 0 && is_relative_pointer(machine, bits, self.kind) {
            self.addend
                .map_or(RelocatedValue::Stored, RelocatedValue::Preferred)
        } else {
            RelocatedValue::RuntimeDependent
        }
    }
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
                at < other + length
                    && other < at + size
                    && (width != stride || !at.abs_diff(other).is_multiple_of(width))
            }) {
                return Err(reader.invalid(
                    "ELF dynamic relocation tables overlap with incompatible entry boundaries",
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
    if packed_aliases_other_table(loader) {
        return Ok((Vec::new(), true));
    }
    let records = match read(loader, reader) {
        Ok(records) => records,
        Err(error @ FormatError::Document(_)) => return Err(error),
        // A missing binding table prevents ruling out a conflicting relocation.
        Err(_) => return Ok((Vec::new(), true)),
    };
    let machine = loader.image.machine;
    let bits = loader.image.bitness;
    let width = u64::from(bits / 8);
    let remaining = MAX_RELOCATIONS - records.len();
    let mut pointers = PointerSources {
        loader,
        pointers: loader.image.pointer_relocations.clone(),
        blocking_writes: Vec::new(),
        incomplete: false,
    };
    for record in records {
        let Some(size) = write_width(machine, bits, record.kind) else {
            // An unknown write can affect any slot ending after its address.
            pointers.blocking_writes.push((record.address, u64::MAX));
            pointers.incomplete = true;
            continue;
        };
        let eligible_alignment = !matches!(machine, Machine::Arm | Machine::Aarch64)
            || record.address.is_multiple_of(width);
        let value = record.pointer_value(machine, bits);
        if eligible_alignment && size == width && value != RelocatedValue::RuntimeDependent {
            pointers.add(reader, record.address, width, record.record, value)?;
        } else if size != 0 {
            pointers.block(record.address, size);
        }
    }

    if let Err(error) = for_each_packed(loader, reader, remaining, |reader, address, record| {
        pointers.add(reader, address, width, record, RelocatedValue::Stored)
    }) {
        if matches!(error, FormatError::Document(_)) {
            return Err(error);
        }
        // An unreadable packed table can contain writes anywhere in the image.
        return Ok((Vec::new(), true));
    }
    pointers.finish()
}

#[derive(Debug)]
struct BranchWrite {
    start: u64,
    end: u64,
    value: RelocatedValue,
}

/// Dynamic writes in the preferred VA domain, including writes without a
/// file-backed range. The table is built once for the current logical image.
#[derive(Debug)]
pub(crate) struct ElfBranchPointers {
    writes: Vec<BranchWrite>,
    // For each inclusive prefix, the index with the greatest end and the
    // second greatest end. Both matter when validating a partial overlap.
    end_prefixes: Vec<(usize, u64)>,
    unknown_start: Option<u64>,
}

impl ElfBranchPointers {
    pub(crate) fn at(
        &self,
        slot: VirtualAddress,
        width: usize,
    ) -> Result<Option<RelocatedValue>, FormatError> {
        let start = slot.get();
        let end = start
            .checked_add(width as u64)
            .ok_or(FormatError::Unsupported(
                "ELF branch pointer span overflows",
            ))?;
        if self.unknown_start.is_some_and(|unknown| unknown < end) {
            return Err(FormatError::Unsupported(
                "unsupported ELF dynamic relocation before the end of the pointer",
            ));
        }
        let count = self.writes.partition_point(|write| write.start < end);
        let Some((longest, second_end)) =
            count.checked_sub(1).map(|index| self.end_prefixes[index])
        else {
            return Ok(None);
        };
        if second_end > start {
            return Err(FormatError::Unsupported(
                "overlapping ELF dynamic relocations",
            ));
        }
        let write = &self.writes[longest];
        if write.end <= start {
            return Ok(None);
        }
        if write.value == RelocatedValue::RuntimeDependent
            || (write.start == start && write.end == end)
        {
            return Ok(Some(write.value));
        }
        Err(FormatError::Unsupported(
            "partial ELF dynamic pointer relocation",
        ))
    }
}

pub(super) fn branch_pointers<S: ByteSource>(
    loader: &Loader<'_>,
    reader: &mut Reader<'_, S>,
) -> Result<ElfBranchPointers, FormatError> {
    let machine = loader.image.machine;
    let bits = loader.image.bitness;
    if !matches!(
        (machine, bits, loader.image.endian),
        (Machine::X86, 32, Endian::Little)
            | (Machine::X86_64, 32 | 64, Endian::Little)
            | (Machine::Arm, 32, _)
    ) {
        return Err(FormatError::Unsupported(
            "ELF branch pointer relocation machine",
        ));
    }
    if packed_aliases_other_table(loader) {
        return Err(reader.invalid("ELF packed relocations alias another table", 0));
    }
    let records = read(loader, reader)?;
    let remaining = MAX_RELOCATIONS - records.len();
    let mut unknown_start = None::<u64>;
    let mut writes = Vec::with_capacity(records.len());
    for record in records {
        match write_width(machine, bits, record.kind) {
            Some(0) => {}
            Some(size) => writes.push(BranchWrite {
                start: record.address,
                end: record.address.saturating_add(size),
                value: record.pointer_value(machine, bits),
            }),
            None => {
                unknown_start =
                    Some(unknown_start.map_or(record.address, |first| first.min(record.address)));
            }
        }
    }
    let packed_width = u64::from(bits / 8);
    for_each_packed(loader, reader, remaining, |_, address, _| {
        writes.push(BranchWrite {
            start: address,
            end: address + packed_width,
            value: RelocatedValue::Stored,
        });
        Ok(())
    })?;
    writes.sort_unstable_by_key(|write| write.start);
    let mut end_prefixes: Vec<(usize, u64)> = Vec::with_capacity(writes.len());
    for (index, write) in writes.iter().enumerate() {
        let prefix = match end_prefixes.last().copied() {
            Some((longest, second_end)) if writes[longest].end >= write.end => {
                (longest, write.end.max(second_end))
            }
            Some((longest, _)) => (index, writes[longest].end),
            None => (index, 0),
        };
        end_prefixes.push(prefix);
    }
    Ok(ElfBranchPointers {
        writes,
        end_prefixes,
        unknown_start,
    })
}

fn write_width(machine: Machine, bits: u8, kind: u32) -> Option<u64> {
    let raw_machine = match machine {
        Machine::X86 => 3,
        Machine::X86_64 => 62,
        Machine::Arm => 40,
        Machine::Aarch64 => 183,
        _ => {
            let width = u64::from(bits / 8);
            return slot_kind(machine, width, kind).map(|_| width);
        }
    };
    crate::formats::elf::relocation_width(raw_machine, bits, kind)
}

fn packed_aliases_other_table(loader: &Loader<'_>) -> bool {
    loader.get(DT_RELR).is_some_and(|packed| {
        [DT_REL, DT_RELA, DT_JMPREL]
            .iter()
            .any(|&tag| loader.get(tag) == Some(packed))
    })
}

struct PointerSources<'a> {
    loader: &'a Loader<'a>,
    pointers: Vec<PointerRelocation>,
    blocking_writes: Vec<(u64, u64)>,
    incomplete: bool,
}

impl PointerSources<'_> {
    fn add<S: ByteSource>(
        &mut self,
        reader: &Reader<'_, S>,
        address: u64,
        width: u64,
        record: FileRange,
        value: RelocatedValue,
    ) -> Result<(), FormatError> {
        let at = match self.loader.mapped(reader, address, width) {
            Ok(at) => at,
            Err(error @ FormatError::Limit { .. }) => return Err(error),
            Err(_) => {
                self.block(address, width);
                return Ok(());
            }
        };
        self.pointers.push(PointerRelocation {
            source: reader.range(at, width)?,
            record,
            value,
        });
        Ok(())
    }

    fn block(&mut self, address: u64, size: u64) {
        self.blocking_writes
            .push((address, address.saturating_add(size)));
    }

    fn finish(mut self) -> Result<(Vec<PointerRelocation>, bool), FormatError> {
        self.incomplete |= crate::formats::finalize_pointer_relocations(&mut self.pointers);
        if !self.blocking_writes.is_empty() {
            self.loader.charge_mappings(self.pointers.len())?;
            let writes = merged_spans(self.blocking_writes);
            let prior = self.pointers.len();
            self.pointers.retain(|entry| {
                let Ok(start) = self.loader.image.file_to_va(entry.source.offset) else {
                    return false;
                };
                let Some(end) = start.get().checked_add(entry.source.len) else {
                    return false;
                };
                let first = writes.partition_point(|&(_, end)| end <= start.get());
                writes.get(first).is_none_or(|&(first, _)| first >= end)
            });
            self.incomplete |= prior != self.pointers.len();
        }
        Ok((self.pointers, self.incomplete))
    }
}

fn for_each_packed<S: ByteSource>(
    loader: &Loader<'_>,
    reader: &mut Reader<'_, S>,
    mut remaining: usize,
    mut visit: impl FnMut(&Reader<'_, S>, u64, FileRange) -> Result<(), FormatError>,
) -> Result<(), FormatError> {
    let width = u64::from(loader.image.bitness / 8);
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
            visit(reader, base + offset, record)?;
            bits &= bits - 1;
        }
    }
    Ok(())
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
