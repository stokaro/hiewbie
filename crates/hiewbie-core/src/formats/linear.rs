//! Bounded page mappings for the LE and LX executable families.

use std::collections::BTreeSet;
use std::ops::Bound::{Excluded, Unbounded};
use std::ops::Range;

use super::{
    BinaryFormat, Endian, Executable, FileRange, FormatError, MAX_FORMAT_ENTRIES,
    MAX_FORMAT_READ_BYTES, Machine, Reader, Region, RelocatedValue, StructureKind, StructureRecord,
    StructureStatus, VirtualAddress, image, u16_at, u32_at,
};
use crate::ByteSource;
use crate::formats::compressed::{CompressedSection, Compression, LogicalLocation, LogicalOffset};

mod inspect;
pub(super) mod packed;
pub(super) mod range;
mod tables;

pub(super) use inspect::inspect;

/// A note that every image carries. It reports no problem.
pub(crate) const SCOPE_NOTE: &str = "Direct page mappings use preferred linear addresses. Fixup records are read-only metadata. Packed LE and LX pages use a separate logical byte view.";

const HEADER_SIZE: usize = 0xb0;
const OBJECT_SIZE: u64 = 24;

/// The name that [`Layout::field_name`] gives the field at 2Ch.
const EXTENT: &str = "Extent";

/// The header fields as the lists show them: offset, name and size.
const HEADER_FIELDS: [(usize, &str, usize); 47] = [
    (0, "Signature", 2),
    (2, "ByteOrder", 1),
    (3, "WordOrder", 1),
    (8, "CPU", 2),
    (10, "TargetOS", 2),
    (0x04, "Level", 4),
    (0x0c, "Version", 4),
    (0x10, "Flags", 4),
    (0x14, "PhysicalPageCount", 4),
    (0x18, "EntryObject", 4),
    (0x1c, "EntryOffset", 4),
    (0x20, "StackObject", 4),
    (0x24, "StackOffset", 4),
    (0x28, "PageSize", 4),
    (0x2c, EXTENT, 4),
    (0x30, "FixupSize", 4),
    (0x34, "FixupChecksum", 4),
    (0x38, "LoaderSize", 4),
    (0x3c, "LoaderChecksum", 4),
    (0x40, "ObjectTable", 4),
    (0x44, "ObjectCount", 4),
    (0x48, "PageMap", 4),
    (0x4c, "IteratedPages", 4),
    (0x50, "ResourceTable", 4),
    (0x54, "ResourceCount", 4),
    (0x58, "ResidentNames", 4),
    (0x5c, "EntryTable", 4),
    (0x60, "ModuleDirectives", 4),
    (0x64, "ModuleDirectiveCount", 4),
    (0x68, "FixupPageTable", 4),
    (0x6c, "FixupRecordTable", 4),
    (0x70, "ImportModules", 4),
    (0x74, "ImportModuleCount", 4),
    (0x78, "ImportProcedures", 4),
    (0x7c, "PageChecksums", 4),
    (0x80, "DataPages", 4),
    (0x84, "PreloadCount", 4),
    (0x88, "NonresidentNames", 4),
    (0x8c, "NonresidentNameSize", 4),
    (0x90, "NonresidentNameChecksum", 4),
    (0x94, "AutoDataObject", 4),
    (0x98, "DebugOffset", 4),
    (0x9c, "DebugSize", 4),
    (0xa0, "InstancePreload", 4),
    (0xa4, "InstanceDemand", 4),
    (0xa8, "HeapSize", 4),
    (0xac, "StackSize", 4),
];
const ZEROED: u16 = 3;
const INVALID: u16 = 2;

/// Checked physical writes, including selector and runtime-dependent fixups.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub(super) struct FixupWrites {
    spans: Vec<Range<u64>>,
    incomplete: bool,
}

impl FixupWrites {
    fn finish(&mut self) {
        self.spans
            .sort_unstable_by_key(|span| (span.start, span.end));
        let mut spans: Vec<Range<u64>> = Vec::new();
        for span in self.spans.drain(..) {
            if let Some(last) = spans.last_mut().filter(|last| span.start < last.end) {
                last.end = last.end.max(span.end);
            } else {
                spans.push(span);
            }
        }
        self.spans = spans;
    }
}

