//! Read-only relocation records and source locations for LE/LX.

use super::*;
use crate::formats::{MAX_FORMAT_READ_BYTES, MAX_FORMAT_RECORDS, PointerRelocation};

const CHAIN_END: u16 = 0xfff;
const SOURCE_LIST: u8 = 0x20;
const CHAIN: u8 = 0x08;

pub(super) fn inspect(
    reader: &mut Reader<'_, impl ByteSource>,
    image: &mut Executable,
    header: &Header,
    objects: &[Object],
    entries: &BTreeMap<u64, LocalEntry>,
    loader_end: u64,
) -> Result<(), FormatError> {
    let pages = header.relative(0x68);
    let records = header.relative(0x6c);
    let end = pages + header.get(0x30);
    let page_count = logical_page_count(objects).unwrap_or(0);
    if header.get(0x68) == 0
        || pages < loader_end
        || pages + (page_count + 1) * 4 > records
        || records > end
    {
        return Err(reader.invalid("invalid linear executable fixup section", pages));
    }
    let data = header.get(0x80);
    if data != 0 && end > data {
        return Err(reader.invalid("linear executable fixup section overlaps data pages", pages));
    }
    reader.range(pages, end - pages)?;
    let records_end = [0x70, 0x78, 0x7c]
        .into_iter()
        .filter(|&field| header.get(field) != 0)
        .map(|field| header.relative(field))
        .fold(end, u64::min);
    if records_end < records {
        return Err(reader.invalid("fixup records overlap another table", records_end));
    }
    let mut offsets = Vec::with_capacity(page_count as usize + 1);
    for i in 0..=page_count {
        let at = pages + i * 4;
        let offset = dword(&reader.read::<4>(at)?, 0);
        if offset > records_end - records
            || (i == 0 && offset != 0)
            || offsets.last().is_some_and(|last| offset < *last)
        {
            return Err(reader.invalid("invalid linear executable fixup page offset", at));
        }
        offsets.push(offset);
    }
    // The logical page table may be sparse or ordered differently from the objects.
    let mut owners = vec![None; page_count as usize];
    for object in objects.iter().filter(|object| object.pages != 0) {
        let start = object.first_page as usize;
        owners[start..start + object.pages as usize].fill(Some(object));
    }
    let format = image.format;
    let page_size = header.get(0x28);
    let mut context = Context {
        objects,
        entries,
        budget: ChainBudget::default(),
        split_writes: Vec::new(),
    };
    for (index, pair) in offsets.windows(2).enumerate() {
        let page = index as u64;
        let name = format!("{format}.FixupPage[{}]", page + 1);
        let start = records + pair[0];
        let end = records + pair[1];
        let target = (start < end)
            .then(|| reader.range(start, end - start))
            .transpose()?;
        reader.record(
            image,
            StructureRecord {
                name: name.clone(),
                kind: StructureKind::DataDirectory,
                record: reader.range(pages + page * 4, 4)?,
                target,
                status: StructureStatus::Interpreted,
                detail: format!("fixup record offsets {:X}..{:X}", pair[0], pair[1]),
            },
        )?;
        let mut cursor = Cursor {
            table: Table { start, end },
            at: start,
        };
        let mut source_page = owners[index].map(|object| {
            let number = index + 1;
            let packed = image
                .compressed_sections
                .binary_search_by_key(&number, |section| section.index)
                .ok()
                .map(|index| PackedChainPage {
                    source: image.compressed_sections[index],
                    expanded: None,
                });
            SourcePage {
                object,
                base: (page - object.first_page) * page_size,
                size: page_size,
                packed,
            }
        });
        for index in 0.. {
            let start = cursor.at;
            if start == end {
                break;
            }
            let id = format!("{name}.Record[{index}]");
            match cursor.fixup(reader) {
                Ok(fixup) => context.record(
                    reader,
                    image,
                    id,
                    start..cursor.at,
                    source_page.as_mut(),
                    fixup,
                )?,
                Err(error @ (FormatError::Document(_) | FormatError::Limit { .. })) => {
                    return Err(error);
                }
                Err(error) => {
                    // The declared page boundary still locates the next page's records.
                    image.linear_fixups.incomplete = true;
                    reader.record(
                        image,
                        StructureRecord {
                            name: id,
                            kind: StructureKind::Relocation,
                            record: reader.range(start, end - start)?,
                            target: None,
                            status: StructureStatus::Unsupported,
                            detail: error.to_string(),
                        },
                    )?;
                    break;
                }
            }
        }
    }
    context.complete_split_writes(image);
    reader.record(
        image,
        StructureRecord {
            name: format!("{format}.FixupPageEnd"),
            kind: StructureKind::DataDirectory,
            record: reader.range(pages + page_count * 4, 4)?,
            target: None,
            status: StructureStatus::Interpreted,
            detail: "end of the fixup records".into(),
        },
    )
}

