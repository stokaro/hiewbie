//! The checked metadata ranges that the structured Decode listing uses.

use std::sync::OnceLock;

use crate::FileOffset;
use crate::formats::{DecodeHeaderRegion, Executable, FileRange, HeaderFieldView, StructureKind};

pub(crate) const HEADER_ROW_BYTES: u64 = 4;

#[derive(Debug, Default)]
pub(super) struct DecodeHeaders {
    regions: Vec<DecodeHeaderRegion>,
    details: OnceLock<HeaderDetails>,
}

#[derive(Debug)]
struct HeaderDetails {
    fields: Vec<(FileRange, usize)>,
    commands: Vec<(FileRange, usize)>,
}

pub(crate) struct HeaderReading<'a> {
    pub(crate) region: DecodeHeaderRegion,
    pub(crate) field: Option<HeaderFieldView<'a>>,
    pub(crate) command: Option<&'a str>,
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
        }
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
            command: at(&details.commands, offset).map(|index| image.records[index].name.as_str()),
        })
    }

    pub(super) fn row_description(
        &self,
        image: &Executable,
        offset: FileOffset,
        count: usize,
    ) -> Option<String> {
        let reading = self.reading(image, offset)?;
        let details = self.details(image);
        let mut names = String::new();
        let mut previous = None;
        for byte in 0..count {
            let offset = FileOffset::new(offset.get().checked_add(byte as u64)?);
            let field = at(&details.fields, offset);
            if field == previous {
                continue;
            }
            previous = field;
            if let Some(field) = field.and_then(|index| image.header_field(index)) {
                if !names.is_empty() {
                    names.push_str(" / ");
                }
                if let Some(name) = field.name.strip_prefix("MachO.") {
                    names.push_str(if name == "Magic" {
                        "Mach-O magic"
                    } else {
                        name
                    });
                } else {
                    names.push_str(field.name);
                }
            }
        }
        Some(match (reading.command, names.is_empty()) {
            (Some(command), false) => format!("{command}: {names}"),
            (Some(command), true) => command.to_owned(),
            (None, false) => names,
            (None, true) => reading.region.name.to_owned(),
        })
    }
}
