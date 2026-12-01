//! Read-only relocation records and source locations for LE/LX.

use super::*;
use crate::formats::MAX_FORMAT_RECORDS;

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
        chain_steps: 0,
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
                    owners[page as usize].map(|object| SourcePage {
                        object,
                        base: (page - object.first_page) * page_size,
                        size: page_size,
                    }),
                    fixup,
                )?,
                Err(error @ (FormatError::Document(_) | FormatError::Limit { .. })) => {
                    return Err(error);
                }
                Err(error) => {
                    // The declared page boundary still locates the next page's records.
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

#[derive(Clone, Copy)]
struct SourcePage<'a> {
    object: &'a Object,
    base: u64,
    size: u64,
}

impl SourcePage<'_> {
    fn slot_delta(self, offset: i16, width: u64) -> Option<u64> {
        let relative = i64::from(offset);
        if relative >= self.size as i64 || relative + width as i64 <= 0 {
            return None;
        }
        self.base.checked_add_signed(relative)
    }

    fn slot(self, image: &Executable, offset: i16, width: u64) -> Option<FileRange> {
        checked_target(image, self.object, self.slot_delta(offset, width)?, width)
    }

    fn logical_slot(self, image: &Executable, offset: i16, width: u64) -> Option<LogicalLocation> {
        logical_target(image, self.object, self.slot_delta(offset, width)?, width)
    }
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

#[derive(Clone, Copy)]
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
    chain_steps: usize,
}

impl Context<'_> {
    fn record(
        &mut self,
        reader: &mut Reader<'_, impl ByteSource>,
        image: &mut Executable,
        id: String,
        span: std::ops::Range<u64>,
        page: Option<SourcePage<'_>>,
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
                page,
                source.offset,
                local,
                &mut self.chain_steps,
            ) {
                Ok(rows) => links = rows,
                Err(error @ (FormatError::Document(_) | FormatError::Limit { .. })) => {
                    return Err(error);
                }
                Err(error) => {
                    target = None;
                    status = StructureStatus::Unsupported;
                    detail.push_str(&format!("; {error}"));
                }
            }
        }
        let logical = (!fixup.chain)
            .then_some(local)
            .flatten()
            .and_then(|(object, offset)| logical_target(image, object, offset, 1));
        record_targeted(
            reader,
            image,
            StructureRecord {
                name: id.clone(),
                kind: StructureKind::Relocation,
                record: reader.range(span.start, span.end - span.start)?,
                target,
                status,
                detail,
            },
            logical,
        )?;
        for (index, source) in fixup.sources.iter().enumerate() {
            let target = page.and_then(|page| page.slot(image, source.offset, fixup.width));
            let logical =
                page.and_then(|page| page.logical_slot(image, source.offset, fixup.width));
            record_targeted(
                reader,
                image,
                StructureRecord {
                    name: format!("{id}.Source[{index}]"),
                    kind: StructureKind::Relocation,
                    record: reader.range(source.at, 2)?,
                    target,
                    status: StructureStatus::Interpreted,
                    detail: format!(
                        "page-relative offset {:+}, {} bytes",
                        source.offset, fixup.width
                    ),
                },
                logical,
            )?;
        }
        for row in links {
            reader.record(image, row)?;
        }
        Ok(())
    }
}

fn chain_rows(
    reader: &mut Reader<'_, impl ByteSource>,
    image: &Executable,
    id: &str,
    page: Option<SourcePage<'_>>,
    first_offset: i16,
    local: Option<(&Object, u64)>,
    chain_steps: &mut usize,
) -> Result<Vec<StructureRecord>, FormatError> {
    let here = page.map_or(0, |page| {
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
    let mut visited = [false; CHAIN_END as usize];
    let mut rows = Vec::new();
    let mut first_low = None;
    loop {
        if offset >= CHAIN_END || u64::from(offset) + 4 > page.size {
            return Err(reader.invalid("linear fixup chain has an out-of-page link", here));
        }
        if std::mem::replace(&mut visited[usize::from(offset)], true) {
            return Err(reader.invalid("cycle in linear fixup chain", here));
        }
        if *chain_steps == MAX_FORMAT_ENTRIES {
            return Err(FormatError::Limit {
                resource: "linear fixup chain steps",
                limit: MAX_FORMAT_ENTRIES,
            });
        }
        *chain_steps += 1;
        if image.records.len() + rows.len() + 2 >= MAX_FORMAT_RECORDS {
            return Err(FormatError::Limit {
                resource: "linear fixup chain rows",
                limit: MAX_FORMAT_RECORDS,
            });
        }
        let record = page.slot(image, offset as i16, 4).ok_or_else(|| {
            reader.invalid("linear fixup chain link has no stored source bytes", here)
        })?;
        let at = record.offset.get() - reader.slice.offset.get();
        let data = u32::from_le_bytes(reader.read::<4>(at)?);
        let low = i64::from(data & 0xfffff);
        let delta = delta.checked_add_signed(low - *first_low.get_or_insert(low));
        let target = delta.and_then(|offset| checked_target(image, object, offset, 1));
        rows.push(StructureRecord {
            name: format!("{id}.Link[{}]", rows.len()),
            kind: StructureKind::Relocation,
            record,
            target,
            status: StructureStatus::Interpreted,
            detail: format!(
                "page-relative source {offset:03X}; chain target offset {}",
                delta.map_or_else(
                    || "outside target object".into(),
                    |delta| format!("{delta:X}")
                )
            ),
        });
        offset = (data >> 20) as u16;
        if offset == CHAIN_END {
            return Ok(rows);
        }
    }
}