impl Executable {
    pub(crate) fn is_linear_image(&self) -> bool {
        matches!(self.format, BinaryFormat::Le | BinaryFormat::Lx)
    }

    pub(crate) fn linear_code_unchanged(&self, source: FileRange) -> bool {
        let Ok(end) = source.end() else {
            return false;
        };
        let spans = &self.linear_fixups.spans;
        let index = spans.partition_point(|entry| entry.end <= source.offset.get());
        !self.linear_fixups.incomplete
            && spans
                .get(index)
                .is_none_or(|entry| entry.start >= end.get())
    }

    fn linear_fixup(&self, source: FileRange) -> Option<RelocatedValue> {
        if self.linear_fixups.incomplete || source.len != 4 {
            return None;
        }
        let pointers = &self.pointer_relocations;
        let index = pointers.partition_point(|entry| entry.source.offset < source.offset);
        pointers
            .get(index)
            .filter(|entry| entry.source == source)
            .map(|entry| entry.value)
    }

    pub(crate) fn linear_pointer(&self, source: FileRange) -> Option<VirtualAddress> {
        match self.linear_fixup(source)? {
            RelocatedValue::Preferred(address) => Some(address),
            _ => None,
        }
    }

    pub(crate) fn linear_direct_target(
        &self,
        mut source: FileRange,
        stored: VirtualAddress,
        trailing_rel32: bool,
    ) -> Option<VirtualAddress> {
        if self.linear_code_unchanged(source) {
            return Some(stored);
        }
        if !trailing_rel32 || source.len <= 4 {
            return None;
        }
        let field = FileRange {
            offset: crate::FileOffset::new(source.end().ok()?.get() - 4),
            len: 4,
        };
        source.len -= 4;
        if !self.linear_code_unchanged(source) {
            return None;
        }
        let RelocatedValue::RelativePreferred(address) = self.linear_fixup(field)? else {
            return None;
        };
        let offset = self.va_to_file(address).ok()?;
        self.regions
            .iter()
            .any(|region| region.executable && region.file.contains(offset))
            .then_some(address)
    }
}

#[derive(Clone, Copy)]
pub(super) enum Layout {
    Le,
    Lx,
}

impl Layout {
    fn format(self) -> BinaryFormat {
        match self {
            Self::Le => BinaryFormat::Le,
            Self::Lx => BinaryFormat::Lx,
        }
    }

    /// The field at 2Ch: the size of the last page in LE, the shift of
    /// page offsets in LX.
    fn field_name(self, name: &'static str) -> &'static str {
        match (name, self) {
            (EXTENT, Self::Le) => "LastPageSize",
            (EXTENT, Self::Lx) => "PageOffsetShift",
            _ => name,
        }
    }

    fn page_record_size(self) -> u64 {
        match self {
            Self::Le => 4,
            Self::Lx => 8,
        }
    }
}

fn word(bytes: &[u8], at: usize) -> u16 {
    u16_at(bytes, at, Endian::Little)
}

fn dword(bytes: &[u8], at: usize) -> u64 {
    u64::from(u32_at(bytes, at, Endian::Little))
}

struct Header {
    layout: Layout,
    base: u64,
    bytes: [u8; HEADER_SIZE],
}

impl Header {
    fn get(&self, at: usize) -> u64 {
        dword(&self.bytes, at)
    }

    fn relative(&self, at: usize) -> u64 {
        self.base + self.get(at)
    }
}

/// One validated object-table row. `page_index` uses the image's one-based
/// numbering and preserves zero when the object declares no page index.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct LinearObject {
    pub header: FileRange,
    pub address: u64,
    pub size: u64,
    pub flags: u64,
    pub page_index: u64,
    pub pages: u64,
    first_page: u64,
    regions: std::ops::Range<usize>,
}

/// A referenced module name and its exact import-table record.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct LinearImportModule {
    pub name: String,
    pub record_index: usize,
}

