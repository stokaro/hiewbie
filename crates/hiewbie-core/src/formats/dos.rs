//! DOS load-module metadata. Addresses retain their pre-relocation meaning.

use std::fmt;

use super::{
    BinaryFormat, Endian, Executable, FileRange, FormatError, HeaderInspection,
    MAX_FORMAT_READ_BYTES, MAX_FORMAT_RECORDS, Machine, Reader, Region, StructureKind,
    StructureRecord, StructureStatus, VirtualAddress, image, u16_at, u32_at,
};
use crate::{ByteSource, FileOffset, MAX_READ_BYTES};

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

/// The words of the 28-byte DOS header, in file order.
const WORDS: [&str; 14] = [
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
];

/// Read the DOS header words as the file stores them, after strict parsing
/// refused an MZ file that names no PE header (UX register HDR-05). Each
/// stored word is checked by the strict parser's rules; HIEW's MZ window
/// draws over the result.
pub(super) fn inspect<S: ByteSource>(
    reader: &mut Reader<'_, S>,
    generation: u64,
    problem: &str,
) -> Result<Executable, FormatError> {
    let mut image = raw_header(reader, generation)?;
    let stored = reader.slice.len;
    let mut inspection = HeaderInspection::new(problem);
    let bytes = reader.stored(0, HEADER_SIZE as usize)?;
    let layout: Vec<_> = WORDS
        .iter()
        .enumerate()
        .map(|(index, name)| (*name, index as u64 * 2, 2))
        .collect();
    inspection.add("DOS.", 0, &bytes, &layout);
    let word = |inspection: &HeaderInspection, name: &str| inspection.valid(&format!("DOS.{name}"));
    if word(&inspection, "e_cblp").is_some_and(|tail| tail >= 512) {
        inspection.reject("DOS.e_cblp", "is not below 512");
    }
    if word(&inspection, "e_cp") == Some(0) {
        inspection.reject("DOS.e_cp", "is zero");
    }
    let declared = match (word(&inspection, "e_cp"), word(&inspection, "e_cblp")) {
        // As the strict parser counts them; a zero page count is rejected.
        (Some(pages), Some(tail)) => pages
            .checked_sub(1)
            .map(|full| full * 512 + if tail == 0 { 512 } else { tail }),
        _ => None,
    };
    if declared.is_some_and(|declared| declared > stored) {
        inspection.reject("DOS.e_cp", "declares more bytes than the file stores");
    }
    let header = word(&inspection, "e_cparhdr").map(|paragraphs| paragraphs * 16);
    if let Some(header) = header
        && (header < HEADER_SIZE || declared.is_some_and(|declared| header > declared))
    {
        inspection.reject("DOS.e_cparhdr", "is outside the declared image");
    }
    if let (Some(count), Some(table)) = (word(&inspection, "e_crlc"), word(&inspection, "e_lfarlc"))
        && count != 0
        && (table < HEADER_SIZE
            || header.is_some_and(|header| table + count * RELOCATION_SIZE as u64 > header))
    {
        inspection.reject("DOS.e_lfarlc", "the relocation table is outside the header");
    }
    let entry = match (
        word(&inspection, "e_cparhdr"),
        word(&inspection, "e_cs"),
        word(&inspection, "e_ip"),
    ) {
        (Some(paragraphs), Some(segment), Some(offset)) => {
            Ok(paragraphs * 16 + segment * 16 + offset)
        }
        _ => Err("The words that locate the entry are not stored or not valid"),
    };
    match entry {
        Ok(entry) if entry < stored => inspection.entry = Some(FileOffset::new(entry)),
        Ok(_) => inspection.entry_problem = Some("The entry point is past the end of the file"),
        Err(reason) => inspection.entry_problem = Some(reason),
    }
    image.inspection = Some(Box::new(inspection));
    Ok(image)
}

/// The NE, LE or LX signature that the pointer at 3Ch names in the stored
/// bytes, and where it is.
pub(super) fn segmented_header<S: ByteSource>(
    reader: &mut Reader<'_, S>,
) -> Result<Option<(u64, [u8; 2])>, FormatError> {
    if reader.slice.len < EXTENDED_HEADER_SIZE {
        return Ok(None);
    }
    let offset = u64::from(u32_at(&reader.read::<4>(NEW_POINTER)?, 0, Endian::Little));
    if reader
        .slice
        .len
        .checked_sub(offset)
        .is_none_or(|rest| rest < 2)
    {
        return Ok(None);
    }
    let signature = reader.read::<2>(offset)?;
    Ok(matches!(&signature, b"NE" | b"LE" | b"LX").then_some((offset, signature)))
}

