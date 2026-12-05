//! Relocation records and checked source sites in stored and iterated NE segments.

use std::collections::BTreeSet;

use super::{Entries, Table, imported_name, segment_entry, self_loading::SelfLoader, word};
use crate::ByteSource;
use crate::formats::compressed::{LogicalLocation, LogicalOffset};
use crate::formats::ne::{NeFixupSite, NeFixupTarget, SEGMENT_RELOCATIONS};
use crate::formats::{
    Executable, FileRange, FormatError, MAX_FORMAT_ENTRIES, MAX_FORMAT_RECORDS, Reader,
    StructureKind, StructureRecord, StructureStatus,
};

const ADDITIVE: u8 = 0x04;
const END_OF_CHAIN: u16 = 0xffff;

pub(super) fn inspect(
    reader: &mut Reader<'_, impl ByteSource>,
    image: &mut Executable,
    entries: &Entries,
    modules: &[Option<String>],
    import_names: Option<Table>,
    nonresident_names: Option<Table>,
    self_loader: Option<&mut SelfLoader>,
) -> Result<(), FormatError> {
    if image
        .ne_segments()
        .iter()
        .all(|segment| segment.flags & SEGMENT_RELOCATIONS == 0)
    {
        return Ok(());
    }
    let image_start = reader.slice.offset.get();
    let mut boundaries: Vec<_> = image
        .regions
        .iter()
        .map(|region| region.file.offset.get())
        .chain(
            image
                .records
                .iter()
                .filter(|row| row.kind == StructureKind::ResourceData)
                .filter_map(|row| row.target.map(|target| target.offset.get())),
        )
        .filter_map(|offset| offset.checked_sub(image_start))
        .collect();
    if let Some(table) = nonresident_names {
        boundaries.push(table.start);
    }
    boundaries.push(reader.slice.len);
    boundaries.sort_unstable();

    let mut context = Fixups {
        entries,
        modules,
        import_names,
        name_records: BTreeSet::new(),
        steps: 0,
        sites: Vec::new(),
        sites_complete: true,
        self_loader,
    };
    let mut invalid = None;
    for index in 0..image.ne_segments().len() {
        if image.ne_segments()[index].flags & SEGMENT_RELOCATIONS == 0 {
            continue;
        }
        let region = &image.regions[index];
        let at = region.header.offset.get() - image_start + 4;
        let segment = index + 1;
        let descriptor = image.ne_segments()[index];
        let decoded = descriptor
            .is_iterated()
            .then(|| {
                image
                    .compressed_sections
                    .iter()
                    .find(|source| source.index == segment)
                    .copied()
            })
            .flatten();
        let file = descriptor
            .stored()
            .filter(|_| !descriptor.is_iterated() || decoded.is_some());
        let Some(file) = file else {
            image.pointer_relocations_incomplete = true;
            image.file_inventory.incomplete = true;
            let description = if descriptor.is_iterated() {
                "fixup stream without validated NE iteration data"
            } else {
                "fixup stream without stored segment data"
            };
            reader.record(
                image,
                StructureRecord {
                    name: format!("Segment {segment} fixups"),
                    kind: StructureKind::Relocation,
                    record: reader.range(at, 2)?,
                    target: None,
                    status: StructureStatus::Unsupported,
                    detail: description.into(),
                },
            )?;
            continue;
        };
        let start = file.offset.get() - image_start;
        let limit = boundaries.partition_point(|&offset| offset <= start);
        let table = Table {
            start: start + file.len,
            end: boundaries[limit],
        };
        let expanded;
        let source = if let Some(decoded) = decoded {
            let input = super::super::read_iterated(reader, file)?;
            expanded = super::super::iterated::expand(&input, decoded.decoded_len as usize)
                .map_err(|message| reader.invalid(message, start))?;
            Source::Iterated {
                stored: file,
                segment,
                bytes: &expanded,
            }
        } else {
            Source::File(Table {
                start,
                end: table.start,
            })
        };
        context.sites.clear();
        context.sites_complete = true;
        match context.segment(reader, image, segment, table, source) {
            Ok(()) if context.sites_complete => {
                context
                    .sites
                    .sort_unstable_by_key(|site| site.source.offset);
                image
                    .ne_fixup_sites
                    .insert(segment as u16, std::mem::take(&mut context.sites));
            }
            Ok(()) => image.pointer_relocations_incomplete = true,
            Err(error @ (FormatError::Document(_) | FormatError::Limit { .. })) => {
                return Err(error);
            }
            Err(error) => {
                invalid.get_or_insert(error);
            }
        }
    }
    invalid.map_or(Ok(()), Err)
}

#[derive(Clone, Copy)]
enum Source<'a> {
    File(Table),
    Iterated {
        stored: FileRange,
        segment: usize,
        bytes: &'a [u8],
    },
}