/// One LE or LX export and the source of its display name.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct LinearExport {
    pub ordinal: u16,
    pub name: String,
    pub resident: bool,
    pub record_index: usize,
    /// External module and procedure reference. It is never a file target.
    pub forwarder: Option<LinearForwarder>,
}

/// The original module ordinal and procedure value in a forwarder record.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct LinearForwarder {
    pub module: u16,
    pub procedure: u32,
}

use LinearObject as Object;

pub(super) fn parse<S: ByteSource>(
    reader: &mut Reader<'_, S>,
    generation: u64,
    offset: u64,
    layout: Layout,
) -> Result<Executable, FormatError> {
    let bytes = reader.read::<HEADER_SIZE>(offset)?;
    if bytes[2] != 0 || bytes[3] != 0 || dword(&bytes, 4) != 0 {
        return Err(reader.invalid(
            "unsupported linear executable byte order or level",
            offset + 2,
        ));
    }
    let header = Header {
        layout,
        base: offset,
        bytes,
    };
    let page_size = header.get(0x28);
    let extent = header.get(0x2c);
    if !page_size.is_power_of_two() || page_size > 65536 {
        return Err(reader.invalid("invalid linear executable page size", offset + 0x28));
    }
    if match layout {
        Layout::Le => extent > page_size,
        Layout::Lx => extent > 31,
    } {
        return Err(reader.invalid("invalid linear executable page extent", offset + 0x2c));
    }
    let mut result = image(
        reader,
        generation,
        layout.format(),
        match word(&header.bytes, 8) {
            1..=4 => Machine::X86,
            value => Machine::Other(u32::from(value)),
        },
        Endian::Little,
        32,
    );
    record_fields(reader, &mut result, &header)?;
    let (mut objects, loader_end) = objects(reader, &header)?;
    result
        .file_inventory
        .claim_independent(reader.range(offset, HEADER_SIZE as u64));
    if header.get(0x38) != 0 {
        result
            .file_inventory
            .claim_independent(reader.range(header.relative(0x40), header.get(0x38)));
    }
    populate_pages(reader, &mut result, &header, &mut objects, loader_end)?;
    let object_end = header.relative(0x40) + objects.len() as u64 * OBJECT_SIZE;
    let page_end = logical_page_count(&objects).map_or(object_end, |count| {
        header.relative(0x48) + count * header.layout.page_record_size()
    });
    let mut logical_entry = false;
    if let Some(object) = header
        .get(0x18)
        .checked_sub(1)
        .and_then(|index| objects.get(index as usize))
    {
        let delta = header.get(0x1c);
        if object.flags & 4 != 0 {
            if checked_target(&result, object, delta, 1).is_some() {
                result.entry = Some(VirtualAddress::new(object.address + delta));
            } else if let Some(target) = logical_target(&result, object, delta, 1) {
                let index = result.records.len();
                reader.record(
                    &mut result,
                    StructureRecord {
                        name: format!("{}.Start", layout.format()),
                        kind: StructureKind::EntryPoint,
                        record: reader.range(header.base + 0x18, 8)?,
                        target: None,
                        status: StructureStatus::Interpreted,
                        detail: format!(
                            "entry linear {:08X}; D opens the logical page",
                            object.address + delta
                        ),
                    },
                )?;
                result.logical_targets.insert(index, target);
                logical_entry = true;
            }
        }
    }
    tables::inspect(reader, &mut result, &header, &objects, page_end..loader_end)?;
    result.linear_fixups.finish();
    result.pointer_relocations_incomplete |= result.linear_fixups.incomplete;
    if header.get(0x18) != 0 && result.entry.is_none() && !logical_entry {
        reader.note(
            &mut result,
            "The declared entry has no unambiguous executable file byte.",
        )?;
    }
    reader.note(&mut result, SCOPE_NOTE)?;
    result.linear_objects = objects;
    Ok(result)
}

