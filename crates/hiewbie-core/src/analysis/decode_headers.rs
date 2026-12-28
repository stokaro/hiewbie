//! The checked metadata ranges that the structured Decode listing uses.

use std::sync::OnceLock;

use crate::FileOffset;
use crate::formats::{
    DecodeHeaderRegion, Executable, FileRange, HeaderFieldView, MachOSection, StructureKind,
    StructureRecord, StructureStatus,
};

/// The widest stored header fields are the 16-byte Mach-O names.
pub(crate) const MAX_HEADER_ROW_BYTES: usize = 16;

#[derive(Debug, Default)]
pub(super) struct DecodeHeaders {
    regions: Vec<DecodeHeaderRegion>,
    details: OnceLock<HeaderDetails>,
    sections: OnceLock<Vec<(FileRange, usize)>>,
}

#[derive(Debug)]
struct HeaderDetails {
    fields: Vec<(FileRange, usize)>,
    commands: Vec<(FileRange, usize)>,
}

pub(crate) struct HeaderReading<'a> {
    pub(crate) region: DecodeHeaderRegion,
    pub(crate) field: Option<HeaderFieldView<'a>>,
    pub(crate) command: Option<&'a StructureRecord>,
}

fn index(ranges: impl Iterator<Item = (FileRange, usize)>) -> Vec<(FileRange, usize)> {
    let mut ranges: Vec<_> = ranges.filter(|(span, _)| span.len > 0).collect();
    ranges.sort_by_key(|(span, i)| (span.offset, span.len, *i));
    let mut end = FileOffset::new(0);
    ranges.retain(|(span, _)| {
        let Ok(next) = span.end() else {
            return false;
        };
        if span.offset < end {
            return false;
        }
        end = next;
        true
    });
    ranges
}

fn at(ranges: &[(FileRange, usize)], offset: FileOffset) -> Option<usize> {
    let next = ranges.partition_point(|(span, _)| span.offset <= offset);
    let (span, index) = ranges.get(next.checked_sub(1)?)?;
    span.contains(offset).then_some(*index)
}

impl DecodeHeaders {
    pub(super) fn new(image: &Executable) -> Self {
        let mut regions = image.decode_headers.clone();
        regions.sort_by_key(|region| region.range.offset);
        let mut end = FileOffset::new(0);
        regions.retain_mut(|region| {
            let Ok(next) = region.range.end() else {
                return false;
            };
            if next <= end {
                return false;
            }
            region.range.offset = region.range.offset.max(end);
            region.range.len = next.get() - region.range.offset.get();
            end = next;
            true
        });
        Self {
            regions,
            details: OnceLock::new(),
            sections: OnceLock::new(),
        }
    }

