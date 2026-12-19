//! On-disk New Executable header and load mappings.

use std::fmt;

use super::compressed::{CompressedSection, Compression, LogicalLocation, LogicalOffset};
use super::{
    BinaryFormat, Endian, Executable, FileRange, FormatError, Machine, PointerRelocation, Reader,
    Region, RelocatedValue, StructureKind, StructureRecord, StructureStatus, VirtualAddress, image,
    u16_at, u32_at,
};
use crate::{ByteSource, FileOffset};

mod inspect;
pub(super) mod iterated;
mod tables;

pub(super) use inspect::inspect;

const HEADER_SIZE: usize = 64;
const EARLY_HEADER_SIZE: usize = 0x30;
const ALIGNED_HEADER_SIZE: usize = 0x34;
const SEGMENT_SIZE: usize = 8;
const MAX_SECTOR_SHIFT: u16 = (u64::BITS - u16::BITS) as u16;
const SEGMENT_DATA: u16 = 0x0001;
const SEGMENT_ITERATED: u16 = 0x0008;
const SEGMENT_READ_ONLY: u16 = 0x0080;
const SEGMENT_RELOCATIONS: u16 = 0x0100;
const SEGMENT_32_BIT: u16 = 0x2000;

// The widest NE relocation source is a 16:32 far pointer.
const MAX_FIXUP_BYTES: u64 = 6;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) struct NeFixupSite {
    source: FileRange,
    record: FileRange,
    target: Option<NeFixupTarget>,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum NeFixupTarget {
    Far(FileOffset),
    Offset(FileOffset),
    ImportOrdinal { module: u16, ordinal: u16 },
}

impl Executable {
    pub(crate) fn ne_code_segment(&self, segment: u16) -> bool {
        self.ne_segment(segment).is_some_and(|descriptor| {
            descriptor.flags & (SEGMENT_DATA | SEGMENT_32_BIT | SEGMENT_ITERATED) == 0
        })
    }

    fn ne_segment(&self, segment: u16) -> Option<&NeSegment> {
        self.ne_segments.get(usize::from(segment.checked_sub(1)?))
    }

    fn ne_fixup_writes(
        &self,
        segment: u16,
        range: FileRange,
    ) -> Option<impl Iterator<Item = &NeFixupSite>> {
        let sites: &[NeFixupSite] = if self.ne_segment(segment)?.flags & SEGMENT_RELOCATIONS == 0 {
            &[]
        } else {
            self.ne_fixup_sites.get(&segment)?
        };
        let end = range.end().ok()?;
        let earliest = range.offset.get().saturating_sub(MAX_FIXUP_BYTES - 1);
        let start = sites.partition_point(|site| site.source.offset.get() < earliest);
        Some(
            sites[start..]
                .iter()
                .take_while(move |site| site.source.offset < end)
                .filter(move |site| site.source.end().is_ok_and(|end| end > range.offset)),
        )
    }

    pub(crate) fn ne_near_target(
        &self,
        target: NeAddress,
        instruction: FileRange,
    ) -> Option<VirtualAddress> {
        if self
            .ne_fixup_writes(target.segment, instruction)?
            .next()
            .is_some()
        {
            return None;
        }
        self.ne_code_target(target)
    }

    pub(crate) fn ne_code_target(&self, target: NeAddress) -> Option<VirtualAddress> {
        let address = target.packed();
        let backing = self.va_to_file(address).ok()?;
        (self.ne_code_segment(target.segment) && self.file_to_va(backing) == Ok(address))
            .then_some(address)
    }

    pub(crate) fn ne_immediate_far_target(
        &self,
        segment: u16,
        start: FileOffset,
        length: usize,
        segment_byte: usize,
        width: usize,
    ) -> Option<VirtualAddress> {
        let write = self.ne_immediate_far_fixup(segment, start, length, segment_byte, width)?;
        self.ne_far_fixup_target(write)
    }

    pub(crate) fn ne_immediate_far_ordinal(
        &self,
        segment: u16,
        start: FileOffset,
        length: usize,
        segment_byte: usize,
        width: usize,
    ) -> Option<(&str, u16)> {
        let write = self.ne_immediate_far_fixup(segment, start, length, segment_byte, width)?;
        let NeFixupTarget::ImportOrdinal { module, ordinal } = write.target? else {
            return None;
        };
        let module = self.ne_modules().get(usize::from(module.checked_sub(1)?))?;
        Some((module.as_str(), ordinal))
    }

    fn ne_immediate_far_fixup(
        &self,
        segment: u16,
        start: FileOffset,
        length: usize,
        segment_byte: usize,
        width: usize,
    ) -> Option<&NeFixupSite> {
        if !matches!(width, 2 | 4) || segment_byte.checked_add(2)? != length {
            return None;
        }
        let pointer = segment_byte.checked_sub(width)?;
        self.ne_unique_far_fixup(
            segment,
            FileRange {
                offset: start,
                len: length as u64,
            },
            FileRange {
                offset: FileOffset::new(start.get().checked_add(pointer as u64)?),
                len: (width + 2) as u64,
            },
        )
    }

    pub(crate) fn ne_cs_slot(
        &self,
        segment: u16,
        instruction: FileRange,
        offset: u64,
        width: usize,
    ) -> Result<(NeAddress, FileRange), &'static str> {
        if !self.ne_code_segment(segment) {
            return Err("NE branch pointer requires a backed 16-bit code segment");
        }
        if !matches!(width, 2 | 4 | 6) {
            return Err("NE branch pointer has an unsupported width");
        }
        let mut writes = self
            .ne_fixup_writes(segment, instruction)
            .ok_or("NE branch pointer instruction has incomplete fixup metadata")?;
        if writes.next().is_some() {
            return Err("NE branch pointer instruction is changed by a loader fixup");
        }
        if offset
            .checked_add(width as u64)
            .is_none_or(|end| end > 0x10000)
        {
            return Err("NE branch pointer exceeds the code segment");
        }
        let address = NeAddress {
            segment,
            offset: offset as u16,
        };
        let slot = address.packed();
        let backing_problem = "NE branch pointer has no complete unambiguous file backing";
        let start = self.va_to_file(slot).map_err(|_| backing_problem)?;
        for index in 0..width {
            let byte = start
                .get()
                .checked_add(index as u64)
                .ok_or(backing_problem)?;
            let expected = NeAddress {
                offset: address.offset + index as u16,
                ..address
            };
            if self.ne_backed_address(FileOffset::new(byte)) != Some(expected) {
                return Err(backing_problem);
            }
        }
        let range = FileRange {
            offset: start,
            len: width as u64,
        };
        Ok((address, range))
    }

    pub(crate) fn ne_near_slot_fixup(
        &self,
        segment: u16,
        slot: FileRange,
    ) -> Result<Option<NeAddress>, &'static str> {
        let unresolved = "NE near pointer has no unique same-segment offset fixup";
        let mut writes = self.ne_fixup_writes(segment, slot).ok_or(unresolved)?;
        let Some(write) = writes.next() else {
            return Ok(None);
        };
        if write.source != slot || writes.next().is_some() {
            return Err(unresolved);
        }
        let Some(NeFixupTarget::Offset(target)) = write.target else {
            return Err(unresolved);
        };
        self.ne_backed_address(target)
            .filter(|target| target.segment == segment)
            .map(Some)
            .ok_or(unresolved)
    }

    pub(crate) fn ne_internal_far_target(
        &self,
        segment: u16,
        instruction: FileRange,
        operand: FileRange,
    ) -> Option<VirtualAddress> {
        let write = self.ne_unique_far_fixup(segment, instruction, operand)?;
        self.ne_far_fixup_target(write)
    }

    fn ne_unique_far_fixup(
        &self,
        segment: u16,
        instruction: FileRange,
        operand: FileRange,
    ) -> Option<&NeFixupSite> {
        if !self.ne_code_segment(segment) {
            return None;
        }
        let mut writes = self.ne_fixup_writes(segment, instruction)?;
        let write = writes.next()?;
        (write.source == operand && writes.next().is_none()).then_some(write)
    }

    fn ne_far_fixup_target(&self, write: &NeFixupSite) -> Option<VirtualAddress> {
        let NeFixupTarget::Far(target) = write.target? else {
            return None;
        };
        self.ne_code_target(self.ne_backed_address(target)?)
    }

    fn ne_backed_address(&self, offset: FileOffset) -> Option<NeAddress> {
        let address = self.file_to_va(offset).ok()?;
        (self.va_to_file(address) == Ok(offset))
            .then(|| NeAddress::from_packed(address))
            .flatten()
    }

    pub(crate) fn ne_reference_relocations(&self) -> (Vec<PointerRelocation>, bool) {
        let mut relocations = Vec::new();
        let mut incomplete = false;
        for (&segment, sites) in &self.ne_fixup_sites {
            let mut previous_end = FileOffset::new(0);
            for (index, site) in sites.iter().enumerate() {
                let Ok(end) = site.source.end() else {
                    incomplete = true;
                    continue;
                };
                let overlaps = site.source.offset < previous_end
                    || sites
                        .get(index + 1)
                        .is_some_and(|next| next.source.offset < end);
                previous_end = previous_end.max(end);
                if overlaps {
                    incomplete = true;
                    continue;
                }
                let Some(fixup) = site.target else {
                    continue;
                };
                let target = match fixup {
                    NeFixupTarget::Far(target) | NeFixupTarget::Offset(target) => target,
                    NeFixupTarget::ImportOrdinal { .. } => continue,
                };
                if (site.source.offset.get()..end.get()).any(|byte| {
                    self.ne_backed_address(FileOffset::new(byte))
                        .is_none_or(|address| address.segment != segment)
                }) {
                    incomplete = true;
                    continue;
                }
                let Some(address) = self.ne_backed_address(target) else {
                    incomplete = true;
                    continue;
                };
                if matches!(fixup, NeFixupTarget::Offset(_)) && address.segment != segment {
                    continue;
                }
                relocations.push(PointerRelocation {
                    source: site.source,
                    record: site.record,
                    value: RelocatedValue::Preferred(address.packed()),
                });
            }
        }
        (relocations, incomplete)
    }
}

