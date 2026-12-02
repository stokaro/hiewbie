//! On-disk New Executable header and load mappings.

use std::fmt;

use super::{
    BinaryFormat, Endian, Executable, FileRange, FormatError, Machine, Reader, Region,
    StructureKind, StructureRecord, StructureStatus, VirtualAddress, image, u16_at, u32_at,
};
use crate::ByteSource;

mod tables;

const HEADER_SIZE: usize = 64;
const SEGMENT_SIZE: usize = 8;
const MAX_SECTOR_SHIFT: u16 = (u64::BITS - u16::BITS) as u16;
const SEGMENT_DATA: u16 = 0x0001;
const SEGMENT_ITERATED: u16 = 0x0008;
const SEGMENT_READ_ONLY: u16 = 0x0080;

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
}

impl NeSegment {
    /// Size encoded by the length word, before checking physical backing.
    #[must_use]
    pub fn declared_len(self) -> u64 {
        segment_len(self.image_len)
    }
}

pub(super) fn parse<S: ByteSource>(
    reader: &mut Reader<'_, S>,
    generation: u64,
    offset: u64,
) -> Result<Executable, FormatError> {
    let bytes = reader.read::<HEADER_SIZE>(offset)?;
    let word = |at| u16_at(&bytes, at, Endian::Little);
    let count = usize::from(word(0x1c));
    let table = offset + u64::from(word(0x22));
    let shift = match word(0x32) {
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
        if table < offset + HEADER_SIZE as u64 {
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
    result.ne = Some(NeHeader {
        header: reader.range(offset, HEADER_SIZE as u64)?,
        segment_table,
        entry,
        stack,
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
        (0x34, "ResourceCount"),
        (0x3e, "ExpectedVersion"),
    ] {
        reader.field(
            &mut result,
            format!("NE.{name}"),
            u64::from(word(at)),
            offset + at as u64,
            2,
        )?;
    }
    for (at, name) in [(0x08, "Checksum"), (0x2c, "NonresidentNameOffset")] {
        let value = u32_at(&bytes, at, Endian::Little);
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
        reader.field(
            &mut result,
            format!("NE.{name}"),
            u64::from(bytes[at]),
            offset + at as u64,
            1,
        )?;
    }

    let metadata_end = segment_table.map_or(offset + HEADER_SIZE as u64, |range| table + range.len);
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
        .regions
        .iter()
        .filter(|region| region.file.len != 0)
        .map(|region| region.file)
        .collect::<Vec<_>>();
    ranges.sort_unstable_by_key(|range| range.offset);
    for pair in ranges.windows(2) {
        if pair[0].offset.get() + pair[0].len > pair[1].offset.get() {
            return Err(reader.invalid("NE file-backed segments overlap", pair[1].offset.get()));
        }
    }
    tables::inspect(reader, &mut result, &bytes, offset, metadata_end)?;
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
    let segment = NeSegment {
        sector: u16_at(&bytes, 0, Endian::Little),
        image_len: u16_at(&bytes, 2, Endian::Little),
        flags: u16_at(&bytes, 4, Endian::Little),
        minimum_allocation: u16_at(&bytes, 6, Endian::Little),
    };
    let NeSegment { sector, flags, .. } = segment;
    let stored = segment.declared_len();
    let allocation = segment_len(segment.minimum_allocation);
    let executable = flags & SEGMENT_DATA == 0;
    let restricted = flags & SEGMENT_READ_ONLY != 0;
    let iterated = sector != 0 && flags & SEGMENT_ITERATED != 0;
    let file_start = u64::from(sector) << shift;
    if sector != 0 && file_start < metadata_end {
        return Err(reader.invalid("NE segment starts inside the header or segment table", at));
    }
    let (file, memory_size, backing) = if sector == 0 {
        (reader.range(0, 0)?, allocation, "allocation only")
    } else if iterated {
        reader.range(file_start, 1)?;
        (reader.range(file_start, 0)?, 0, "iterated data")
    } else {
        (
            reader.range(file_start, stored)?,
            stored.max(allocation),
            "file-backed",
        )
    };
    let record = reader.range(at, SEGMENT_SIZE as u64)?;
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
        target: (file.len != 0).then_some(file),
        status: if iterated { StructureStatus::Unsupported } else { StructureStatus::Interpreted },
        detail: format!(
            "{}; {backing}; sector {sector:04X}, length {stored:X}, flags {flags:04X}, minimum allocation {allocation:X}",
            if executable { "code" } else { "data" },
        ),
    })?;
    result.ne_segments.push(segment);
    Ok(())
}

fn address(segment: u16, offset: u16) -> Option<NeAddress> {
    (segment != 0).then_some(NeAddress { segment, offset })
}

fn segment_len(word: u16) -> u64 {
    if word == 0 { 0x10000 } else { u64::from(word) }
}