struct SourcePage<'a> {
    object: &'a Object,
    base: u64,
    size: u64,
    packed: Option<PackedChainPage>,
}

impl SourcePage<'_> {
    fn slot_delta(&self, offset: i16, width: u64) -> Option<u64> {
        let relative = i64::from(offset);
        if relative >= self.size as i64 || relative + width as i64 <= 0 {
            return None;
        }
        self.base.checked_add_signed(relative)
    }

    fn slot(&self, image: &Executable, offset: i16, width: u64) -> Option<FileRange> {
        checked_target(image, self.object, self.slot_delta(offset, width)?, width)
    }

    fn logical_slot(&self, image: &Executable, offset: i16, width: u64) -> Option<LogicalLocation> {
        logical_target(image, self.object, self.slot_delta(offset, width)?, width)
    }

    fn record_partial_write(
        &self,
        image: &mut Executable,
        offset: i16,
        width: u64,
        record: FileRange,
    ) {
        let Some(mut delta) = self.slot_delta(offset, width) else {
            image.linear_fixups.incomplete = true;
            return;
        };
        let end = delta + width;
        if end > self.object.size {
            image.linear_fixups.incomplete = true;
            return;
        }
        let mut stored = false;
        while delta < end {
            let page = delta / self.size;
            if page >= self.object.pages {
                break;
            }
            let in_page = delta % self.size;
            let len = (end - delta).min(self.size - in_page);
            let number = (self.object.first_page + page) as usize;
            match image.linear_pages.pages[number].map(|page| page.backing) {
                Some(PageBacking::Stored(Some(raw))) if in_page < raw.len => {
                    let source = FileRange {
                        offset: crate::FileOffset::new(raw.offset.get() + in_page),
                        len: len.min(raw.len - in_page),
                    };
                    record_write(image, source, record, RelocatedValue::RuntimeDependent);
                    stored = true;
                }
                None => image.linear_fixups.incomplete = true,
                _ => {}
            }
            delta += len;
        }
        // A split write can overlap an instruction or pointer without having
        // a complete physical span to publish as a relocation hit.
        image.pointer_relocations_incomplete |= stored;
    }

    fn chain_word(
        &mut self,
        reader: &mut Reader<'_, impl ByteSource>,
        image: &Executable,
        offset: u16,
        budget: &mut ChainBudget,
    ) -> Result<ChainWord, FormatError> {
        if let Some(packed) = &mut self.packed {
            return packed.word(reader, offset, budget);
        }
        let record = self.slot(image, offset as i16, 4).ok_or_else(|| {
            let at = self.object.header.offset.get() - reader.slice.offset.get();
            reader.invalid("linear fixup chain link has no stored source bytes", at)
        })?;
        let at = record.offset.get() - reader.slice.offset.get();
        Ok(ChainWord {
            record,
            logical: None,
            data: u32::from_le_bytes(reader.read::<4>(at)?),
        })
    }
}

struct PackedChainPage {
    source: CompressedSection,
    expanded: Option<Result<Vec<u8>, &'static str>>,
}

