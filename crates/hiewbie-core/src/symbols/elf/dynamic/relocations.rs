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

#[derive(Clone, Copy)]
pub(super) struct Slot {
    pub(super) target: SlotTarget,
    pub(super) record: FileRange,
    pub(super) kind: &'static str,
}

#[derive(Clone, Copy)]
pub(super) enum SlotTarget {
    Checked(u64),
    Unbacked,
    Multiple,
    Shared,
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

mod load;
pub(crate) use load::{ElfReferenceLoad, ElfReferenceMetadata};

#[derive(Clone, Copy, Debug)]
struct Table {
    offset: u64,
    size: u64,
    width: usize,
}

fn tables<S: ByteSource>(
    loader: &Loader<'_>,
    reader: &Reader<'_, S>,
) -> Result<Vec<Table>, FormatError> {
    let mut tables: Vec<Table> = Vec::new();
    let mut remaining = MAX_RELOCATIONS as u64;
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
            if tables.iter().any(|other| {
                at < other.offset + other.size
                    && other.offset < at + size
                    && (width as usize != other.width
                        || !at.abs_diff(other.offset).is_multiple_of(width))
            }) {
                return Err(reader.invalid(
                    "ELF dynamic relocation tables overlap with incompatible entry boundaries",
                    at,
                ));
            }
            remaining = remaining
                .checked_sub(size / width)
                .ok_or(FormatError::Limit {
                    resource: "ELF dynamic relocation records",
                    limit: MAX_RELOCATIONS,
                })?;
            tables.push(Table {
                offset: at,
                size,
                width: width as usize,
            });
        }
    }
    Ok(tables)
}

pub(super) fn read<S: ByteSource>(
    loader: &Loader<'_>,
    reader: &mut Reader<'_, S>,
) -> Result<Vec<Relocation>, FormatError> {
    let mut records = Vec::new();
    let mut seen = BTreeSet::new();
    for table in tables(loader, reader)? {
        let bytes = reader.bytes(table.offset, table.size as usize)?;
        for (index, bytes) in bytes.chunks_exact(table.width).enumerate() {
            let at = table.offset + (index * table.width) as u64;
            if seen.insert(at) {
                records.push(relocation(loader, reader, at, bytes)?);
            }
        }
    }
    Ok(records)
}

