//! The tolerant reading of an NE header that strict parsing refused (UX
//! register HDR-05, #1037).

use super::super::{
    BinaryFormat, DosStub, Endian, Executable, FormatError, HeaderInspection, MAX_FORMAT_ENTRIES,
    Machine, Reader, image,
};
use super::{
    ALIGNED_HEADER_SIZE, EARLY_HEADER_SIZE, HEADER_SIZE, MAX_SECTOR_SHIFT, SEGMENT_ITERATED,
    SEGMENT_SIZE, segment_len,
};
use crate::{ByteSource, FileOffset};

/// The header words, double words and bytes that the NE window shows, at
/// their offsets from the `NE` signature.
const FIELDS: [(&str, u64, usize); 28] = [
    ("LinkerMajor", 0x02, 1),
    ("LinkerMinor", 0x03, 1),
    ("EntryTableOffset", 0x04, 2),
    ("EntryTableSize", 0x06, 2),
    ("Checksum", 0x08, 4),
    ("Flags", 0x0c, 2),
    ("AutomaticDataSegment", 0x0e, 2),
    ("InitialHeap", 0x10, 2),
    ("InitialStackSize", 0x12, 2),
    ("InitialIP", 0x14, 2),
    ("InitialCS", 0x16, 2),
    ("InitialSP", 0x18, 2),
    ("InitialSS", 0x1a, 2),
    ("SegmentCount", 0x1c, 2),
    ("ModuleCount", 0x1e, 2),
    ("NonresidentNameSize", 0x20, 2),
    ("SegmentTableOffset", 0x22, 2),
    ("ResourceTableOffset", 0x24, 2),
    ("ResidentNameOffset", 0x26, 2),
    ("ModuleReferenceOffset", 0x28, 2),
    ("ImportedNameOffset", 0x2a, 2),
    ("NonresidentNameOffset", 0x2c, 4),
    ("MovableEntryCount", 0x30, 2),
    ("SectorShift", 0x32, 2),
    ("ResourceCount", 0x34, 2),
    ("TargetOS", 0x36, 1),
    ("AdditionalFlags", 0x37, 1),
    ("ExpectedVersion", 0x3e, 2),
];

/// A segment descriptor's words.
const SEGMENT_FIELDS: [(&str, u64, usize); 4] = [
    ("Sector", 0, 2),
    ("Length", 2, 2),
    ("Flags", 4, 2),
    ("MinimumAllocation", 6, 2),
];

/// Read the NE header at `offset` and its segment table as the file stores
/// them, after strict parsing refused the image with `problem` (UX register
/// HDR-05). Each stored value is checked on its own; a byte past the end of
/// the file stays unknown.
pub(in crate::formats) fn inspect<S: ByteSource>(
    reader: &mut Reader<'_, S>,
    generation: u64,
    offset: u64,
    problem: &str,
) -> Result<Executable, FormatError> {
    let stored = reader.slice.len;
    let mut inspection = HeaderInspection::new(problem);
    let pointer = reader.stored(0x3c, 4)?;
    inspection.add_in(
        "DOS.",
        0x3c,
        &pointer,
        &[("e_lfanew", 0, 4)],
        Endian::Little,
    );
    let bytes = reader.stored(offset, HEADER_SIZE)?;
    let byte = |at: usize| bytes.get(at).copied().flatten();
    let word = |at: usize| Some(u16::from_le_bytes([byte(at)?, byte(at + 1)?]));
    let count = word(0x1c);
    let table_offset = word(0x22).map(usize::from);
    // Early linkers put the segment table right after a short header, as in
    // strict parsing; a header whose words are missing is read in full.
    let header_size = match (byte(2), table_offset, count) {
        (Some(1..=3), Some(EARLY_HEADER_SIZE..ALIGNED_HEADER_SIZE), Some(1..)) => EARLY_HEADER_SIZE,
        (Some(1..=4), Some(ALIGNED_HEADER_SIZE..HEADER_SIZE), Some(1..)) => ALIGNED_HEADER_SIZE,
        _ => HEADER_SIZE,
    };
    let fields: Vec<_> = FIELDS
        .into_iter()
        .filter(|&(_, at, len)| at as usize + len <= header_size)
        .collect();
    inspection.add_in("NE.", offset, &bytes, &fields, Endian::Little);
    let shift = match inspection.valid("NE.SectorShift") {
        Some(0) => Some(9),
        Some(shift) if shift <= u64::from(MAX_SECTOR_SHIFT) => Some(shift),
        Some(_) => {
            inspection.reject("NE.SectorShift", "overflows a file offset");
            None
        }
        // A short header has no shift word; HIEW reads the default.
        None if header_size < ALIGNED_HEADER_SIZE => Some(9),
        None => None,
    };
    let table = segment_table(&mut inspection, offset, header_size, stored);
    let metadata_end = table.map_or(offset + header_size as u64, |(start, count)| {
        start + count * SEGMENT_SIZE as u64
    });
    if let Some((start, count)) = table {
        let segments = Segments {
            shift,
            metadata_end,
            stored,
        };
        segments.read(reader, &mut inspection, start, count)?;
    }
    inspection.entry_problem = entry(&mut inspection, shift, stored);
    let mut result = image(
        reader,
        generation,
        BinaryFormat::Ne,
        Machine::X86,
        Endian::Little,
        16,
    );
    // OldHdr reads the DOS stub, which the dispatch found stored.
    let stub = reader.read::<28>(0)?;
    let newer = reader.range(offset, 2)?.offset;
    result.dos_stub = Some(DosStub::new(&stub, reader.slice.offset, newer));
    result.inspection = Some(Box::new(inspection));
    Ok(result)
}