/// An NE segment-table ordinal and a byte offset within the segment.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct NeAddress {
    pub segment: u16,
    pub offset: u16,
}

impl NeAddress {
    /// Encode the logical NE address for the shared mapping and navigation APIs.
    #[must_use]
    pub const fn packed(self) -> VirtualAddress {
        VirtualAddress::new(((self.segment as u64) << 16) | self.offset as u64)
    }

    #[must_use]
    pub fn from_packed(address: VirtualAddress) -> Option<Self> {
        let packed = u32::try_from(address.get()).ok()?;
        let segment = (packed >> 16) as u16;
        (segment != 0).then_some(Self {
            segment,
            offset: packed as u16,
        })
    }
}

impl fmt::Display for NeAddress {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{:04X}:{:04X}", self.segment, self.offset)
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct NeHeader {
    pub header: FileRange,
    pub segment_table: Option<FileRange>,
    pub entry: Option<NeAddress>,
    pub stack: Option<NeAddress>,
    pub target_os: Option<u8>,
    pub self_loader: Option<NeSelfLoader>,
}

/// Stored words and checked chained callback targets in a Win16 A0 loader.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct NeSelfLoader {
    pub words: [u16; 20],
    pub startup: Option<crate::FileOffset>,
    pub reload: Option<crate::FileOffset>,
    pub exit: Option<crate::FileOffset>,
}