impl PackedChainPage {
    fn word(
        &mut self,
        reader: &mut Reader<'_, impl ByteSource>,
        offset: u16,
        budget: &mut ChainBudget,
    ) -> Result<ChainWord, FormatError> {
        let location = self.source.payload;
        let expanded = if let Some(ref expanded) = self.expanded {
            expanded
        } else {
            let size = self.source.decoded_alignment as usize;
            budget.expanded_bytes = budget
                .expanded_bytes
                .checked_add(size)
                .filter(|&total| total <= MAX_FORMAT_READ_BYTES)
                .ok_or(FormatError::Limit {
                    resource: "linear fixup decoded page bytes",
                    limit: MAX_FORMAT_READ_BYTES,
                })?;
            let mut input = vec![0; location.len as usize];
            let mut at = location.offset.get() - reader.slice.offset.get();
            for chunk in input.chunks_mut(crate::MAX_READ_BYTES) {
                reader.read_into(at, chunk)?;
                at += chunk.len() as u64;
            }
            self.expanded
                .insert(super::super::packed::expand(self.source, &input))
        };
        let at = location.offset.get() - reader.slice.offset.get();
        let expanded = expanded
            .as_ref()
            .map_err(|message| reader.invalid(message, at))?;
        let start = usize::from(offset);
        let bytes: [u8; 4] = expanded
            .get(start..)
            .and_then(|bytes| bytes.first_chunk().copied())
            .ok_or_else(|| reader.invalid("linear fixup chain link exceeds decoded page", at))?;
        Ok(ChainWord {
            record: location,
            logical: Some(LogicalLocation {
                section: self.source.index,
                offset: LogicalOffset::new(u64::from(offset)),
                len: 4,
            }),
            data: u32::from_le_bytes(bytes),
        })
    }
}

struct ChainWord {
    record: FileRange,
    logical: Option<LogicalLocation>,
    data: u32,
}

#[derive(Default)]
struct ChainBudget {
    steps: usize,
    expanded_bytes: usize,
}

struct Cursor {
    table: Table,
    at: u64,
}

impl Cursor {
    fn take<const N: usize>(
        &mut self,
        reader: &mut Reader<'_, impl ByteSource>,
    ) -> Result<[u8; N], FormatError> {
        let bytes = self.table.read::<N>(reader, self.at)?;
        self.at += N as u64;
        Ok(bytes)
    }

    fn small(
        &mut self,
        reader: &mut Reader<'_, impl ByteSource>,
        wide: bool,
    ) -> Result<u64, FormatError> {
        if wide {
            Ok(u64::from(u16::from_le_bytes(self.take(reader)?)))
        } else {
            Ok(u64::from(self.take::<1>(reader)?[0]))
        }
    }

    fn large(
        &mut self,
        reader: &mut Reader<'_, impl ByteSource>,
        wide: bool,
    ) -> Result<u64, FormatError> {
        if wide {
            Ok(u64::from(u32::from_le_bytes(self.take(reader)?)))
        } else {
            self.small(reader, true)
        }
    }

    fn source(&mut self, reader: &mut Reader<'_, impl ByteSource>) -> Result<Source, FormatError> {
        Ok(Source {
            at: self.at,
            offset: i16::from_le_bytes(self.take(reader)?),
        })
    }

    fn fixup(&mut self, reader: &mut Reader<'_, impl ByteSource>) -> Result<Fixup, FormatError> {
        let at = self.at;
        let [source, flags] = self.take(reader)?;
        let kind = source & 0x0f;
        let width = match kind {
            0 => 1,
            2 | 5 => 2,
            3 | 7 | 8 => 4,
            6 => 6,
            _ => return Err(reader.invalid("unknown linear fixup source encoding", at)),
        };
        let list = source & SOURCE_LIST != 0;
        let chain = flags & CHAIN != 0;
        let target_kind = flags & 3;
        let is_alias = source & 0x10 != 0;
        if source & 0xc0 != 0
            || (is_alias && !matches!(kind, 2 | 3 | 6))
            || (chain && (kind != 7 || list || !matches!(target_kind, 0 | 3)))
        {
            return Err(reader.invalid("unsupported linear fixup flag combination", at));
        }
        let mut sources = Vec::new();
        let count = if list {
            let n = self.take::<1>(reader)?[0];
            if n == 0 {
                return Err(reader.invalid("empty linear fixup source list", at));
            }
            n
        } else {
            sources.push(self.source(reader)?);
            0
        };
        let index = self.small(reader, flags & 0x40 != 0)?;
        let wide = flags & 0x10 != 0;
        let target = match target_kind {
            0 if kind == 2 => Target::Object(index, None),
            0 => Target::Object(index, Some(self.large(reader, wide)?)),
            1 if flags & 0x80 != 0 => Target::Ordinal(index, self.small(reader, false)?),
            1 => Target::Ordinal(index, self.large(reader, wide)?),
            2 => Target::Name(index, self.large(reader, wide)?),
            _ => Target::Entry(index),
        };
        let additive = if flags & 4 != 0 {
            self.large(reader, flags & 0x20 != 0)?
        } else {
            0
        };
        for _ in 0..count {
            sources.push(self.source(reader)?);
        }
        Ok(Fixup {
            kind,
            width,
            flags,
            is_alias,
            chain,
            target,
            additive,
            sources,
        })
    }
}

