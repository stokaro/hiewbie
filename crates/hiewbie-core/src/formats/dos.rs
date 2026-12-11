//! DOS load-module metadata. Addresses retain their pre-relocation meaning.

use std::fmt;

use super::{
    BinaryFormat, Endian, Executable, FileRange, FormatError, MAX_FORMAT_READ_BYTES,
    MAX_FORMAT_RECORDS, Machine, Reader, Region, StructureKind, StructureRecord, StructureStatus,
    VirtualAddress, image, u16_at, u32_at,
};
use crate::{ByteSource, FileOffset};

const HEADER_SIZE: u64 = 28;
const EXTENDED_HEADER_SIZE: u64 = 64;
const NEW_POINTER: u64 = 0x3c;
const RELOCATION_SIZE: usize = 4;
const COM_ORIGIN: u64 = 0x100;
const MAX_OVERLAYS: usize = 64;

/// Interpret headerless bytes at the conventional offset within one DOS segment.
/// The prefix and any stack are runtime memory. They have no file backing.
pub(crate) fn com_image(generation: u64, len: u64) -> Executable {
    let slice = FileRange {
        offset: FileOffset::new(0),
        len,
    };
    let mut image = Executable::new(
        generation,
        BinaryFormat::Com,
        Machine::X86,
        Endian::Little,
        16,
        slice,
    );
    image
        .notes
        .push("Explicit DOS COM interpretation at PSP-relative offset 0100h".into());
    let stored = len.min(0x10000 - COM_ORIGIN);
    if stored == 0 {
        return image;
    }
    let origin = VirtualAddress::new(COM_ORIGIN);
    image.entry = Some(origin);
    image.regions.push(Region {
        name: "DOS COM program".into(),
        file: FileRange {
            offset: slice.offset,
            len: stored,
        },
        address: origin,
        memory_size: stored,
        readable: true,
        writable: true,
        executable: true,
        header: FileRange {
            offset: slice.offset,
            len: 0,
        },
    });
    if stored < len {
        image.notes.push(format!(
            "Bytes from FO 0x{stored:X} exceed the 16-bit segment and are available as raw bytes"
        ));
    }
    image
}

/// An on-disk segment:offset pair relative to the unrelocated DOS load module.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct DosAddress {
    pub segment: u16,
    pub offset: u16,
}

impl DosAddress {
    #[must_use]
    pub const fn linear(self) -> VirtualAddress {
        VirtualAddress::new((self.segment as u64) * 16 + self.offset as u64)
    }
}

impl fmt::Display for DosAddress {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{:04X}:{:04X}", self.segment, self.offset)
    }
}

/// DOS image information independent of any runtime load segment or A20 state.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct DosHeader {
    pub load: FileRange,
    pub overlay: Option<FileRange>,
    pub entry: DosAddress,
    pub stack: DosAddress,
    pub relocation_count: u16,
    pub newer_header: Option<FileOffset>,
}

impl DosHeader {
    /// Translate the declared DOS entry within its checked, unrelocated load module.
    #[must_use]
    pub fn entry_file_offset(self) -> Option<FileOffset> {
        let relative = self.entry.linear().get();
        if relative >= self.load.len {
            return None;
        }
        self.load
            .offset
            .get()
            .checked_add(relative)
            .map(FileOffset::new)
    }
}

/// A contiguous, separately validated DOS header in the root image's overlay.
/// Its load range supports file navigation without changing the root mapping.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct DosOverlay {
    pub range: FileRange,
    pub header: DosHeader,
    pub(super) fields: std::ops::Range<usize>,
}

enum NewHeader {
    None,
    Invalid(u64),
    Pe(u64),
    Ne(u64),
    Le(u64),
    Lx(u64),
}