struct Site {
    storage: FileRange,
    logical: Option<LogicalLocation>,
}

impl Source<'_> {
    fn diagnostic_offset(self, reader: &Reader<'_, impl ByteSource>, offset: u16) -> u64 {
        match self {
            Self::File(table) => table.start + u64::from(offset),
            Self::Iterated { stored, .. } => stored.offset.get() - reader.slice.offset.get(),
        }
    }

    fn site(
        self,
        reader: &Reader<'_, impl ByteSource>,
        offset: u16,
        width: u64,
    ) -> Result<Site, FormatError> {
        match self {
            Self::File(table) => Ok(Site {
                storage: table.range(reader, table.start + u64::from(offset), width)?,
                logical: None,
            }),
            Self::Iterated {
                stored,
                segment,
                bytes,
            } => {
                let offset = u64::from(offset);
                if offset + width > bytes.len() as u64 {
                    return Err(reader.invalid(
                        "NE fixup source exceeds the decoded segment",
                        self.diagnostic_offset(reader, 0),
                    ));
                }
                Ok(Site {
                    storage: stored,
                    logical: Some(LogicalLocation {
                        section: segment,
                        offset: LogicalOffset::new(offset),
                        len: width,
                    }),
                })
            }
        }
    }

    fn link(
        self,
        reader: &mut Reader<'_, impl ByteSource>,
        offset: u16,
    ) -> Result<u16, FormatError> {
        match self {
            Self::File(table) => Ok(u16::from_le_bytes(
                table.read(reader, table.start + u64::from(offset))?,
            )),
            Self::Iterated { bytes, .. } => {
                let start = usize::from(offset);
                let bytes = bytes.get(start..start + 2).ok_or_else(|| {
                    reader.invalid(
                        "NE fixup link exceeds the decoded segment",
                        self.diagnostic_offset(reader, 0),
                    )
                })?;
                Ok(u16::from_le_bytes([bytes[0], bytes[1]]))
            }
        }
    }
}

struct Fixups<'a> {
    entries: &'a Entries,
    modules: &'a [Option<String>],
    import_names: Option<Table>,
    name_records: BTreeSet<u64>,
    steps: usize,
    sites: Vec<NeFixupSite>,
    sites_complete: bool,
    self_loader: Option<&'a mut SelfLoader>,
}

struct Target {
    detail: String,
    range: Option<FileRange>,
    logical: Option<LogicalLocation>,
    status: StructureStatus,
    import_name: Option<(String, FileRange)>,
}