fn record_fields<S: ByteSource>(
    reader: &Reader<'_, S>,
    image: &mut Executable,
    header: &Header,
) -> Result<(), FormatError> {
    let at = header.base;
    if at != 0 {
        reader.field(image, "DOS.e_lfanew", at, 0x3c, 4)?;
    }
    let format = image.format;
    for (offset, name, size) in HEADER_FIELDS {
        let value = match size {
            1 => u64::from(header.bytes[offset]),
            2 => u64::from(word(&header.bytes, offset)),
            _ => header.get(offset),
        };
        reader.field(
            image,
            format!("{format}.{}", header.layout.field_name(name)),
            value,
            at + offset as u64,
            size as u64,
        )?;
    }
    Ok(())
}

fn objects<S: ByteSource>(
    reader: &mut Reader<'_, S>,
    header: &Header,
) -> Result<(Vec<Object>, u64), FormatError> {
    let start = header.relative(0x40);
    let count = header.get(0x44) as usize;
    let size = header.get(0x38);
    if count == 0 && size == 0 {
        return Ok((Vec::new(), header.base + HEADER_SIZE as u64));
    }
    let end = start + size;
    if header.get(0x40) < HEADER_SIZE as u64 || count as u64 * OBJECT_SIZE > size {
        return Err(reader.invalid(
            "linear executable object table exceeds the loader section",
            start,
        ));
    }
    reader.range(start, size)?;
    reader.table(start, count, OBJECT_SIZE)?;
    let mut objects = Vec::with_capacity(count);
    let mut claimed = vec![false; MAX_FORMAT_ENTRIES];
    for index in 0..count {
        let at = start + index as u64 * OBJECT_SIZE;
        let bytes = reader.read::<24>(at)?;
        let size = dword(&bytes, 0);
        let address = dword(&bytes, 4);
        let flags = dword(&bytes, 8);
        let first = dword(&bytes, 12);
        let pages = dword(&bytes, 16);
        let first_page = first.saturating_sub(1);
        if address + size > 1 << 32 || pages > size.div_ceil(header.get(0x28)) {
            return Err(reader.invalid("invalid linear executable object extent", at));
        }
        if pages != 0 {
            let end = first_page + pages;
            if first == 0 || end > MAX_FORMAT_ENTRIES as u64 {
                return Err(reader.invalid(
                    "linear executable object page indices exceed the table limit",
                    at + 12,
                ));
            }
            let claims = &mut claimed[first_page as usize..end as usize];
            if claims.contains(&true) {
                return Err(reader.invalid(
                    "overlapping linear executable logical page indices",
                    at + 12,
                ));
            }
            claims.fill(true);
        }
        objects.push(Object {
            header: reader.range(at, OBJECT_SIZE)?,
            address,
            size,
            flags,
            page_index: first,
            first_page,
            pages,
            regions: 0..0,
        });
    }
    Ok((objects, end))
}

struct Page {
    kind: u16,
    // A validated table row may point outside the file. Keep its failure
    // separate from failures reading or validating the shared loader layout.
    raw: Result<Option<FileRange>, FormatError>,
}

#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub(super) struct PageMap {
    size: u64,
    pages: Vec<Option<MappedPage>>,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
struct MappedPage {
    record: FileRange,
    object: usize,
    readable_run: usize,
    backing: PageBacking,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum PageBacking {
    Stored(Option<FileRange>),
    Packed(CompressedSection),
}

// Use the explicit LE iterated-data map when its packed bytes have separate
// provenance. Do not infer this layout from an ordinal or from stored pages.
struct LeIterationMap {
    base: u64,
    end: u64,
    starts: BTreeSet<u64>,
}

impl LeIterationMap {
    fn read<S: ByteSource>(
        reader: &mut Reader<'_, S>,
        header: &Header,
        page_map: u64,
        objects: &[Object],
        loader_end: u64,
    ) -> Result<Option<Self>, FormatError> {
        let base = header.get(0x4c);
        if !matches!(header.layout, Layout::Le)
            || base == 0
            || base < le_data_floor(header, loader_end)
            || base >= reader.slice.len
        {
            return Ok(None);
        }
        let mut end = reader.slice.len;
        let stored = header.get(0x80);
        let count = header.get(0x14);
        if count != 0 && stored != 0 {
            let size = header.get(0x28);
            let last_size = header.get(0x2c);
            let stored_end =
                stored + (count - 1) * size + if last_size == 0 { size } else { last_size };
            if (stored..stored_end).contains(&base) {
                return Ok(None);
            }
            if stored > base {
                end = end.min(stored);
            }
        }
        let Some(end) = le_payload_limit(header, base, end) else {
            return Ok(None);
        };

        let mut starts = BTreeSet::new();
        for object in objects {
            for number in object.first_page..object.first_page + object.pages {
                let row = reader.read::<4>(page_map + number * 4)?;
                if row[3] == 1 {
                    let start = base + le_page_value(row);
                    if start < end {
                        starts.insert(start);
                    }
                }
            }
        }
        Ok(Some(Self { base, end, starts }))
    }