struct Source {
    at: u64,
    offset: i16,
}

#[derive(Clone, Copy, Eq, PartialEq)]
enum Target {
    Object(u64, Option<u64>),
    Ordinal(u64, u64),
    Name(u64, u64),
    Entry(u64),
}

struct Fixup {
    kind: u8,
    width: u64,
    flags: u8,
    is_alias: bool,
    chain: bool,
    target: Target,
    additive: u64,
    sources: Vec<Source>,
}

struct Context<'a> {
    objects: &'a [Object],
    entries: &'a BTreeMap<u64, LocalEntry>,
    budget: ChainBudget,
    split_writes: Vec<SplitWrite>,
}

struct SplitWrite {
    source: (u64, u64),
    first_page: bool,
    target: Target,
    relocation: usize,
    value: RelocatedValue,
}

impl Context<'_> {
    fn complete_split_writes(&mut self, image: &mut Executable) {
        self.split_writes.sort_unstable_by_key(|write| write.source);
        for group in self.split_writes.chunk_by(|a, b| a.source == b.source) {
            let [a, b] = group else {
                image.pointer_relocations_incomplete = true;
                continue;
            };
            let (origin, continuation) = if a.first_page { (a, b) } else { (b, a) };
            if !origin.first_page
                || continuation.first_page
                || origin.value != continuation.value
                || origin.target != continuation.target
                || image.pointer_relocations[origin.relocation].source
                    != image.pointer_relocations[continuation.relocation].source
            {
                image.pointer_relocations_incomplete = true;
                continue;
            }
            // Both page-table rows remain inspectable. Publish a single hit
            // with the origin record, which the shared finalizer deduplicates
            // before checking conflicts with any other loader writes.
            let origin_record = PointerRelocation {
                value: origin.value,
                ..image.pointer_relocations[origin.relocation]
            };
            image.pointer_relocations[origin.relocation] = origin_record;
            image.pointer_relocations[continuation.relocation] = origin_record;
        }
    }

    fn record(
        &mut self,
        reader: &mut Reader<'_, impl ByteSource>,
        image: &mut Executable,
        id: String,
        span: std::ops::Range<u64>,
        mut page: Option<&mut SourcePage<'_>>,
        fixup: Fixup,
    ) -> Result<(), FormatError> {
        let (local, description) = match fixup.target {
            Target::Object(id, Some(offset)) => {
                (Some((id, offset)), format!("object {id}:{offset:X}"))
            }
            Target::Object(id, None) => (None, format!("selector for object {id}")),
            Target::Ordinal(module, ordinal) => (
                None,
                format!("unresolved external module {module} ordinal {ordinal}"),
            ),
            Target::Name(module, offset) => (
                None,
                format!("unresolved external module {module} procedure-name offset {offset:X}"),
            ),
            Target::Entry(ordinal) => (
                self.entries
                    .get(&ordinal)
                    .map(|row| (row.object, row.offset)),
                format!("entry ordinal {ordinal}"),
            ),
        };
        let local = local.and_then(|(id, offset)| {
            let object = self.objects.get(id.checked_sub(1)? as usize)?;
            let offset = offset.checked_add(fixup.additive)?;
            if fixup.is_alias && offset >= 0x10000 {
                return None;
            }
            Some((object, offset))
        });
        let mut target =
            local.and_then(|(object, offset)| checked_target(image, object, offset, 1));
        let parent = reader.range(span.start, span.end - span.start)?;
        let mut detail = format!(
            "source type {:02X}, flags {:02X}; {description}",
            fixup.kind, fixup.flags
        );
        if fixup.is_alias {
            detail.push_str("; 16-bit alias requested");
        }
        if fixup.additive != 0 {
            detail.push_str(&format!("; addend {:X}", fixup.additive));
        }
        let mut status = StructureStatus::Interpreted;
        let mut links = Vec::new();
        if fixup.chain
            && let Some(source) = fixup.sources.first()
        {
            match chain_rows(
                reader,
                image,
                &id,
                page.as_deref_mut(),
                source.offset,
                local,
                &mut self.budget,
            ) {
                Ok(rows) => links = rows,
                Err(error @ (FormatError::Document(_) | FormatError::Limit { .. })) => {
                    return Err(error);
                }
                Err(error) => {
                    image.linear_fixups.incomplete = true;
                    target = None;
                    status = StructureStatus::Unsupported;
                    detail.push_str(&format!("; {error}"));
                }
            }
        }
        let logical = (status == StructureStatus::Interpreted)
            .then_some(local)
            .flatten()
            .and_then(|(object, offset)| logical_target(image, object, offset, 1));
        record_targeted(
            reader,
            image,
            StructureRecord {
                name: id.clone(),
                kind: StructureKind::Relocation,
                record: parent,
                target,
                status,
                detail,
            },
            logical,
        )?;
        for (index, source) in fixup.sources.iter().enumerate() {
            let source_span = page
                .as_ref()
                .and_then(|page| page.slot(image, source.offset, fixup.width));
            let logical = page
                .as_ref()
                .filter(|_| source_span.is_none())
                .and_then(|page| page.logical_slot(image, source.offset, fixup.width));
            if !fixup.chain {
                match (page.as_deref(), source_span) {
                    (Some(page), Some(span)) => {
                        let intended = (matches!(fixup.kind, 7 | 8) && fixup.flags & 4 == 0)
                            .then_some(target)
                            .flatten();
                        let mut value = preferred_write(image, span, intended, fixup.kind == 8);
                        let first_page = source.offset >= 0;
                        if !first_page || source.offset as u64 + fixup.width > page.size {
                            if value != RelocatedValue::RuntimeDependent {
                                if fixup.width <= page.size
                                    && let Some(delta) = page.slot_delta(source.offset, fixup.width)
                                {
                                    self.split_writes.push(SplitWrite {
                                        source: (page.object.first_page, delta),
                                        first_page,
                                        target: fixup.target,
                                        relocation: image.pointer_relocations.len(),
                                        value,
                                    });
                                } else {
                                    image.pointer_relocations_incomplete = true;
                                }
                            }
                            value = RelocatedValue::RuntimeDependent;
                        }
                        record_write(image, span, parent, value);
                    }
                    (Some(page), None) => {
                        page.record_partial_write(image, source.offset, fixup.width, parent);
                    }
                    (None, _) => image.linear_fixups.incomplete = true,
                }
            }
            record_targeted(
                reader,
                image,
                StructureRecord {
                    name: format!("{id}.Source[{index}]"),
                    kind: StructureKind::Relocation,
                    record: reader.range(source.at, 2)?,
                    target: source_span,
                    status: StructureStatus::Interpreted,
                    detail: format!(
                        "page-relative offset {:+}, {} bytes",
                        source.offset, fixup.width
                    ),
                },
                logical,
            )?;
        }
        for link in links {
            if link.logical_record.is_none() {
                let preferred = (fixup.flags & 4 == 0)
                    .then_some(link.record.target)
                    .flatten();
                let value = preferred_write(image, link.record.record, preferred, false);
                record_write(image, link.record.record, parent, value);
            }
            let index = image.records.len();
            record_targeted(reader, image, link.record, link.logical_target)?;
            if let Some(source) = link.logical_record {
                image.logical_records.insert(index, source);
            }
        }
        Ok(())
    }
}