/// A named entry with the selected image's checked structure record.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct NeExport {
    pub name: String,
    pub ordinal: u16,
    pub resident: bool,
    pub record_index: usize,
}

/// Encoded words in a segment descriptor. The corresponding region describes
/// the validated physical backing and virtual allocation.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct NeSegment {
    pub sector: u16,
    pub image_len: u16,
    pub flags: u16,
    pub minimum_allocation: u16,
    stored: Option<FileRange>,
}

impl NeSegment {
    /// Size encoded by the length word, before checking physical backing.
    #[must_use]
    pub fn declared_len(self) -> u64 {
        segment_len(self.image_len)
    }

    /// The complete on-disk segment data, including an iterated stream.
    #[must_use]
    pub const fn stored(self) -> Option<FileRange> {
        self.stored
    }

    pub const fn is_iterated(self) -> bool {
        self.sector != 0 && self.flags & SEGMENT_ITERATED != 0
    }
}

pub(super) fn parse<S: ByteSource>(
    reader: &mut Reader<'_, S>,
    generation: u64,
    offset: u64,
) -> Result<Executable, FormatError> {
    let mut bytes = [0; HEADER_SIZE];
    reader.read_into(offset, &mut bytes[..EARLY_HEADER_SIZE])?;
    let count = usize::from(u16_at(&bytes, 0x1c, Endian::Little));
    let table_offset = usize::from(u16_at(&bytes, 0x22, Endian::Little));
    // Early linkers can put the segment table directly after the short
    // header. Padding must not become an optional header field.
    let header_size = match (bytes[2], table_offset) {
        (1..=3, EARLY_HEADER_SIZE..ALIGNED_HEADER_SIZE) if count != 0 => EARLY_HEADER_SIZE,
        (1..=4, ALIGNED_HEADER_SIZE..HEADER_SIZE) if count != 0 => ALIGNED_HEADER_SIZE,
        _ => HEADER_SIZE,
    };
    if header_size > EARLY_HEADER_SIZE {
        reader.read_into(
            offset + EARLY_HEADER_SIZE as u64,
            &mut bytes[EARLY_HEADER_SIZE..header_size],
        )?;
    }
    let bytes = &bytes[..header_size];
    let word = |at| u16_at(bytes, at, Endian::Little);
    let table = offset + table_offset as u64;
    let recorded_shift = if header_size >= ALIGNED_HEADER_SIZE {
        word(0x32)
    } else {
        0
    };
    let shift = match recorded_shift {
        0 => 9,
        shift @ 1..=MAX_SECTOR_SHIFT => shift,
        _ => {
            return Err(reader.invalid(
                "NE sector alignment shift overflows a file offset",
                offset + 0x32,
            ));
        }
    };
    let segment_table = if count == 0 {
        None
    } else {
        if table_offset < header_size {
            return Err(reader.invalid("NE segment table starts inside the header", table));
        }
        reader.table(table, count, SEGMENT_SIZE as u64)?;
        Some(reader.range(table, (count * SEGMENT_SIZE) as u64)?)
    };
    let entry = address(word(0x16), word(0x14));
    let stack = address(word(0x1a), word(0x18));
    let mut result = image(
        reader,
        generation,
        BinaryFormat::Ne,
        Machine::X86,
        Endian::Little,
        16,
    );
    let header = reader.range(offset, header_size as u64)?;
    result.file_inventory.claim_independent(Ok(header));
    if let Some(table) = segment_table {
        result.file_inventory.claim_independent(Ok(table));
    }
    result.ne = Some(NeHeader {
        header,
        segment_table,
        entry,
        stack,
        target_os: bytes.get(0x36).copied(),
        self_loader: None,
    });
    result.entry = entry.map(NeAddress::packed);

    reader.field(&mut result, "DOS.e_lfanew", offset, 0x3c, 4)?;
    for (at, name) in [
        (0x04, "EntryTableOffset"),
        (0x06, "EntryTableSize"),
        (0x0c, "Flags"),
        (0x0e, "AutomaticDataSegment"),
        (0x10, "InitialHeap"),
        (0x12, "InitialStackSize"),
        (0x14, "InitialIP"),
        (0x16, "InitialCS"),
        (0x18, "InitialSP"),
        (0x1a, "InitialSS"),
        (0x1c, "SegmentCount"),
        (0x1e, "ModuleCount"),
        (0x20, "NonresidentNameSize"),
        (0x22, "SegmentTableOffset"),
        (0x24, "ResourceTableOffset"),
        (0x26, "ResidentNameOffset"),
        (0x28, "ModuleReferenceOffset"),
        (0x2a, "ImportedNameOffset"),
        (0x30, "MovableEntryCount"),
        (0x32, "SectorShift"),
    ] {
        if at >= header_size {
            continue;
        }
        reader.field(
            &mut result,
            format!("NE.{name}"),
            u64::from(word(at)),
            offset + at as u64,
            2,
        )?;
    }
    if header_size == HEADER_SIZE {
        for (at, name) in [(0x34, "ResourceCount"), (0x3e, "ExpectedVersion")] {
            reader.field(
                &mut result,
                format!("NE.{name}"),
                u64::from(word(at)),
                offset + at as u64,
                2,
            )?;
        }
    }
    for (at, name) in [(0x08, "Checksum"), (0x2c, "NonresidentNameOffset")] {
        let value = u32_at(bytes, at, Endian::Little);
        reader.field(
            &mut result,
            format!("NE.{name}"),
            u64::from(value),
            offset + at as u64,
            4,
        )?;
    }
    for (at, name) in [
        (0x02, "LinkerMajor"),
        (0x03, "LinkerMinor"),
        (0x36, "TargetOS"),
        (0x37, "AdditionalFlags"),
    ] {
        if let Some(&value) = bytes.get(at) {
            reader.field(
                &mut result,
                format!("NE.{name}"),
                u64::from(value),
                offset + at as u64,
                1,
            )?;
        }
    }

    let metadata_end = segment_table.map_or(offset + header_size as u64, |range| table + range.len);
    result.ne_segments.reserve_exact(count);
    for index in 0..count {
        let at = table + (index * SEGMENT_SIZE) as u64;
        parse_segment(
            reader,
            &mut result,
            at,
            index as u16 + 1,
            shift,
            metadata_end,
        )?;
    }
    let mut ranges = result
        .ne_segments
        .iter()
        .filter_map(|segment| segment.stored())
        .collect::<Vec<_>>();
    ranges.sort_unstable_by_key(|range| range.offset);
    for pair in ranges.windows(2) {
        if pair[0].offset.get() + pair[0].len > pair[1].offset.get() {
            return Err(reader.invalid("NE file-backed segments overlap", pair[1].offset.get()));
        }
    }
    tables::inspect(reader, &mut result, bytes, offset, metadata_end)?;
    Ok(result)
}