    pub(super) fn section<'a>(
        &self,
        image: &'a Executable,
        offset: FileOffset,
    ) -> Option<(FileRange, &'a MachOSection)> {
        let sections = self.sections.get_or_init(|| {
            let mut candidates: Vec<_> = image
                .macho_sections()
                .iter()
                .enumerate()
                .filter_map(|(i, section)| {
                    let record = image.records.get(section.record)?;
                    (record.status == StructureStatus::Interpreted).then_some((record.target?, i))
                })
                .filter(|(range, _)| range.len != 0)
                .collect();
            candidates.sort_by_key(|(range, _)| range.offset);
            // Aliased file bytes have no single current section.
            let mut unique = Vec::new();
            let mut end = FileOffset::new(0);
            let mut previous_unique = false;
            for candidate in candidates {
                let Ok(next) = candidate.0.end() else {
                    continue;
                };
                if candidate.0.offset < end {
                    if previous_unique {
                        unique.pop();
                    }
                    previous_unique = false;
                } else {
                    unique.push(candidate);
                    previous_unique = true;
                }
                end = end.max(next);
            }
            unique
        });
        let next = sections.partition_point(|(range, _)| range.offset <= offset);
        let (range, index) = sections.get(next.checked_sub(1)?)?;
        range
            .contains(offset)
            .then(|| (*range, &image.macho_sections()[*index]))
    }

    fn details(&self, image: &Executable) -> &HeaderDetails {
        self.details.get_or_init(|| {
            let covers = |span: FileRange| {
                self.neighbors(span.offset).0.is_some_and(|region| {
                    region.range.contains(span.offset)
                        && span
                            .end()
                            .is_ok_and(|end| region.range.end().is_ok_and(|limit| end <= limit))
                })
            };
            let fields = index(
                image
                    .header_fields()
                    .enumerate()
                    .filter(|(_, field)| covers(field.range))
                    .map(|(i, field)| (field.range, i)),
            );
            let commands = index(
                image
                    .records
                    .iter()
                    .enumerate()
                    .filter(|(_, record)| {
                        record.kind == StructureKind::LoadCommand && covers(record.record)
                    })
                    .map(|(i, record)| (record.record, i)),
            );
            HeaderDetails { fields, commands }
        })
    }

    pub(super) fn neighbors(
        &self,
        offset: FileOffset,
    ) -> (Option<DecodeHeaderRegion>, Option<FileOffset>) {
        let next = self
            .regions
            .partition_point(|region| region.range.offset <= offset);
        (
            next.checked_sub(1).map(|i| self.regions[i]),
            self.regions.get(next).map(|region| region.range.offset),
        )
    }

    pub(super) fn reading<'a>(
        &self,
        image: &'a Executable,
        offset: FileOffset,
    ) -> Option<HeaderReading<'a>> {
        let region = self
            .neighbors(offset)
            .0
            .filter(|region| region.range.contains(offset))?;
        let details = self.details(image);
        Some(HeaderReading {
            region,
            field: at(&details.fields, offset).and_then(|index| image.header_field(index)),
            command: at(&details.commands, offset).map(|index| &image.records[index]),
        })
    }

    pub(super) fn row_description(&self, image: &Executable, offset: FileOffset) -> Option<String> {
        let reading = self.reading(image, offset)?;
        let name = reading
            .field
            .map(|field| match field.name.strip_prefix("MachO.") {
                Some("Magic") => "Mach-O magic",
                Some(name) => name,
                None => field.name,
            });
        Some(match (reading.command, name) {
            (Some(command), Some(name)) => format!("{}: {name}", command.name),
            (Some(command), None) => command.name.clone(),
            (None, Some(name)) => name.to_owned(),
            (None, None) => reading.region.name.to_owned(),
        })
    }

    pub(super) fn row(&self, image: &Executable, offset: FileOffset) -> Option<FileRange> {
        let region = self.neighbors(offset).0?.range;
        if !region.contains(offset) {
            return None;
        }
        let details = self.details(image);
        let next = details
            .fields
            .partition_point(|(span, _)| span.offset <= offset);
        let previous = next.checked_sub(1).map(|i| details.fields[i].0);
        if let Some(field) = previous.filter(|field| field.contains(offset)) {
            return Some(field);
        }

        // Padding and unrecognized bytes occupy the gap between known fields.
        // Keep their rows within the active load command when one is known.
        let mut start = previous
            .and_then(|field| field.end().ok())
            .map_or(region.offset, |end| end.max(region.offset));
        let mut end = region.end().ok()?;
        if let Some((next, _)) = details.fields.get(next) {
            end = end.min(next.offset);
        }
        if let Some(command) = at(&details.commands, offset) {
            let range = image.records[command].record;
            start = start.max(range.offset);
            end = end.min(range.end().ok()?);
        }
        let max = MAX_HEADER_ROW_BYTES as u64;
        let row_start = offset.get() - (offset.get() - start.get()) % max;
        Some(FileRange {
            offset: FileOffset::new(row_start),
            len: (end.get() - row_start).min(max),
        })
    }
}