fn preferred_write(
    image: &Executable,
    source: FileRange,
    target: Option<FileRange>,
    relative: bool,
) -> RelocatedValue {
    let start = source.offset.get();
    target
        .and_then(|target| image.unique_file_to_va(target.offset).ok())
        .filter(|_| {
            let Ok(address) = image.unique_file_to_va(source.offset) else {
                return false;
            };
            (1..source.len).all(|delta| {
                let offset = crate::FileOffset::new(start + delta);
                image
                    .unique_file_to_va(offset)
                    .ok()
                    .map(VirtualAddress::get)
                    == address.get().checked_add(delta)
            })
        })
        .map_or(RelocatedValue::RuntimeDependent, |address| {
            if relative {
                RelocatedValue::RelativePreferred(address)
            } else {
                RelocatedValue::Preferred(address)
            }
        })
}

fn record_write(
    image: &mut Executable,
    source: FileRange,
    record: FileRange,
    value: RelocatedValue,
) {
    let start = source.offset.get();
    image.linear_fixups.spans.push(start..start + source.len);
    image.pointer_relocations.push(PointerRelocation {
        source,
        record,
        value,
    });
}

struct ChainLink {
    record: StructureRecord,
    logical_record: Option<LogicalLocation>,
    logical_target: Option<LogicalLocation>,
}