/// Where the segment table starts and how many descriptors to read, after
/// checking the count and the table offset.
fn segment_table(
    inspection: &mut HeaderInspection,
    offset: u64,
    header_size: usize,
    stored: u64,
) -> Option<(u64, u64)> {
    let count = inspection.valid("NE.SegmentCount")?;
    if count == 0 {
        return None;
    }
    if count > MAX_FORMAT_ENTRIES as u64 {
        inspection.reject("NE.SegmentCount", "exceeds the segment limit");
    }
    let relative = inspection.valid("NE.SegmentTableOffset")?;
    if relative < header_size as u64 {
        inspection.reject("NE.SegmentTableOffset", "starts inside the header");
        return None;
    }
    let start = offset + relative;
    if start + count * SEGMENT_SIZE as u64 > stored {
        inspection.reject(
            "NE.SegmentCount",
            "the segment table ends past the end of the file",
        );
    }
    Some((start, count.min(MAX_FORMAT_ENTRIES as u64)))
}

/// What the segment descriptors are checked against.
struct Segments {
    shift: Option<u64>,
    metadata_end: u64,
    stored: u64,
}

impl Segments {
    /// Read `count` descriptors from `start` and check where each one's data
    /// lies in the file.
    fn read<S: ByteSource>(
        &self,
        reader: &mut Reader<'_, S>,
        inspection: &mut HeaderInspection,
        start: u64,
        count: u64,
    ) -> Result<(), FormatError> {
        let mut extents = Vec::new();
        for index in 0..count {
            let at = start + index * SEGMENT_SIZE as u64;
            let prefix = format!("Segment[{index}].");
            let bytes = reader.stored(at, SEGMENT_SIZE)?;
            inspection.add_in(&prefix, at, &bytes, &SEGMENT_FIELDS, Endian::Little);
            let name = |field: &str| format!("{prefix}{field}");
            let (Some(shift), Some(sector)) = (self.shift, inspection.valid(&name("Sector")))
            else {
                continue;
            };
            if sector == 0 {
                continue;
            }
            let file_start = sector << shift;
            if file_start < self.metadata_end {
                inspection.reject(
                    &name("Sector"),
                    "the segment starts inside the header or segment table",
                );
                continue;
            }
            let (Some(length), Some(flags)) = (
                inspection.valid(&name("Length")),
                inspection.valid(&name("Flags")),
            ) else {
                continue;
            };
            // The shift is at most 48 and the sector a word, so neither
            // the start nor the end overflows.
            let end = file_start + segment_len(length as u16);
            if end <= self.stored {
                extents.push((file_start, end, index));
            } else if flags & u64::from(SEGMENT_ITERATED) == 0 {
                // Strict parsing reads an iterated stream past the end as
                // unsupported data, and refuses a plain segment.
                inspection.reject(&name("Length"), "the segment ends past the end of the file");
            }
        }
        // Strict parsing refuses segments whose stored bytes overlap; each
        // one that starts inside an earlier one is marked.
        extents.sort_unstable();
        let mut furthest = 0;
        for (start, end, index) in extents {
            if start < furthest {
                inspection.reject(
                    &format!("Segment[{index}].Sector"),
                    "the segment overlaps the one before it in the file",
                );
            }
            furthest = furthest.max(end);
        }
        Ok(())
    }
}

/// The entry point that CS:IP names, in the stored bytes of its segment.
fn entry(
    inspection: &mut HeaderInspection,
    shift: Option<u64>,
    stored: u64,
) -> Option<&'static str> {
    let (Some(segment), Some(ip)) = (
        inspection.valid("NE.InitialCS"),
        inspection.valid("NE.InitialIP"),
    ) else {
        return Some("The CS:IP setting is not stored");
    };
    if segment == 0 {
        return Some("The image declares no entry point");
    }
    let name = |field: &str| format!("Segment[{}].{field}", segment - 1);
    if inspection.field(&name("Sector")).is_none() {
        return Some("CS names no segment that the table stores");
    }
    let (Some(shift), Some(sector), Some(length), Some(flags)) = (
        shift,
        inspection.valid(&name("Sector")),
        inspection.valid(&name("Length")),
        inspection.valid(&name("Flags")),
    ) else {
        return Some("The segment that holds the entry is not stored or not valid");
    };
    if sector == 0 {
        return Some("The segment that holds the entry has no file data");
    }
    if flags & u64::from(SEGMENT_ITERATED) != 0 {
        return Some("An entry in an iterated segment needs the checked image");
    }
    let file = (sector << shift) + ip;
    if ip >= segment_len(length as u16) || file >= stored {
        return Some("The entry is past the stored bytes of its segment");
    }
    inspection.entry = Some(FileOffset::new(file));
    None
}