    fn payload<S: ByteSource>(
        &self,
        reader: &mut Reader<'_, S>,
        displacement: u64,
        page_size: u64,
    ) -> Result<Option<FileRange>, FormatError> {
        let start = self.base + displacement;
        if !self.starts.contains(&start) {
            return Ok(None);
        }
        let end = self
            .starts
            .range((Excluded(start), Unbounded))
            .next()
            .copied()
            .unwrap_or(self.end)
            .min(start + page_size);
        le_iteration_payload(reader, start, end, page_size)
    }
}

fn le_data_floor(header: &Header, loader_end: u64) -> u64 {
    if header.get(0x68) != 0 {
        loader_end.max(header.relative(0x68) + header.get(0x30))
    } else {
        loader_end
    }
}

fn le_payload_limit(header: &Header, base: u64, mut end: u64) -> Option<u64> {
    for (offset, size) in [(0x88, 0x8c), (0x98, 0x9c)] {
        let start = header.get(offset);
        let size = header.get(size);
        if start == 0 || size == 0 {
            continue;
        }
        if (start..start + size).contains(&base) {
            return None;
        }
        if start > base {
            end = end.min(start);
        }
    }
    Some(end)
}

fn le_iteration_payload<S: ByteSource>(
    reader: &mut Reader<'_, S>,
    start: u64,
    end: u64,
    page_size: u64,
) -> Result<Option<FileRange>, FormatError> {
    let mut at = start;
    let mut produced = 0;
    // Reserve room for ordinary pages and metadata when iteration records
    // alone would exhaust the general format-read budget.
    const READ_LIMIT: usize = MAX_FORMAT_READ_BYTES / 4;
    let mut fields = [0; 4];
    while at < end && produced < page_size {
        let header_len = (end - at).min(4) as usize;
        if header_len < 2 {
            return Ok(None);
        }
        match reader.read_into_with_limit(at, &mut fields[..header_len], READ_LIMIT) {
            Ok(()) => {}
            Err(FormatError::Limit { .. }) => return Ok(None),
            Err(error) => return Err(error),
        }
        let count = u64::from(word(&fields, 0));
        if count == 0 {
            at += 2;
            break;
        }
        if header_len < 4 {
            return Ok(None);
        }
        let size = u64::from(word(&fields, 2));
        at += 4;
        if size == 0 || size > end - at || count * size > page_size - produced {
            return Ok(None);
        }
        at += size;
        produced += count * size;
    }
    reader.range(start, at - start).map(Some)
}

fn le_slot(header: &Header, index: u64) -> Option<(u64, u64)> {
    let count = header.get(0x14);
    if !(1..=count).contains(&index) {
        return None;
    }
    let size = header.get(0x28);
    let last = header.get(0x2c);
    let len = if index == count && last != 0 {
        last
    } else {
        size
    };
    Some((header.get(0x80) + (index - 1) * size, len))
}

fn le_slot_iteration<S: ByteSource>(
    reader: &mut Reader<'_, S>,
    header: &Header,
    index: u64,
    loader_end: u64,
) -> Result<Option<FileRange>, FormatError> {
    let Some((start, len)) = le_slot(header, index) else {
        return Ok(None);
    };
    if header.get(0x80) == 0
        || start < le_data_floor(header, loader_end)
        || start + len > reader.slice.len
    {
        return Ok(None);
    }
    let Some(end) = le_payload_limit(header, start, start + len) else {
        return Ok(None);
    };
    le_iteration_payload(reader, start, end, header.get(0x28))
}

fn le_page_value(row: [u8; 4]) -> u64 {
    u64::from(u32::from_be_bytes([0, row[0], row[1], row[2]]))
}

fn read_page<S: ByteSource>(
    reader: &mut Reader<'_, S>,
    header: &Header,
    at: u64,
    loader_end: u64,
    le_iterations: Option<&LeIterationMap>,
) -> Result<Page, FormatError> {
    let page_size = header.get(0x28);
    let data = header.get(0x80);
    let (kind, raw_at, size) = match header.layout {
        Layout::Le => {
            let row = reader.read::<4>(at)?;
            let index = le_page_value(row);
            let kind = u16::from(row[3]);
            if kind != 0 {
                let raw = match (kind, le_iterations) {
                    (1, Some(iterations)) => iterations.payload(reader, index, page_size)?,
                    (1, None) if header.get(0x4c) == 0 => {
                        le_slot_iteration(reader, header, index, loader_end)?
                    }
                    _ => None,
                };
                return Ok(Page { kind, raw: Ok(raw) });
            }
            if data < loader_end {
                return Err(reader.invalid("LE page data precedes the end of the loader", at));
            }
            let Some((start, size)) = le_slot(header, index) else {
                return Ok(Page {
                    kind,
                    raw: Err(reader.invalid("invalid LE physical page number", at)),
                });
            };
            (kind, start, size)
        }
        Layout::Lx => {
            let row = reader.read::<8>(at)?;
            let kind = word(&row, 6);
            let size = u64::from(word(&row, 4));
            if !matches!(kind, 0 | 1 | 5 | 8) || size == 0 {
                return Ok(Page {
                    kind,
                    raw: Ok(None),
                });
            }
            let start = if matches!(kind, 1 | 8) && header.get(0x4c) != 0 {
                let iteration_base = header.get(0x4c);
                if iteration_base < loader_end {
                    return Ok(Page {
                        kind,
                        raw: Err(reader
                            .invalid("LX iterated page map precedes the end of the loader", at)),
                    });
                }
                iteration_base
            } else {
                if data < loader_end {
                    return Err(
                        reader.invalid("LX page payload precedes the end of the loader", at)
                    );
                }
                data
            };
            (kind, start + (dword(&row, 0) << header.get(0x2c)), size)
        }
    };
    let raw = if kind == 0 && size > page_size {
        Err(reader.invalid("invalid linear executable stored page extent", at))
    } else {
        (size != 0).then(|| reader.range(raw_at, size)).transpose()
    };
    Ok(Page { kind, raw })
}

fn logical_page_count(objects: &[Object]) -> Option<u64> {
    objects
        .iter()
        .filter(|object| object.pages != 0)
        .map(|object| object.first_page + object.pages)
        .max()
}

fn populate_pages<S: ByteSource>(
    reader: &mut Reader<'_, S>,
    image: &mut Executable,
    header: &Header,
    objects: &mut [Object],
    loader_end: u64,
) -> Result<(), FormatError> {
    let format = image.format;
    let stride = header.layout.page_record_size();
    let map = header.relative(0x48);
    let count = logical_page_count(objects).unwrap_or(0);
    if header.get(0x14) > MAX_FORMAT_ENTRIES as u64
        || (count != 0
            && (map < header.relative(0x40) + objects.len() as u64 * OBJECT_SIZE
                || map + count * stride > loader_end))
    {
        return Err(reader.invalid(
            "linear executable page table exceeds the loader section",
            map,
        ));
    }
    let le_iterations = LeIterationMap::read(reader, header, map, objects, loader_end)?;
    image.linear_pages.size = header.get(0x28);
    image.linear_pages.pages.resize(count as usize, None);
    for (index, object) in objects.iter_mut().enumerate() {
        let name = format!("{format}.Object[{}]", index + 1);
        let mut first_target = None;
        let first_region = image.regions.len();
        let size = header.get(0x28);
        let mut tail_is_zero_filled = object.pages == 0;
        for i in 0..object.pages {
            let page_number = object.first_page + i;
            let at = map + page_number * stride;
            let record = reader.range(at, stride)?;
            let page = read_page(reader, header, at, loader_end, le_iterations.as_ref())?;
            let (kind, raw, defect) = match page.raw {
                Ok(raw) => (page.kind, raw, None),
                Err(error) => {
                    image.file_inventory.incomplete = true;
                    (INVALID, None, Some(error.to_string()))
                }
            };
            let memory = (object.size - i * size).min(size);
            let address = object.address + i * size;
            if matches!(kind, 0 | ZEROED) {
                let file = raw.unwrap_or(FileRange {
                    offset: record.offset,
                    len: 0,
                });
                if file.len != 0 {
                    first_target.get_or_insert(FileRange {
                        len: file.len.min(memory),
                        ..file
                    });
                }
                // A short legal page has a virtual zero-fill suffix.
                add_region(
                    reader,
                    image,
                    object.flags,
                    address,
                    memory,
                    file,
                    record,
                    format!("{name} page {}", i + 1),
                )?;
            }
            let encoding = match (header.layout, kind) {
                (Layout::Le, 1) => Some(Compression::LeIterated(size as u32)),
                (Layout::Lx, 1) => Some(Compression::LxIterated(size as u32)),
                (Layout::Lx, 5) => Some(Compression::LxExepack2(size as u32)),
                (Layout::Lx, 8) => Some(Compression::LxSixPack(size as u32)),
                _ => None,
            };
            if let Some(raw) = raw
                && encoding.is_some()
            {
                image.file_inventory.claim_independent(Ok(raw));
            }
            let packed = match (encoding, raw) {
                (Some(encoding), Some(payload)) if payload.len <= size => Some(CompressedSection {
                    index: page_number as usize + 1,
                    encoding,
                    section_header: object.header,
                    compression_header: record,
                    payload,
                    decoded_len: memory,
                    decoded_alignment: size,
                }),
                _ => None,
            };
            if let Some(packed) = packed {
                image.compressed_sections.push(packed);
            } else if !matches!(kind, 0 | INVALID | ZEROED) {
                image.file_inventory.incomplete = true;
            }
            let backing = match kind {
                0 => Some(PageBacking::Stored(raw)),
                ZEROED => Some(PageBacking::Stored(None)),
                _ => packed.map(PageBacking::Packed),
            };
            tail_is_zero_filled = backing.is_some();
            image.linear_pages.pages[page_number as usize] = backing.map(|backing| MappedPage {
                record,
                object: index,
                readable_run: 0,
                backing,
            });
            let expanded = packed.is_some();
            let state = match kind {
                0 => "stored page",
                1 if expanded => "iterated data; D opens the logical page",
                1 => "iterated data; no checked packed span",
                2 => "invalid page; no target",
                3 => "zero-fill; no file bytes",
                4 if matches!(header.layout, Layout::Lx) => "unused LX page kind; no target",
                4 => "LE range page interpretation unavailable",
                5 if expanded => "EXEPACK2 data; D opens the logical page",
                5 if matches!(header.layout, Layout::Lx) => "EXEPACK2 data; no checked packed span",
                8 if expanded => "OS/4 SixPack data; D opens the logical page",
                8 if matches!(header.layout, Layout::Lx) => {
                    "OS/4 SixPack data; no checked packed span"
                }
                _ => "unknown page attributes; no target",
            };
            let state = defect.as_deref().unwrap_or(state);
            reader.record(
                image,
                StructureRecord {
                    name: format!("{format}.Page[{}]", page_number + 1),
                    kind: StructureKind::Page,
                    record,
                    target: raw,
                    status: if expanded || matches!(kind, 0 | ZEROED) {
                        StructureStatus::Interpreted
                    } else {
                        StructureStatus::Unsupported
                    },
                    detail: format!(
                        "{name}+{:X}; linear {address:08X}+{memory:X}; {state}",
                        i * size
                    ),
                },
            )?;
        }
        let mut readable_run = 0;
        let first = object.first_page as usize;
        let count = object.pages as usize;
        if count != 0 {
            for page in image.linear_pages.pages[first..first + count]
                .iter_mut()
                .rev()
            {
                if let Some(page) = page {
                    readable_run += 1;
                    page.readable_run = readable_run;
                } else {
                    readable_run = 0;
                }
            }
        }
        let end = object.pages * size;
        if end < object.size && tail_is_zero_filled {
            add_region(
                reader,
                image,
                object.flags,
                object.address + end,
                object.size - end,
                FileRange {
                    offset: object.header.offset,
                    len: 0,
                },
                object.header,
                format!("{name} zero-fill tail"),
            )?;
        }
        object.regions = first_region..image.regions.len();
        reader.record(image, StructureRecord {
            name,
            kind: StructureKind::Segment,
            record: object.header,
            target: first_target,
            status: StructureStatus::Interpreted,
            detail: format!("preferred linear {:08X}+{:X}; flags {:08X}; {} page records; target is the first backed page", object.address, object.size, object.flags, object.pages),
        })?;
    }
    image
        .compressed_sections
        .sort_unstable_by_key(|page| page.index);
    Ok(())
}

#[allow(
    clippy::too_many_arguments,
    reason = "The executable region fields are kept explicit"
)]
fn add_region<S: ByteSource>(
    reader: &Reader<'_, S>,
    image: &mut Executable,
    flags: u64,
    address: u64,
    memory_size: u64,
    file: FileRange,
    header: FileRange,
    name: String,
) -> Result<(), FormatError> {
    reader.region(
        image,
        Region {
            name,
            file,
            address: VirtualAddress::new(address),
            memory_size,
            readable: flags & 1 != 0,
            writable: flags & 2 != 0,
            executable: flags & 4 != 0,
            header,
        },
    )
}