pub(super) fn parse<S: ByteSource>(
    reader: &mut Reader<'_, S>,
    generation: u64,
) -> Result<Executable, FormatError> {
    let bytes = reader.read::<28>(0)?;
    let word = |at| u16_at(&bytes, at, Endian::Little);
    let paragraphs = u64::from(word(8));
    let relocations = usize::from(word(6));
    let table = u64::from(word(24));
    let header_bytes = paragraphs * 16;
    let new_header = find_new_header(reader, header_bytes, table, relocations)?;
    let layout = dos_file_ranges(reader, 0, &bytes);
    // Keep room for the checked DOS relocation table if the newer parser
    // consumes the remaining read budget and then rejects the chain.
    let reserve = if matches!(
        new_header,
        NewHeader::Pe(_) | NewHeader::Ne(_) | NewHeader::Le(_) | NewHeader::Lx(_)
    ) && layout.is_ok()
    {
        (relocations.min(MAX_FORMAT_RECORDS) * RELOCATION_SIZE)
            .min(MAX_FORMAT_READ_BYTES.saturating_sub(reader.read_bytes))
    } else {
        0
    };
    reader.read_bytes += reserve;
    let interpreted = match new_header {
        NewHeader::Pe(offset) => Some((offset, 4, super::pe::parse(reader, generation, offset))),
        NewHeader::Ne(offset) => Some((offset, 2, super::ne::parse(reader, generation, offset))),
        NewHeader::Le(offset) => Some((
            offset,
            2,
            super::linear::parse(reader, generation, offset, super::linear::Layout::Le),
        )),
        NewHeader::Lx(offset) => Some((
            offset,
            2,
            super::linear::parse(reader, generation, offset, super::linear::Layout::Lx),
        )),
        _ => None,
    };
    reader.read_bytes -= reserve;
    if let Some((offset, width, parsed)) = interpreted {
        return match parsed {
            Ok(mut result) => {
                // Preserve the DOS stub separately from the active executable mapping.
                if matches!(
                    new_header,
                    NewHeader::Pe(_) | NewHeader::Ne(_) | NewHeader::Le(_) | NewHeader::Lx(_)
                ) {
                    if let Ok(layout) = layout {
                        // Older DOS tools can round the stub's size past the active header.
                        let stub_end =
                            layout.load.offset.get() - reader.slice.offset.get() + layout.load.len;
                        // PE headers already map the stub as load-backed bytes.
                        if !matches!(new_header, NewHeader::Pe(_)) {
                            result
                                .file_inventory
                                .claim_independent(reader.range(0, stub_end.min(offset)));
                        }
                        result.dos_stub = Some(DosHeader {
                            newer_header: Some(reader.range(offset, width)?.offset),
                            ..header(&bytes, &layout)
                        });
                        read_fields(reader, &mut result, &bytes)?;
                    } else if !matches!(new_header, NewHeader::Pe(_)) {
                        result.file_inventory.incomplete = true;
                    }
                }
                Ok(result)
            }
            Err(error @ FormatError::Document(_)) => Err(error),
            Err(error) => {
                let Ok(layout) = layout else {
                    return Err(error);
                };
                let mut result =
                    match parse_dos(reader, generation, &bytes, layout, table, relocations) {
                        Ok(result) => result,
                        Err(dos @ FormatError::Document(_)) => return Err(dos),
                        Err(_) => return Err(error),
                    };
                result.file_inventory.incomplete = true;
                reader.field(&mut result, "DOS.e_lfanew", offset, NEW_POINTER, 4)?;
                if let Some(dos) = &mut result.dos {
                    dos.newer_header = Some(reader.range(offset, width)?.offset);
                }
                let note = match new_header {
                    NewHeader::Ne(_) => {
                        format!("NE signature at FO 0x{offset:X}; header rejected: {error}")
                    }
                    NewHeader::Le(_) => {
                        format!("LE signature at FO 0x{offset:X}; header rejected: {error}")
                    }
                    NewHeader::Lx(_) => {
                        format!("LX signature at FO 0x{offset:X}; header rejected: {error}")
                    }
                    _ => format!("PE header rejected: {error}"),
                };
                reader.note(&mut result, note)?;
                Ok(result)
            }
        };
    }

    let mut result = parse_dos(reader, generation, &bytes, layout?, table, relocations)?;
    match new_header {
        NewHeader::None => {}
        NewHeader::Invalid(offset) => {
            reader.field(&mut result, "DOS.e_lfanew", offset, NEW_POINTER, 4)?;
            reader.note(&mut result, format!("Invalid newer-header pointer at 0x3C: no recognized signature at FO 0x{offset:X}."))?;
        }
        NewHeader::Pe(_) | NewHeader::Ne(_) | NewHeader::Le(_) | NewHeader::Lx(_) => unreachable!(),
    }
    Ok(result)
}