fn parse_segment<S: ByteSource>(
    reader: &mut Reader<'_, S>,
    result: &mut Executable,
    at: u64,
    ordinal: u16,
    shift: u16,
    metadata_end: u64,
) -> Result<(), FormatError> {
    let bytes = reader.read::<SEGMENT_SIZE>(at)?;
    let mut segment = NeSegment {
        sector: u16_at(&bytes, 0, Endian::Little),
        image_len: u16_at(&bytes, 2, Endian::Little),
        flags: u16_at(&bytes, 4, Endian::Little),
        minimum_allocation: u16_at(&bytes, 6, Endian::Little),
        stored: None,
    };
    let NeSegment { sector, flags, .. } = segment;
    let stored = segment.declared_len();
    let allocation = segment_len(segment.minimum_allocation);
    let executable = flags & SEGMENT_DATA == 0;
    let restricted = flags & SEGMENT_READ_ONLY != 0;
    let iterated = segment.is_iterated();
    let file_start = u64::from(sector) << shift;
    if sector != 0 && file_start < metadata_end {
        return Err(reader.invalid("NE segment starts inside the header or segment table", at));
    }
    let record = reader.range(at, SEGMENT_SIZE as u64)?;
    let mut target = None;
    let mut status = StructureStatus::Interpreted;
    let (file, memory_size, backing) = if sector == 0 {
        (
            reader.range(0, 0)?,
            allocation,
            "allocation only".to_owned(),
        )
    } else if iterated {
        let file = reader.range(file_start, 0)?;
        let decoded = reader.range(file_start, stored).and_then(|raw| {
            segment.stored = Some(raw);
            result.file_inventory.claim_independent(Ok(raw));
            let input = read_iterated(reader, raw)?;
            let len = iterated::walk(&input, stored.max(allocation) as usize, |_, _| {})
                .map_err(|message| reader.invalid(message, file_start))?;
            result.compressed_sections.push(CompressedSection {
                index: usize::from(ordinal),
                encoding: Compression::NeIterated,
                section_header: record,
                compression_header: record,
                payload: raw,
                decoded_len: len as u64,
                decoded_alignment: 1,
            });
            target = Some(raw);
            Ok(len)
        });
        let detail = match decoded {
            Ok(len) => format!("iterated data; raw stream and {len:X} logical bytes"),
            Err(error @ FormatError::Document(_)) => return Err(error),
            Err(error) => {
                result.file_inventory.incomplete = true;
                status = StructureStatus::Unsupported;
                format!("iterated data; {error}")
            }
        };
        (file, 0, detail)
    } else {
        let file = reader.range(file_start, stored)?;
        segment.stored = Some(file);
        target = Some(file);
        (file, stored.max(allocation), "file-backed".to_owned())
    };
    let name = format!("Segment {ordinal}");
    reader.region(
        result,
        Region {
            name: name.clone(),
            file,
            address: NeAddress {
                segment: ordinal,
                offset: 0,
            }
            .packed(),
            memory_size,
            readable: !executable || !restricted,
            writable: !executable && !restricted,
            executable,
            header: record,
        },
    )?;
    reader.record(result, StructureRecord {
        name,
        kind: StructureKind::Segment,
        record,
        target,
        status,
        detail: format!(
            "{}; {backing}; sector {sector:04X}, length {stored:X}, flags {flags:04X}, minimum allocation {allocation:X}",
            if executable { "code" } else { "data" },
        ),
    })?;
    result.ne_segments.push(segment);
    Ok(())
}