/// HIEW 8.63's MZ window on a file without an executable header (UX register
/// FK-19): the first 40h bytes read as a DOS header, signature or not.
///
/// Missing bytes read as zero, as HIEW shows them, so the stub keeps all of
/// its words. The image has no DOS header, header fields, regions or entry:
/// Hex, Decode and addressing stay raw. F3 Edit in the window waits for the
/// DOS header field list of #958.
pub(super) fn raw_header<S: ByteSource>(
    reader: &mut Reader<'_, S>,
    generation: u64,
) -> Result<Executable, FormatError> {
    let mut stored = [0; EXTENDED_HEADER_SIZE as usize];
    let count = reader.slice.len.min(EXTENDED_HEADER_SIZE) as usize;
    reader.read_into(0, &mut stored[..count])?;
    let mut image = Executable::new(
        generation,
        BinaryFormat::Mz,
        Machine::X86,
        Endian::Little,
        16,
        reader.slice,
    );
    let mut words = [0; 28];
    words.copy_from_slice(&stored[..28]);
    let pointer = u32_at(&stored, NEW_POINTER as usize, Endian::Little);
    image.dos_stub = Some(DosStub::new(
        &words,
        reader.slice.offset,
        FileOffset::new(u64::from(pointer)),
    ));
    Ok(image)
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

/// A DOS stub before a newer executable header, as stored. HIEW 8.63 opens
/// OldHdr from these words for a PE image even when DOS could not load the
/// stub, and derives the overlay length and entry offset from them in 32 bits.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct DosStub {
    /// The 14 words from `e_magic` to `e_ovno`.
    pub words: [u16; 14],
    /// The stub's first byte in the file.
    pub start: FileOffset,
    pub newer_header: FileOffset,
}

impl DosStub {
    pub(super) fn new(bytes: &[u8; 28], start: FileOffset, newer_header: FileOffset) -> Self {
        Self {
            words: std::array::from_fn(|index| u16_at(bytes, index * 2, Endian::Little)),
            start,
            newer_header,
        }
    }

    #[must_use]
    pub const fn entry(self) -> DosAddress {
        DosAddress {
            segment: self.words[11],
            offset: self.words[10],
        }
    }

    #[must_use]
    pub const fn stack(self) -> DosAddress {
        DosAddress {
            segment: self.words[7],
            offset: self.words[8],
        }
    }

    /// Whether the relocation table address is zero or past the 40h-byte
    /// header. HIEW 8.63 lists and follows a PE header from the stub only then.
    #[must_use]
    pub const fn declares_newer_header(self) -> bool {
        let table = self.words[12] as u64;
        table == 0 || table >= EXTENDED_HEADER_SIZE
    }

    /// The image size that the page counts declare: whole pages, or the
    /// last page's bytes after the others. HIEW keeps the low 32 bits, so a
    /// zero page count with a nonzero last page wraps below zero.
    #[must_use]
    pub const fn image_size(self) -> u32 {
        let pages = (self.words[2] as u32) * 512;
        match self.words[1] {
            0 => pages,
            last => pages.wrapping_sub(512).wrapping_add(last as u32),
        }
    }

    /// The load module's offset from the stub, after the header paragraphs.
    #[must_use]
    pub const fn load_offset(self) -> u32 {
        (self.words[4] as u32) * 16
    }

    /// The entry's offset from the stub: the load module plus CS:IP.
    #[must_use]
    pub const fn entry_offset(self) -> u32 {
        // At most 0FFFF0h + 0FFFF0h + 0FFFFh, so the sum stays below 2^32.
        self.load_offset() + (self.words[11] as u32) * 16 + self.words[10] as u32
    }

    /// The bytes from the declared image end to the end of `len` stub-relative
    /// bytes, in HIEW's 32 bits: a declared image past the end wraps.
    #[must_use]
    pub const fn overlay_length(self, len: u64) -> u32 {
        (len as u32).wrapping_sub(self.image_size())
    }