fn find_new_header<S: ByteSource>(
    reader: &mut Reader<'_, S>,
    header_bytes: u64,
    table: u64,
    relocations: usize,
) -> Result<NewHeader, FormatError> {
    let table_end = table + relocations as u64 * RELOCATION_SIZE as u64;
    // A short DOS header can put load bytes at 0x3C. An old relocation table
    // can also occupy the extension field in a long header. A PE stub with
    // zero DOS size fields may still point to a valid PE header.
    if reader.slice.len < EXTENDED_HEADER_SIZE
        || (header_bytes != 0 && header_bytes < EXTENDED_HEADER_SIZE)
        || (relocations != 0 && table < EXTENDED_HEADER_SIZE && table_end > NEW_POINTER)
    {
        return Ok(NewHeader::None);
    }
    let pointer = reader.read::<4>(NEW_POINTER)?;
    let offset = u64::from(u32_at(&pointer, 0, Endian::Little));
    if offset == 0 {
        return Ok(NewHeader::None);
    }
    if offset < EXTENDED_HEADER_SIZE.max(header_bytes) || offset > reader.slice.len - 2 {
        return Ok(NewHeader::Invalid(offset));
    }
    let prefix = reader.read::<2>(offset)?;
    Ok(match &prefix {
        b"PE" if reader.slice.len - offset >= 4 && reader.read::<4>(offset)? == *b"PE\0\0" => {
            NewHeader::Pe(offset)
        }
        b"NE" => NewHeader::Ne(offset),
        b"LE" => NewHeader::Le(offset),
        b"LX" => NewHeader::Lx(offset),
        _ => NewHeader::Invalid(offset),
    })
}

struct DosFileRanges {
    header: FileRange,
    load: FileRange,
    overlay: Option<FileRange>,
}

fn dos_file_ranges<S: ByteSource>(
    reader: &Reader<'_, S>,
    start: u64,
    bytes: &[u8; 28],
) -> Result<DosFileRanges, FormatError> {
    let word = |at| u16_at(bytes, at, Endian::Little);
    let tail = u64::from(word(2));
    let pages = u64::from(word(4));
    let header_bytes = u64::from(word(8)) * 16;
    if tail >= 512 {
        return Err(reader.invalid("DOS last-page byte count must be below 512", start + 2));
    }
    if pages == 0 {
        return Err(reader.invalid("DOS page count must be nonzero", start + 4));
    }
    let declared = (pages - 1) * 512 + if tail == 0 { 512 } else { tail };
    if !(HEADER_SIZE..=declared).contains(&header_bytes) {
        return Err(reader.invalid(
            "DOS paragraph header is outside the declared image",
            start + 8,
        ));
    }
    reader.range(start, declared)?;
    let end = start + declared;
    let load = reader.range(start + header_bytes, declared - header_bytes)?;
    let overlay = (end < reader.slice.len)
        .then(|| reader.range(end, reader.slice.len - end))
        .transpose()?;
    let relocations = u64::from(word(6));
    let table = u64::from(word(24));
    if relocations != 0
        && (table < HEADER_SIZE || table + relocations * RELOCATION_SIZE as u64 > header_bytes)
    {
        return Err(reader.invalid(
            "DOS relocation table extends outside the header",
            start + 24,
        ));
    }
    Ok(DosFileRanges {
        header: reader.range(start, header_bytes)?,
        load,
        overlay,
    })
}

fn header(bytes: &[u8; 28], ranges: &DosFileRanges) -> DosHeader {
    let word = |at| u16_at(bytes, at, Endian::Little);
    DosHeader {
        load: ranges.load,
        overlay: ranges.overlay,
        entry: DosAddress {
            segment: word(22),
            offset: word(20),
        },
        stack: DosAddress {
            segment: word(14),
            offset: word(16),
        },
        relocation_count: word(6),
        newer_header: None,
    }
}