impl Fixups<'_> {
    fn segment(
        &mut self,
        reader: &mut Reader<'_, impl ByteSource>,
        image: &mut Executable,
        segment: usize,
        table: Table,
        source: Source<'_>,
    ) -> Result<(), FormatError> {
        const ROW_SIZE: u64 = 8;
        let count = usize::from(u16::from_le_bytes(table.read(reader, table.start)?));
        let records = table.start + 2;
        let extent = reader
            .table(records, count, ROW_SIZE)
            .and_then(|()| table.range(reader, records, (count as u64) * ROW_SIZE));
        let count_word = table.range(reader, table.start, 2)?;
        match &extent {
            Ok(range) => image.file_inventory.claim_independent(Ok(FileRange {
                offset: count_word.offset,
                len: count_word.len + range.len,
            })),
            Err(_) => {
                image.file_inventory.claim_independent(Ok(count_word));
                image.file_inventory.incomplete = true;
            }
        }
        let (target, status, detail) = match &extent {
            Ok(range) => (
                (count != 0).then_some(*range),
                StructureStatus::Interpreted,
                format!("{count} relocation record(s)"),
            ),
            Err(error) => (
                None,
                StructureStatus::Unsupported,
                format!("{count} relocation record(s), {error}"),
            ),
        };
        reader.record(
            image,
            StructureRecord {
                name: format!("Segment {segment} fixups"),
                kind: StructureKind::DataDirectory,
                record: count_word,
                target,
                status,
                detail,
            },
        )?;
        extent?;
        for index in 0..count {
            let at = records + (index as u64) * ROW_SIZE;
            let bytes = table.read::<8>(reader, at)?;
            let name = format!("NE.Fixup[{segment}:{}]", index + 1);
            let record = table.range(reader, at, ROW_SIZE)?;
            self.record(reader, image, source, name, record, bytes)?;
        }
        Ok(())
    }

    fn record(
        &mut self,
        reader: &mut Reader<'_, impl ByteSource>,
        image: &mut Executable,
        source: Source<'_>,
        name: String,
        record: FileRange,
        bytes: [u8; 8],
    ) -> Result<(), FormatError> {
        let at = record.offset.get() - reader.slice.offset.get();
        let mut row = StructureRecord {
            name,
            kind: StructureKind::Relocation,
            record,
            target: None,
            status: StructureStatus::Unsupported,
            detail: String::new(),
        };
        let (width, source_kind) = match bytes[0] {
            0 => (1, "low byte"),
            2 => (2, "selector"),
            3 => (4, "far pointer 16:16"),
            5 => (2, "offset16"),
            11 => (6, "far pointer 16:32"),
            13 => (4, "offset32"),
            other => {
                self.sites_complete = false;
                row.detail = format!("unsupported source type {other:02X}");
                return reader.record(image, row);
            }
        };
        let flags = bytes[1];
        if flags & !0x07 != 0 {
            self.sites_complete = false;
            row.detail = format!("unsupported relocation flags {flags:02X}");
            return reader.record(image, row);
        }
        let additive = flags & ADDITIVE != 0;
        let start = word(&bytes, 2);
        let fields = format!("{source_kind}, source {start:04X}");
        let target = match self.target(reader, image, at, &bytes) {
            Ok(target) => target,
            Err(error @ (FormatError::Document(_) | FormatError::Limit { .. })) => {
                return Err(error);
            }
            Err(error) => {
                self.sites_complete = false;
                row.detail = format!("{fields}, {error}");
                return reader.record(image, row);
            }
        };
        let sites = match self.source_sites(reader, source, start, width, additive) {
            Ok(sites) => sites,
            Err(error @ FormatError::Document(_)) => return Err(error),
            Err(error) => {
                self.sites_complete = false;
                row.detail = format!("{fields}, {error}");
                reader.record(image, row)?;
                return if matches!(error, FormatError::Limit { .. }) {
                    Err(error)
                } else {
                    Ok(())
                };
            }
        };
        let new_name = target
            .import_name
            .filter(|(_, range)| !self.name_records.contains(&range.offset.get()));
        let needed = 1 + sites.len() + usize::from(new_name.is_some());
        if image.records.len() + needed > MAX_FORMAT_RECORDS {
            let error = FormatError::Limit {
                resource: "NE fixup records and sources",
                limit: MAX_FORMAT_RECORDS,
            };
            row.detail = format!("{fields}, {error}");
            reader.record(image, row)?;
            return Err(error);
        }
        let origin = if additive { "additive" } else { "chain" };
        row.target = target.range;
        row.status = target.status;
        row.detail = format!(
            "{fields}, {origin}, {} source site(s), {}",
            sites.len(),
            target.detail
        );
        let source_name = row.name.clone();
        let record_index = image.records.len();
        reader.record(image, row)?;
        if let Some(logical) = target.logical {
            image.logical_targets.insert(record_index, logical);
        }
        for (index, site) in sites.into_iter().enumerate() {
            if site.logical.is_none() {
                let fixup_target = match (bytes[0], flags, target.range) {
                    (3 | 11, 0, Some(range)) => Some(NeFixupTarget::Far(range.offset)),
                    (5 | 13, 0, Some(range)) => Some(NeFixupTarget::Offset(range.offset)),
                    // The module and ordinal have already passed target validation.
                    (3 | 11, 1, None) => Some(NeFixupTarget::ImportOrdinal {
                        module: word(&bytes, 4),
                        ordinal: word(&bytes, 6),
                    }),
                    _ => None,
                };
                self.sites.push(NeFixupSite {
                    source: FileRange {
                        len: width,
                        ..site.storage
                    },
                    record,
                    target: fixup_target,
                });
            }
            if let Some(loader) = &mut self.self_loader {
                loader.observe_fixup(
                    site.storage,
                    (bytes[0] == 3 && flags & 3 == 0)
                        .then_some(target.range)
                        .flatten(),
                    additive,
                );
            }
            let record_index = image.records.len();
            reader.record(
                image,
                StructureRecord {
                    name: format!("{source_name}.Source[{}]", index + 1),
                    kind: StructureKind::Relocation,
                    record: site.storage,
                    target: target.range,
                    status: target.status,
                    detail: format!(
                        "{source_kind}, {}, {}",
                        match (site.logical.is_some(), additive) {
                            (true, true) => "decoded addend",
                            (true, false) => "decoded chain link",
                            (false, true) => "stored addend",
                            (false, false) => "stored chain link",
                        },
                        target.detail
                    ),
                },
            )?;
            if let Some(logical) = site.logical {
                image.logical_records.insert(record_index, logical);
            }
            if let Some(logical) = target.logical {
                image.logical_targets.insert(record_index, logical);
            }
        }
        if let Some((name, record)) = new_name {
            self.name_records.insert(record.offset.get());
            image.file_inventory.claim(Ok(record));
            reader.record(
                image,
                StructureRecord {
                    name: format!("ImportedName {name}"),
                    kind: StructureKind::Import,
                    record,
                    target: None,
                    status: StructureStatus::Interpreted,
                    detail: "Counted procedure name, external destination unresolved".into(),
                },
            )?;
        }
        Ok(())
    }

    fn target(
        &self,
        reader: &mut Reader<'_, impl ByteSource>,
        image: &Executable,
        at: u64,
        bytes: &[u8; 8],
    ) -> Result<Target, FormatError> {
        let first = word(bytes, 4);
        let second = word(bytes, 6);
        let kind = bytes[1] & 3;
        if kind == 3 {
            let symbols = match (image.ne.and_then(|header| header.target_os), first, second) {
                (Some(2), 1, 0) => "FIARQQ / FJARQQ",
                (Some(2), 2, 0) => "FISRQQ / FJSRQQ",
                (Some(2), 3, 0) => "FICRQQ / FJCRQQ",
                (Some(2), 4, 0) => "FIERQQ",
                (Some(2), 5, 0) => "FIDRQQ",
                (Some(2), 6, 0) => "FIWRQQ",
                _ => return Err(reader.invalid("unsupported operating-system-specific fixup", at)),
            };
            return Ok(Target {
                detail: format!(
                    "Win16 floating-point OS fixup {first:04X} ({symbols}), runtime only"
                ),
                range: None,
                logical: None,
                status: StructureStatus::Interpreted,
                import_name: None,
            });
        }
        if kind == 0 {
            if bytes[5] != 0 {
                return Err(reader.invalid("NE internal fixup has a nonzero reserved byte", at));
            }
            let (detail, range, logical, status) = if bytes[4] == 0xff {
                let index = usize::from(second)
                    .checked_sub(1)
                    .and_then(|index| self.entries.get(index).copied().flatten())
                    .ok_or_else(|| reader.invalid("invalid NE fixup entry ordinal", at))?;
                let row = &image.records[index];
                (
                    format!("entry #{second}, {}", row.detail),
                    row.target,
                    image.logical_target(index),
                    row.status,
                )
            } else {
                segment_entry(image, bytes[4], second)
            };
            return Ok(Target {
                detail,
                range,
                logical,
                status,
                import_name: None,
            });
        }
        let module = usize::from(first)
            .checked_sub(1)
            .and_then(|index| self.modules.get(index))
            .ok_or_else(|| reader.invalid("invalid NE fixup module ordinal", at))?;
        let module = module
            .as_deref()
            .ok_or_else(|| reader.invalid("NE fixup module name is unavailable", at))?;
        let import_name = if kind == 2 {
            let names = self
                .import_names
                .ok_or_else(|| reader.invalid("missing NE imported name table", at))?;
            Some(imported_name(reader, names, second)?)
        } else {
            if second == 0 {
                return Err(reader.invalid("invalid NE imported procedure ordinal", at));
            }
            None
        };
        let symbol = import_name
            .as_ref()
            .map_or_else(|| format!("#{second}"), |(name, _)| name.clone());
        Ok(Target {
            detail: format!("external {module}.{symbol}, unresolved"),
            range: None,
            logical: None,
            status: StructureStatus::Interpreted,
            import_name,
        })
    }

    fn source_sites(
        &mut self,
        reader: &mut Reader<'_, impl ByteSource>,
        source: Source<'_>,
        mut offset: u16,
        width: u64,
        additive: bool,
    ) -> Result<Vec<Site>, FormatError> {
        if additive {
            return Ok(vec![source.site(reader, offset, width)?]);
        }
        let mut seen = BTreeSet::new();
        let mut sites = Vec::new();
        let link_width = width.max(2);
        while offset != END_OF_CHAIN {
            let at = source.diagnostic_offset(reader, offset);
            if seen.contains(&offset) {
                return Err(reader.invalid("cycle in NE fixup source chain", at));
            }
            let start = u64::from(offset);
            let overlaps_before = seen
                .range(..offset)
                .next_back()
                .is_some_and(|&other| u64::from(other) + link_width > start);
            let overlaps_after = seen
                .range(offset..)
                .next()
                .is_some_and(|&other| u64::from(other) < start + link_width);
            if overlaps_before || overlaps_after {
                return Err(reader.invalid("overlapping NE fixup source sites", at));
            }
            seen.insert(offset);
            if self.steps == MAX_FORMAT_ENTRIES {
                return Err(FormatError::Limit {
                    resource: "NE fixup chain steps",
                    limit: MAX_FORMAT_ENTRIES,
                });
            }
            self.steps += 1;
            sites.push(source.site(reader, offset, link_width)?);
            offset = source.link(reader, offset)?;
        }
        if sites.is_empty() {
            return Err(reader.invalid(
                "NE fixup chain has no source site",
                source.diagnostic_offset(reader, 0),
            ));
        }
        Ok(sites)
    }
}
