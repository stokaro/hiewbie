//! Base relocation blocks are independent of the eager PE structure list.
//! Keep the loader's TypeOffset order even when file offsets run backwards.

use super::{describe_target, le32, relative, rva_span};
use crate::formats::base_relocation::{pointer_relocation, relocation_type};
use crate::formats::{
    Endian, Executable, FileRange, FormatError, MAX_FORMAT_ENTRIES, MAX_FORMAT_READ_BYTES,
    MAX_FORMAT_RECORDS, Reader, StructureKind, StructureRecord, StructureStatus, u16_at,
};
use crate::{ByteSource, FileOffset, MAX_READ_BYTES};

// rva_span checks both virtual and physical aliases across the region list.
// Keep its worst-case work within the previous record-by-region bound.
const MAX_MAPPING_WORK: usize = MAX_FORMAT_RECORDS * MAX_FORMAT_ENTRIES;

#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub(in crate::formats) struct Table {
    machine: u16,
    extra: Vec<Row>,
    writes: Vec<Write>,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
struct Write {
    offset: FileOffset,
    index: u32,
    kind: u16,
    len: u16,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Row {
    Block {
        offset: FileOffset,
        block: u32,
        page: u32,
        size: u32,
    },
    Entry {
        offset: FileOffset,
        block: u32,
        slot: u32,
        rva: u32,
        kind: u16,
        adjustment: Option<u16>,
        mapped: Result<Option<FileRange>, &'static str>,
    },
}

impl Row {
    fn record(self, machine: u16) -> StructureRecord {
        match self {
            Self::Block {
                offset,
                block,
                page,
                size,
            } => StructureRecord {
                name: format!("PE.RelocationBlock[{block}]"),
                kind: StructureKind::Relocation,
                record: FileRange { offset, len: 8 },
                target: (size > 8).then(|| FileRange {
                    offset: FileOffset::new(offset.get() + 8),
                    len: u64::from(size - 8),
                }),
                status: StructureStatus::Interpreted,
                detail: format!("page RVA 0x{page:X}; block size 0x{size:X}"),
            },
            Self::Entry {
                offset,
                block,
                slot,
                kind,
                rva,
                adjustment,
                mapped,
            } => {
                let (label, _) = relocation_type(machine, kind);
                let mut detail = format!("type {kind}; {label}; RVA 0x{rva:X}");
                if let Some(value) = adjustment {
                    detail.push_str(&format!("; low adjustment 0x{value:04X}"));
                }
                let (status, target) = describe_target(&mut detail, mapped);
                StructureRecord {
                    name: format!("PE.Relocation[{block}:{slot}] {label}"),
                    kind: StructureKind::Relocation,
                    record: FileRange {
                        offset,
                        len: if adjustment.is_some() { 4 } else { 2 },
                    },
                    target,
                    status,
                    detail,
                }
            }
        }
    }
}

impl Table {
    pub(in crate::formats) fn extra_len(&self) -> usize {
        self.extra.len()
    }

    pub(in crate::formats) fn extra_record(&self, index: usize) -> Option<StructureRecord> {
        let row = self.extra.get(index.checked_sub(MAX_FORMAT_RECORDS)?)?;
        Some(row.record(self.machine))
    }