fn parse_dos<S: ByteSource>(
    reader: &mut Reader<'_, S>,
    generation: u64,
    bytes: &[u8; 28],
    ranges: DosFileRanges,
    table: u64,
    relocations: usize,
) -> Result<Executable, FormatError> {
    let load = ranges.load;
    let dos = header(bytes, &ranges);
    let mut result = image(
        reader,
        generation,
        BinaryFormat::Mz,
        Machine::X86,
        Endian::Little,
        16,
    );
    result.dos = Some(dos);
    result.entry = Some(dos.entry.linear());
    result.file_inventory.claim_independent(Ok(ranges.header));
    let minimum = u64::from(u16_at(bytes, 10, Endian::Little)) * 16;
    if minimum != 0 {
        result
            .file_inventory
            .dos_allocation(load.len.div_ceil(16) * 16, minimum);
    }
    if load.len != 0 {
        reader.region(
            &mut result,
            Region {
                name: "DOS load module".into(),
                file: load,
                address: VirtualAddress::new(0),
                memory_size: load.len,
                readable: true,
                writable: true,
                executable: true,
                header: ranges.header,
            },
        )?;
    }
    read_fields(reader, &mut result, bytes)?;
    if dos.entry.linear().get() >= load.len {
        reader.note(
            &mut result,
            format!(
                "DOS entry {} has no file-backed load-module byte.",
                dos.entry
            ),
        )?;
    }
    if relocations != 0 {
        read_relocations(
            reader,
            &mut result,
            table,
            relocations,
            ranges.header.len,
            load.len,
        )?;
    }
    read_overlays(reader, &mut result, ranges.overlay)?;
    Ok(result)
}

fn read_overlays<S: ByteSource>(
    reader: &mut Reader<'_, S>,
    result: &mut Executable,
    mut next: Option<FileRange>,
) -> Result<(), FormatError> {
    for number in 1..=MAX_OVERLAYS {
        let Some(remaining) = next.filter(|range| range.len >= HEADER_SIZE) else {
            break;
        };
        let start = remaining.offset.get() - reader.slice.offset.get();
        let bytes = match reader.read::<28>(start) {
            Ok(bytes) => bytes,
            Err(FormatError::Limit { .. }) => break,
            Err(error) => return Err(error),
        };
        if !matches!(&bytes[..2], b"MZ" | b"ZM") {
            break;
        }
        let Ok(ranges) = dos_file_ranges(reader, start, &bytes) else {
            break;
        };
        let header = header(&bytes, &ranges);
        let prefix = format!("DOS.Overlay[{number}]");
        let fields = result.fields.len();
        read_header_fields(reader, result, &bytes, start, &prefix)?;
        result.dos_overlays.push(DosOverlay {
            range: ranges.header,
            header,
            fields: fields..result.fields.len(),
        });
        if result.records.len() < MAX_FORMAT_RECORDS {
            reader.record(
                result,
                StructureRecord {
                    name: prefix,
                    kind: StructureKind::Header,
                    record: ranges.header,
                    target: Some(ranges.header),
                    status: StructureStatus::Interpreted,
                    detail: format!(
                        "DOS overlay {}; load FO {:X}+{:X}",
                        u16_at(&bytes, 26, Endian::Little),
                        header.load.offset.get(),
                        header.load.len,
                    ),
                },
            )?;
        }
        next = ranges.overlay;
    }
    Ok(())
}

fn read_fields(
    reader: &Reader<'_, impl ByteSource>,
    result: &mut Executable,
    bytes: &[u8; 28],
) -> Result<(), FormatError> {
    read_header_fields(reader, result, bytes, 0, "DOS")
}

fn read_header_fields(
    reader: &Reader<'_, impl ByteSource>,
    result: &mut Executable,
    bytes: &[u8; 28],
    start: u64,
    prefix: &str,
) -> Result<(), FormatError> {
    for (index, field) in [
        "e_magic",
        "e_cblp",
        "e_cp",
        "e_crlc",
        "e_cparhdr",
        "e_minalloc",
        "e_maxalloc",
        "e_ss",
        "e_sp",
        "e_csum",
        "e_ip",
        "e_cs",
        "e_lfarlc",
        "e_ovno",
    ]
    .into_iter()
    .enumerate()
    {
        let at = index * 2;
        reader.field(
            result,
            format!("{prefix}.{field}"),
            u64::from(u16_at(bytes, at, Endian::Little)),
            start + at as u64,
            2,
        )?;
    }
    Ok(())
}