fn relocation<S: ByteSource>(
    loader: &Loader<'_>,
    reader: &Reader<'_, S>,
    offset: u64,
    bytes: &[u8],
) -> Result<Relocation, FormatError> {
    let endian = loader.image.endian;
    let word = usize::from(loader.image.bitness / 8);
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
    Ok(Relocation {
        symbol,
        address,
        kind,
        record: reader.range(offset, bytes.len() as u64)?,
        addend: (bytes.len() == 3 * word)
            .then(|| VirtualAddress::new(value(&bytes[2 * word..], endian))),
    })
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

fn supports_branch_pointers(image: &crate::formats::Executable) -> bool {
    matches!(
        (image.machine, image.bitness, image.endian),
        (Machine::X86, 32, Endian::Little)
            | (Machine::X86_64, 32 | 64, Endian::Little)
            | (Machine::Arm, 32, _)
    )
}

const UNSUPPORTED_BRANCH_MACHINE: &str = "ELF branch pointer relocation machine";

pub(super) fn branch_pointers<S: ByteSource>(
    loader: &Loader<'_>,
    reader: &mut Reader<'_, S>,
) -> Result<ElfBranchPointers, FormatError> {
    if !supports_branch_pointers(loader.image) {
        return Err(FormatError::Unsupported(UNSUPPORTED_BRANCH_MACHINE));
    }
    if packed_aliases_other_table(loader) {
        return Err(reader.invalid("ELF packed relocations alias another table", 0));
    }
    let records = read(loader, reader)?;
    let remaining = MAX_RELOCATIONS - records.len();
    let mut branch = BranchWrites::default();
    for record in records {
        branch.add(loader.image, record);
    }
    if let Some(table) = packed_table(loader, reader)? {
        let mut packed = PackedDecoder::new(table, remaining)?;
        let bytes = reader.bytes(table.offset, table.size as usize)?;
        for (index, word) in bytes.chunks_exact(table.width).enumerate() {
            let at = table.offset + (index * table.width) as u64;
            for address in packed.decode(loader, reader, at, word)? {
                branch.packed(address, table.width as u64);
            }
        }
    }
    Ok(branch.finish())
}

#[derive(Debug, Default)]
struct BranchWrites {
    writes: Vec<BranchWrite>,
    unknown_start: Option<u64>,
}

impl BranchWrites {
    fn add(&mut self, image: &crate::formats::Executable, record: Relocation) {
        let machine = image.machine;
        let bits = image.bitness;
        match write_width(machine, bits, record.kind) {
            Some(0) => {}
            Some(size) => self.writes.push(BranchWrite {
                start: record.address,
                end: record.address.saturating_add(size),
                value: record.pointer_value(machine, bits),
            }),
            None => {
                self.unknown_start = Some(
                    self.unknown_start
                        .map_or(record.address, |first| first.min(record.address)),
                );
            }
        }
    }

    fn packed(&mut self, address: u64, width: u64) {
        self.writes.push(BranchWrite {
            start: address,
            end: address + width,
            value: RelocatedValue::Stored,
        });
    }

    fn finish(mut self) -> ElfBranchPointers {
        self.writes.sort_unstable_by_key(|write| write.start);
        let mut end_prefixes: Vec<(usize, u64)> = Vec::with_capacity(self.writes.len());
        for (index, write) in self.writes.iter().enumerate() {
            let prefix = match end_prefixes.last().copied() {
                Some((longest, second_end)) if self.writes[longest].end >= write.end => {
                    (longest, write.end.max(second_end))
                }
                Some((longest, _)) => (index, self.writes[longest].end),
                None => (index, 0),
            };
            end_prefixes.push(prefix);
        }
        ElfBranchPointers {
            writes: self.writes,
            end_prefixes,
            unknown_start: self.unknown_start,
        }
    }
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

#[derive(Debug)]
struct PointerSources {
    pointers: Vec<PointerRelocation>,
    blocking_writes: Vec<(u64, u64)>,
    incomplete: bool,
}

impl PointerSources {
    fn new(image: &crate::formats::Executable) -> Self {
        Self {
            pointers: image.pointer_relocations.clone(),
            blocking_writes: Vec::new(),
            incomplete: false,
        }
    }

    fn add_record<S: ByteSource>(
        &mut self,
        loader: &Loader<'_>,
        reader: &Reader<'_, S>,
        record: Relocation,
    ) -> Result<(), FormatError> {
        let machine = loader.image.machine;
        let bits = loader.image.bitness;
        let width = u64::from(bits / 8);
        let Some(size) = write_width(machine, bits, record.kind) else {
            // An unknown write can affect any slot ending after its address.
            self.blocking_writes.push((record.address, u64::MAX));
            self.incomplete = true;
            return Ok(());
        };
        let eligible_alignment = !matches!(machine, Machine::Arm | Machine::Aarch64)
            || record.address.is_multiple_of(width);
        let value = record.pointer_value(machine, bits);
        if eligible_alignment && size == width && value != RelocatedValue::RuntimeDependent {
            self.add(loader, reader, record.address, width, record.record, value)?;
        } else if size != 0 {
            self.block(record.address, size);
        }
        Ok(())
    }

    fn add<S: ByteSource>(
        &mut self,
        loader: &Loader<'_>,
        reader: &Reader<'_, S>,
        address: u64,
        width: u64,
        record: FileRange,
        value: RelocatedValue,
    ) -> Result<(), FormatError> {
        let at = match loader.mapped(reader, address, width) {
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

    fn finish(
        mut self,
        loader: &Loader<'_>,
    ) -> Result<(Vec<PointerRelocation>, bool), FormatError> {
        self.incomplete |= crate::formats::finalize_pointer_relocations(&mut self.pointers);
        if !self.blocking_writes.is_empty() {
            loader.charge_mappings(self.pointers.len())?;
            let writes = merged_spans(self.blocking_writes);
            let prior = self.pointers.len();
            self.pointers.retain(|entry| {
                let Ok(start) = loader.image.file_to_va(entry.source.offset) else {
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

fn packed_table<S: ByteSource>(
    loader: &Loader<'_>,
    reader: &Reader<'_, S>,
) -> Result<Option<Table>, FormatError> {
    let width = u64::from(loader.image.bitness / 8);
    let (address, size) = match (
        loader.get(DT_RELR),
        loader.get(DT_RELRSZ),
        loader.get(DT_RELRENT),
    ) {
        (None, None, None) => return Ok(None),
        (Some(address), Some(size), Some(entry))
            if entry == width && size.is_multiple_of(width) =>
        {
            (address, size)
        }
        _ => return Err(reader.invalid("invalid ELF dynamic RELR table geometry", 0)),
    };
    if size == 0 {
        return Ok(None);
    }
    if size / width > MAX_RELOCATIONS as u64 {
        return Err(packed_limit());
    }
    Ok(Some(Table {
        offset: loader.table_at(reader, address, size)?,
        size,
        width: width as usize,
    }))
}

fn packed_limit() -> FormatError {
    FormatError::Limit {
        resource: "ELF dynamic pointer relocation records",
        limit: MAX_RELOCATIONS,
    }
}

#[derive(Debug)]
struct PackedDecoder {
    next: Option<u64>,
    remaining: usize,
}

impl PackedDecoder {
    fn new(table: Table, remaining: usize) -> Result<Self, FormatError> {
        if table.size / table.width as u64 > remaining as u64 {
            return Err(packed_limit());
        }
        Ok(Self {
            next: None,
            remaining,
        })
    }

    fn decode<S: ByteSource>(
        &mut self,
        loader: &Loader<'_>,
        reader: &Reader<'_, S>,
        at: u64,
        bytes: &[u8],
    ) -> Result<impl Iterator<Item = u64> + use<S>, FormatError> {
        let width = bytes.len() as u64;
        let word = value(bytes, loader.image.endian);
        let (base, mut bits, advance) = if word & 1 == 0 {
            (word, 1, width)
        } else {
            let base = self
                .next
                .ok_or_else(|| reader.invalid("ELF dynamic RELR bitmap has no base", at))?;
            (base, word >> 1, (width * 8 - 1) * width)
        };
        let overflow = || reader.invalid("ELF dynamic RELR offset overflows", at);
        let span_end = base.checked_add(advance).ok_or_else(overflow)?;
        if width == 4 && span_end > (1_u64 << 32) {
            return Err(overflow());
        }
        self.next = Some(span_end);
        self.remaining = self
            .remaining
            .checked_sub(bits.count_ones() as usize)
            .ok_or_else(packed_limit)?;
        Ok(std::iter::from_fn(move || {
            if bits == 0 {
                return None;
            }
            let address = base + u64::from(bits.trailing_zeros()) * width;
            bits &= bits - 1;
            Some(address)
        }))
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
    let mut claims = BTreeMap::new();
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
        let target = if address.is_multiple_of(word) {
            match loader.mapped(reader, address, word) {
                Ok(_) => {
                    let owner = claims.entry(address).or_insert(Some(symbol));
                    if *owner != Some(symbol) {
                        *owner = None;
                    }
                    SlotTarget::Checked(address)
                }
                Err(error @ FormatError::Limit { .. }) => return Err(error),
                Err(_) => SlotTarget::Unbacked,
            }
        } else {
            SlotTarget::Unbacked
        };
        let candidate = Slot {
            target,
            record,
            kind,
        };
        let slot = slots.entry(symbol).or_insert(candidate);
        match (slot.target, target) {
            (SlotTarget::Unbacked, SlotTarget::Checked(_)) => *slot = candidate,
            (SlotTarget::Checked(first), SlotTarget::Checked(second)) if first != second => {
                slot.target = SlotTarget::Multiple;
            }
            _ => {}
        }
    }
    for slot in slots.values_mut() {
        if let SlotTarget::Checked(address) = slot.target
            && claims.get(&address) == Some(&None)
        {
            slot.target = SlotTarget::Shared;
        }
    }
    Ok(slots)
}

fn slot_kind(machine: Machine, width: u64, kind: u32) -> Option<&'static str> {
    match (machine, width, kind) {
        (Machine::X86, 4, 6)
        | (Machine::X86_64, 8, 6)
        | (Machine::Arm, 4, 21)
        | (Machine::Aarch64, 4, 181)
        | (Machine::Aarch64, 8, 1025) => Some("GLOB_DAT"),
        (Machine::X86, 4, 7)
        | (Machine::X86_64, 8, 7)
        | (Machine::Arm, 4, 22)
        | (Machine::Aarch64, 4, 182)
        | (Machine::Aarch64, 8, 1026)
        | (Machine::Other(243), 4 | 8, 5) => Some("JUMP_SLOT"),
        _ => None,
    }
}