fn chain_rows(
    reader: &mut Reader<'_, impl ByteSource>,
    image: &Executable,
    id: &str,
    page: Option<&mut SourcePage<'_>>,
    first_offset: i16,
    local: Option<(&Object, u64)>,
    budget: &mut ChainBudget,
) -> Result<Vec<ChainLink>, FormatError> {
    let here = page.as_ref().map_or(0, |page| {
        page.object
            .header
            .offset
            .get()
            .saturating_sub(reader.slice.offset.get())
    });
    let (Some(page), Some((object, delta))) = (page, local) else {
        return Err(reader.invalid(
            "fixup chain needs a known source page and local target",
            here,
        ));
    };
    let mut offset = u16::try_from(first_offset)
        .map_err(|_| reader.invalid("negative fixup chain start", here))?;
    // Distinguish the start of a visited link from its three remaining bytes.
    const LINK_START: u8 = 2;
    let mut visited = [0; CHAIN_END as usize + 3];
    let mut rows = Vec::new();
    let mut first_low = None;
    loop {
        if offset >= CHAIN_END || u64::from(offset) + 4 > page.size {
            return Err(reader.invalid("linear fixup chain has an out-of-page link", here));
        }
        let occupied = &mut visited[usize::from(offset)..][..4];
        if occupied[0] == LINK_START {
            return Err(reader.invalid("cycle in linear fixup chain", here));
        }
        if occupied.iter().any(|&byte| byte != 0) {
            return Err(reader.invalid("overlapping links in linear fixup chain", here));
        }
        occupied.fill(1);
        occupied[0] = LINK_START;
        if budget.steps == MAX_FORMAT_ENTRIES {
            return Err(FormatError::Limit {
                resource: "linear fixup chain steps",
                limit: MAX_FORMAT_ENTRIES,
            });
        }
        budget.steps += 1;
        if image.records.len() + rows.len() + 2 >= MAX_FORMAT_RECORDS {
            return Err(FormatError::Limit {
                resource: "linear fixup chain rows",
                limit: MAX_FORMAT_RECORDS,
            });
        }
        let ChainWord {
            record,
            logical,
            data,
        } = page.chain_word(reader, image, offset, budget)?;
        let low = i64::from(data & 0xfffff);
        let delta = delta
            .checked_add_signed(low - *first_low.get_or_insert(low))
            .filter(|&offset| offset < object.size)
            .ok_or_else(|| reader.invalid("linear fixup chain target exceeds its object", here))?;
        let target = checked_target(image, object, delta, 1);
        rows.push(ChainLink {
            record: StructureRecord {
                name: format!("{id}.Link[{}]", rows.len()),
                kind: StructureKind::Relocation,
                record,
                target,
                status: StructureStatus::Interpreted,
                detail: format!("page-relative source {offset:03X}; chain target offset {delta:X}"),
            },
            logical_record: logical,
            logical_target: logical_target(image, object, delta, 1),
        });
        offset = (data >> 20) as u16;
        if offset == CHAIN_END {
            return Ok(rows);
        }
    }
}