fn read_relocations<S: ByteSource>(
    reader: &mut Reader<'_, S>,
    result: &mut Executable,
    table: u64,
    count: usize,
    load_offset: u64,
    load_len: u64,
) -> Result<(), FormatError> {
    let retained = count.min(MAX_FORMAT_RECORDS);
    let mut bytes = vec![0; retained * RELOCATION_SIZE];
    reader.read_into(table, &mut bytes)?;
    let (records, _) = bytes.as_chunks::<RELOCATION_SIZE>();
    for (index, raw) in records.iter().enumerate() {
        let address = DosAddress {
            segment: u16_at(raw, 2, Endian::Little),
            offset: u16_at(raw, 0, Endian::Little),
        };
        let linear = address.linear().get();
        let target = (linear + 2 <= load_len)
            .then(|| reader.range(load_offset + linear, 2))
            .transpose()?;
        if let Some(target) = target {
            result.dos_relocation_targets.push(target.offset);
        }
        let (status, detail) = if target.is_some() {
            (
                StructureStatus::Interpreted,
                "stored segment word; relocation unapplied",
            )
        } else {
            (
                StructureStatus::Unsupported,
                "no complete word in the load module",
            )
        };
        reader.record(
            result,
            StructureRecord {
                name: format!("DOS relocation {index}"),
                kind: StructureKind::Relocation,
                record: reader.range(
                    table + index as u64 * RELOCATION_SIZE as u64,
                    RELOCATION_SIZE as u64,
                )?,
                target,
                status,
                detail: format!("{address} ({linear:05X} load-relative) | {detail}"),
            },
        )?;
    }
    result.dos_relocation_targets.sort_unstable();
    if retained < count {
        reader.note(
            result,
            format!("DOS relocation list capped at {retained} of {count} records."),
        )?;
    }
    Ok(())
}

impl Executable {
    pub(crate) fn com_program_range(&self) -> Option<FileRange> {
        if self.format == BinaryFormat::Com {
            return self.regions.first().map(|region| region.file);
        }
        None
    }

    pub(crate) fn dos_relocations_complete(&self) -> bool {
        self.dos.is_some_and(|dos| {
            self.dos_relocation_targets.len() == usize::from(dos.relocation_count)
        })
    }

    pub(crate) fn verify_dos_branch_span(
        &self,
        start: FileOffset,
        length: usize,
        segment_byte: Option<usize>,
    ) -> Result<(), &'static str> {
        if self.format == BinaryFormat::Com {
            let program = self
                .com_program_range()
                .ok_or("DOS COM program has no stored bytes")?;
            let last = length
                .checked_sub(1)
                .and_then(|last| start.get().checked_add(last as u64))
                .map(FileOffset::new);
            if !program.contains(start) || !last.is_some_and(|last| program.contains(last)) {
                return Err("DOS COM branch reference exceeds the stored program");
            }
            if segment_byte.is_some() {
                return Err("DOS COM far branch requires a runtime segment value");
            }
            return Ok(());
        }
        let dos = self
            .dos
            .ok_or("far branch requires a known segment mapping")?;
        if self.records.len() != usize::from(dos.relocation_count) {
            return Err("DOS branch requires a complete relocation table");
        }
        if !self.dos_relocations_complete() {
            return Err("DOS relocation has no complete target word");
        }

        let start = start.get();
        let overflow = "DOS branch reference exceeds the file offset range";
        let selector = segment_byte
            .map(|byte| start.checked_add(byte as u64).ok_or(overflow))
            .transpose()?;
        let end = start.checked_add(length as u64).ok_or(overflow)?;
        // Every indexed target is a checked two-byte write. Preserve duplicates
        // because relocating the same selector twice does not establish a target.
        let first = self
            .dos_relocation_targets
            .partition_point(|offset| offset.get() + 2 <= start);
        let mut writes = self.dos_relocation_targets[first..]
            .iter()
            .map(|offset| offset.get())
            .take_while(|&offset| offset < end);
        match (writes.next(), selector) {
            (None, None) => Ok(()),
            (None, Some(_)) => Err("DOS far branch segment has no load relocation"),
            (Some(write), Some(selector)) if write == selector && writes.next().is_none() => Ok(()),
            _ => Err("DOS branch reference has overlapping relocations"),
        }
    }
}