    /// The file byte `relative` bytes after the stub's start, if `len` holds it.
    #[must_use]
    pub fn file_offset(self, relative: u32, len: u64) -> Option<FileOffset> {
        let relative = u64::from(relative);
        (relative < len)
            .then(|| self.start.get().checked_add(relative))
            .flatten()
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

#[derive(Clone, Copy)]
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
    let strict = find_new_header(reader, header_bytes, table, relocations)?;
    let new_header = match strict {
        NewHeader::None | NewHeader::Invalid(_) => {
            loose_pe_header(reader)?.map_or(strict, NewHeader::Pe)
        }
        _ => strict,
    };
    let layout = dos_file_ranges(reader, 0, &bytes);
    // Keep room for the checked DOS relocation table if the newer parser
    // consumes the remaining read budget and then rejects the chain.
    let reserve = if matches!(
        new_header,
        NewHeader::Pe(_) | NewHeader::Ne(_) | NewHeader::Le(_) | NewHeader::Lx(_)
    ) && layout.is_ok()
    {
        (relocations * RELOCATION_SIZE).min(MAX_FORMAT_READ_BYTES.saturating_sub(reader.read_bytes))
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
    // A PE header that only the loose rule found must parse; otherwise the
    // DOS words keep their own reading below.
    let loose = matches!(strict, NewHeader::None | NewHeader::Invalid(_));
    let interpreted = interpreted
        .filter(|(_, _, parsed)| !loose || matches!(parsed, Ok(_) | Err(FormatError::Document(_))));
    if let Some((offset, width, parsed)) = interpreted {
        return match parsed {
            Ok(mut result) => {
                // Preserve the DOS stub separately from the active executable mapping.
                if matches!(
                    new_header,
                    NewHeader::Pe(_) | NewHeader::Ne(_) | NewHeader::Le(_) | NewHeader::Lx(_)
                ) {
                    let pe = matches!(new_header, NewHeader::Pe(_));
                    let stub = |reader: &Reader<'_, S>| {
                        let newer = reader.range(offset, width)?.offset;
                        Ok::<_, FormatError>(DosStub::new(&bytes, reader.slice.offset, newer))
                    };
                    if let Ok(layout) = layout {
                        // Older DOS tools can round the stub's size past the active header.
                        let stub_end =
                            layout.load.offset.get() - reader.slice.offset.get() + layout.load.len;
                        // PE headers already map the stub as load-backed bytes.
                        if !pe {
                            result
                                .file_inventory
                                .claim_independent(reader.range(0, stub_end.min(offset)));
                        }
                        result.dos_stub = Some(stub(reader)?);
                        read_fields(reader, &mut result, &bytes)?;
                    } else if pe {
                        // HIEW 8.63 opens OldHdr on a PE stub that DOS could not load.
                        result.dos_stub = Some(stub(reader)?);
                    } else {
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
                result.rejected_header = Some(error.to_string());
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
    match strict {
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

/// HIEW 8.63 follows the pointer at 3Ch to a PE signature whatever the DOS
/// words declare: a short header, a relocation table over the pointer, or
/// header paragraphs past it.
fn loose_pe_header<S: ByteSource>(reader: &mut Reader<'_, S>) -> Result<Option<u64>, FormatError> {
    if reader.slice.len < EXTENDED_HEADER_SIZE {
        return Ok(None);
    }
    let pointer = reader.read::<4>(NEW_POINTER)?;
    let offset = u64::from(u32_at(&pointer, 0, Endian::Little));
    let signed = offset >= EXTENDED_HEADER_SIZE
        && reader
            .slice
            .len
            .checked_sub(offset)
            .is_some_and(|rest| rest >= 4)
        && reader.read::<4>(offset)? == *b"PE\0\0";
    Ok(signed.then_some(offset))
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
        read_relocations(reader, &mut result, table, dos)?;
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
    for (index, field) in WORDS.into_iter().enumerate() {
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

/// The loader can write more words than fit in the eager structure list.
/// Keep table order for browsing and a separate, sorted lookup for code.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub(super) struct Relocations {
    extra: Vec<(FileOffset, DosAddress)>,
    targets: Vec<(FileOffset, usize)>,
}

impl Relocations {
    pub(super) fn extra_len(&self) -> usize {
        self.extra.len()
    }

    pub(super) fn extra_record(&self, index: usize, load: FileRange) -> Option<StructureRecord> {
        let &(offset, address) = self.extra.get(index.checked_sub(MAX_FORMAT_RECORDS)?)?;
        Some(relocation_record(
            index,
            offset,
            address,
            relocation_target(load, address),
        ))
    }

    pub(super) fn writes(&self, span: FileRange) -> impl Iterator<Item = (FileOffset, usize)> {
        // A two-byte write can begin one byte before the instruction.
        let first = self
            .targets
            .partition_point(|(offset, _)| offset.get() < span.offset.get().saturating_sub(1));
        self.targets[first..]
            .iter()
            .copied()
            .take_while(move |&(offset, _)| {
                span.len != 0 && (offset < span.offset || span.contains(offset))
            })
    }
}

fn relocation_target(load: FileRange, address: DosAddress) -> Option<FileRange> {
    let relative = address.linear().get();
    if relative + 2 > load.len {
        return None;
    }
    Some(FileRange {
        offset: FileOffset::new(load.offset.get().checked_add(relative)?),
        len: 2,
    })
}

fn relocation_record(
    index: usize,
    offset: FileOffset,
    address: DosAddress,
    target: Option<FileRange>,
) -> StructureRecord {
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
    let linear = address.linear().get();
    StructureRecord {
        name: format!("DOS relocation {index}"),
        kind: StructureKind::Relocation,
        record: FileRange {
            offset,
            len: RELOCATION_SIZE as u64,
        },
        target,
        status,
        detail: format!("{address} ({linear:05X} load-relative) | {detail}"),
    }
}

fn read_relocations<S: ByteSource>(
    reader: &mut Reader<'_, S>,
    result: &mut Executable,
    table: u64,
    dos: DosHeader,
) -> Result<(), FormatError> {
    // e_crlc is a u16. dos_file_ranges already verified the full table
    // fits in the header. Even the largest table needs just four reads.
    let count = usize::from(dos.relocation_count);
    let mut bytes = vec![0; count * RELOCATION_SIZE];
    for (page, chunk) in bytes.chunks_mut(MAX_READ_BYTES).enumerate() {
        reader.read_into(table + (page * MAX_READ_BYTES) as u64, chunk)?;
    }
    let (records, _) = bytes.as_chunks::<RELOCATION_SIZE>();
    let mut relocations = Relocations {
        extra: Vec::with_capacity(count.saturating_sub(MAX_FORMAT_RECORDS)),
        targets: Vec::with_capacity(count),
    };
    for (index, raw) in records.iter().enumerate() {
        let address = DosAddress {
            segment: u16_at(raw, 2, Endian::Little),
            offset: u16_at(raw, 0, Endian::Little),
        };
        let offset = reader
            .range(
                table + (index * RELOCATION_SIZE) as u64,
                RELOCATION_SIZE as u64,
            )?
            .offset;
        let target = relocation_target(dos.load, address);
        if let Some(target) = target {
            relocations.targets.push((target.offset, index));
        }
        if index < MAX_FORMAT_RECORDS {
            reader.record(result, relocation_record(index, offset, address, target))?;
        } else {
            relocations.extra.push((offset, address));
        }
    }
    // Preserve duplicate entries. Each would add the segment base again.
    relocations.targets.sort_unstable();
    result.dos_relocations = relocations;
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
            self.dos_relocations.targets.len() == usize::from(dos.relocation_count)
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
        self.dos
            .ok_or("far branch requires a known segment mapping")?;
        if !self.dos_relocations_complete() {
            return Err("DOS relocation has no complete target word");
        }

        let start = start.get();
        let overflow = "DOS branch reference exceeds the file offset range";
        let selector = segment_byte
            .map(|byte| start.checked_add(byte as u64).ok_or(overflow))
            .transpose()?;
        let span = FileRange {
            offset: FileOffset::new(start),
            len: length as u64,
        };
        span.end().map_err(|_| overflow)?;
        let mut writes = self
            .dos_relocations
            .writes(span)
            .map(|(offset, _)| offset.get());
        match (writes.next(), selector) {
            (None, None) => Ok(()),
            (None, Some(_)) => Err("DOS far branch segment has no load relocation"),
            (Some(write), Some(selector)) if write == selector && writes.next().is_none() => Ok(()),
            _ => Err("DOS branch reference has overlapping relocations"),
        }
    }
}