fn checked_target(image: &Executable, object: &Object, delta: u64, len: u64) -> Option<FileRange> {
    let end = delta.checked_add(len)?;
    if len == 0 || end > object.size {
        return None;
    }
    let address = object.address + delta;
    let end_va = object.address + end;
    let mut next = address;
    let mut file_start: Option<u64> = None;
    for region in &image.regions[object.regions.clone()] {
        let start = region.address.get();
        let limit = start + region.file.len.min(region.memory_size);
        if limit <= next {
            continue;
        }
        if start > next {
            return None;
        }
        let file = region.file.offset.get().checked_add(next - start)?;
        let origin = *file_start.get_or_insert(file);
        if origin.checked_add(next - address)? != file {
            return None;
        }
        next = limit.min(end_va);
        if next == end_va {
            break;
        }
    }
    if next != end_va
        || image.regions.iter().enumerate().any(|(index, other)| {
            !object.regions.contains(&index)
                && other.address.get() < end_va
                && address < other.address.get() + other.memory_size
        })
    {
        return None;
    }
    Some(FileRange {
        offset: crate::FileOffset::new(file_start?),
        len,
    })
}

fn logical_target(
    image: &Executable,
    object: &Object,
    delta: u64,
    len: u64,
) -> Option<LogicalLocation> {
    let map = &image.linear_pages;
    let object_page_size = map.size;
    let end = delta.checked_add(len)?;
    if len == 0 || end > object.size {
        return None;
    }
    let first = delta.checked_div(object_page_size)?;
    let last = (end - 1) / object_page_size;
    if first >= object.pages {
        return None;
    }
    let number = (object.first_page + first + 1) as usize;
    let page = map.pages.get(number - 1)?.as_ref()?;
    let offset = delta % object_page_size;
    if first == last {
        if !matches!(page.backing, PageBacking::Packed(_)) {
            return None;
        }
    } else if len > range::MAX_RANGE_BYTES
        || last.min(object.pages - 1) - first >= page.readable_run as u64
    {
        return None;
    }
    Some(LogicalLocation {
        section: number,
        offset: LogicalOffset::new(offset),
        len,
    })
}