    pub(in crate::formats) fn writes(
        &self,
        span: FileRange,
    ) -> impl Iterator<Item = (FileRange, usize, &'static str)> {
        // DIR64 and ARM MOV32 pairs are the widest supported writes.
        let first = self
            .writes
            .partition_point(|w| w.offset.get() < span.offset.get().saturating_sub(7));
        self.writes[first..]
            .iter()
            .take_while(move |w| {
                span.len != 0 && (w.offset < span.offset || span.contains(w.offset))
            })
            .filter_map(move |w| {
                let write = FileRange {
                    offset: w.offset,
                    len: u64::from(w.len),
                };
                (span.contains(w.offset) || write.contains(span.offset)).then(|| {
                    (
                        write,
                        w.index as usize,
                        relocation_type(self.machine, w.kind).0,
                    )
                })
            })
    }
}

fn add_row<S: ByteSource>(
    reader: &Reader<'_, S>,
    image: &mut Executable,
    row: Row,
) -> Result<(), FormatError> {
    if image.records.len() < MAX_FORMAT_RECORDS {
        reader.record(image, row.record(image.pe_relocations.machine))?;
    } else {
        image.pe_relocations.extra.push(row);
    }
    Ok(())
}

pub(super) fn inspect<S: ByteSource>(
    reader: &mut Reader<'_, S>,
    image: &mut Executable,
    span: FileRange,
    directory_rva: u64,
    machine: u16,
) -> Result<(), FormatError> {
    image.pe_relocations.machine = machine;
    let result = read_blocks(reader, image, span, directory_rva, machine);
    // A malformed suffix leaves the individually checked prefix browsable.
    image
        .pe_relocations
        .writes
        .sort_unstable_by_key(|w| (w.offset, w.index));
    result
}

fn read_blocks<S: ByteSource>(
    reader: &mut Reader<'_, S>,
    image: &mut Executable,
    span: FileRange,
    directory_rva: u64,
    machine: u16,
) -> Result<(), FormatError> {
    let start = relative(reader, span);
    let mut position = 0;
    let mut block = 0;
    let mut payload = Vec::new();
    let mut work = MAX_MAPPING_WORK;
    while position < span.len {
        let at = start + position;
        if span.len - position < 8 || !(directory_rva + position).is_multiple_of(4) {
            return Err(reader.invalid("PE relocation block is truncated or unaligned", at));
        }
        let fields = reader.read::<8>(at)?;
        let page = le32(&fields, 0);
        let size = le32(&fields, 4);
        if size < 8 || !size.is_multiple_of(2) || size > span.len - position {
            return Err(reader.invalid("invalid PE relocation block size", at + 4));
        }
        if !page.is_multiple_of(0x1000) {
            return Err(reader.invalid("PE relocation page RVA is not page aligned", at));
        }
        let len = (size - 8) as usize;
        if len > MAX_FORMAT_READ_BYTES.saturating_sub(reader.read_bytes) {
            return Err(FormatError::Limit {
                resource: "read bytes",
                limit: MAX_FORMAT_READ_BYTES,
            });
        }
        payload.resize(len, 0);
        for (i, chunk) in payload.chunks_mut(MAX_READ_BYTES).enumerate() {
            reader.read_into(at + 8 + (i * MAX_READ_BYTES) as u64, chunk)?;
        }
        let offset = reader.range(at, size)?.offset;
        add_row(
            reader,
            image,
            Row::Block {
                offset,
                block,
                page: page as u32,
                size: size as u32,
            },
        )?;
        let mut byte = 0;
        while byte < len {
            if byte % 4096 < 4 {
                reader.check_canceled()?;
            }
            let entry = at + 8 + byte as u64;
            let word = u16_at(&payload, byte, Endian::Little);
            let kind = word >> 12;
            let rva = page + u64::from(word & 0xFFF);
            let (_, width) = relocation_type(machine, kind);
            let adjustment = if kind == 4 {
                if len - byte < 4 {
                    return Err(reader.invalid("PE HIGHADJ is missing its adjustment word", entry));
                }
                Some(u16_at(&payload, byte + 2, Endian::Little))
            } else {
                None
            };
            let mapped = match width {
                Some(0) => Ok(None),
                Some(width) => {
                    work = work
                        .checked_sub(image.regions.len())
                        .ok_or(FormatError::Limit {
                            resource: "PE relocation mapping work",
                            limit: MAX_MAPPING_WORK,
                        })?;
                    rva_span(reader, image, rva, width).map(Some)
                }
                None => Err("patch width is unknown"),
            };
            let entry_len = if adjustment.is_some() { 4 } else { 2 };
            let record = reader.range(entry, entry_len)?;
            // Each index consumes at least two bytes of the 1 MiB read budget.
            let index = image.structure_count() as u32;
            add_row(
                reader,
                image,
                Row::Entry {
                    offset: record.offset,
                    block,
                    slot: (byte / 2) as u32,
                    rva: rva as u32,
                    kind,
                    adjustment,
                    mapped,
                },
            )?;
            let target = mapped.ok().flatten();
            if let Some(write) = target {
                image.pe_relocations.writes.push(Write {
                    offset: write.offset,
                    index,
                    kind,
                    len: write.len as u16,
                });
            }
            pointer_relocation(image, kind, rva, width, record, target);
            byte += entry_len as usize;
        }
        position += size;
        block += 1;
    }
    Ok(())
}