pub(super) fn read_iterated(
    reader: &mut Reader<'_, impl ByteSource>,
    stored: FileRange,
) -> Result<Vec<u8>, FormatError> {
    let start = stored.offset.get() - reader.slice.offset.get();
    let mut input = vec![0; stored.len as usize];
    let mut at = start;
    for chunk in input.chunks_mut(crate::MAX_READ_BYTES) {
        reader.read_into(at, chunk)?;
        at += chunk.len() as u64;
    }
    Ok(input)
}

fn logical_segment_address(
    image: &Executable,
    address: NeAddress,
    len: u64,
) -> Option<LogicalLocation> {
    let section = usize::from(address.segment);
    let index = image
        .compressed_sections
        .binary_search_by_key(&section, |source| source.index)
        .ok()?;
    let source = image.compressed_sections[index];
    let offset = u64::from(address.offset);
    (offset.checked_add(len)? <= source.decoded_len).then_some(LogicalLocation {
        section,
        offset: LogicalOffset::new(offset),
        len,
    })
}

fn address(segment: u16, offset: u16) -> Option<NeAddress> {
    (segment != 0).then_some(NeAddress { segment, offset })
}

fn segment_len(word: u16) -> u64 {
    if word == 0 { 0x10000 } else { u64::from(word) }
}
