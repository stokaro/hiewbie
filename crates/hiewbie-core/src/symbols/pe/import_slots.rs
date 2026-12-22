//! Loader-owned PE pointer slots for reference scans and indirect branch follow.

use super::loader::DelayImport;
use super::{Directory, MAX_SYMBOLS, OrdinaryImport, Reader, directory_offset, map, merged_spans};
use crate::formats::{Executable, FormatError};
use crate::symbols::relocation_reader;
use crate::{ByteSource, Document};

const RECORDS_PER_STEP: usize = 128;

type SlotSpans = Vec<(u64, u64)>;

#[derive(Clone, Copy, Debug)]
enum DirectoryKind {
    Ordinary,
    Delay,
}

impl DirectoryKind {
    fn directory(self, image: &Executable) -> Directory {
        match self {
            Self::Ordinary => image.pe_imports.ordinary,
            Self::Delay => image.pe_imports.delay,
        }
    }

    fn width(self) -> usize {
        match self {
            Self::Ordinary => 20,
            Self::Delay => 32,
        }
    }

    fn missing_end(self) -> &'static str {
        match self {
            Self::Ordinary => "unterminated PE import directory",
            Self::Delay => "unterminated PE delay import directory",
        }
    }

    fn descriptor_limit(self) -> &'static str {
        match self {
            Self::Ordinary => "PE import descriptors",
            Self::Delay => "PE delay descriptors",
        }
    }
}

#[derive(Clone, Copy, Debug)]
struct Descriptor {
    kind: DirectoryKind,
    start: u64,
    size: u64,
    index: u64,
}

#[derive(Clone, Copy, Debug)]
struct ThunkTable {
    descriptor: Descriptor,
    lookup: u64,
    iat: u64,
    delay: Option<DelayImport>,
    index: u64,
}

#[derive(Clone, Copy, Debug)]
enum RecordKind {
    Descriptor(Descriptor),
    Lookup(ThunkTable),
    IatEnd(ThunkTable),
    OptionalEnd(Descriptor, Option<u64>),
}

#[derive(Clone, Copy, Debug)]
struct Record {
    at: u64,
    size: usize,
    kind: RecordKind,
}

#[derive(Debug)]
pub(crate) struct PeImportLoad {
    record: Option<Record>,
    bytes: [u8; 32],
    filled: usize,
    read_bytes: usize,
    slot_count: usize,
    width: u64,
    spans: SlotSpans,
}

impl PeImportLoad {
    pub(crate) const fn bytes_read(&self) -> usize {
        self.read_bytes
    }

    pub(crate) fn new<S: ByteSource>(
        document: &mut Document<S>,
        image: &Executable,
    ) -> Result<Self, FormatError> {
        let reader = relocation_reader(document, image)?;
        let imports = image.pe_imports;
        if imports.incomplete {
            return Err(FormatError::Unsupported(
                "incomplete PE import directory metadata",
            ));
        }
        let width = u64::from(image.bitness / 8);
        let mut spans = Vec::new();
        if imports.iat.present() {
            let start = directory_offset(&reader, image, imports.iat, width)?;
            spans.push((start, start + imports.iat.size));
        }
        let record = if imports.ordinary.present() {
            start_directory(&reader, image, DirectoryKind::Ordinary)?
        } else {
            start_directory(&reader, image, DirectoryKind::Delay)?
        };
        Ok(Self {
            record,
            bytes: [0; 32],
            filled: 0,
            read_bytes: 0,
            slot_count: 0,
            width,
            spans,
        })
    }

    pub(crate) fn step<S: ByteSource>(
        &mut self,
        document: &mut Document<S>,
        image: &Executable,
        mut budget: usize,
    ) -> Result<Option<(SlotSpans, usize)>, FormatError> {
        let mut reader = relocation_reader(document, image)?;
        reader.read_bytes = self.read_bytes;
        for _ in 0..RECORDS_PER_STEP {
            let Some(record) = self.record else {
                return Ok(Some((
                    merged_spans(std::mem::take(&mut self.spans)),
                    budget,
                )));
            };
            let count = budget.min(record.size - self.filled);
            if count == 0 {
                break;
            }
            let end = self.filled + count;
            reader.read_into(
                record.at + self.filled as u64,
                &mut self.bytes[self.filled..end],
            )?;
            self.filled = end;
            budget -= count;
            if end == record.size {
                self.record = self.accept_record(&reader, image, record)?;
                self.filled = 0;
            }
        }
        self.read_bytes = reader.read_bytes;
        Ok(None)
    }

    fn accept_record<S: ByteSource>(
        &mut self,
        reader: &Reader<'_, S>,
        image: &Executable,
        record: Record,
    ) -> Result<Option<Record>, FormatError> {
        let zero = self.bytes[..record.size].iter().all(|byte| *byte == 0);
        match record.kind {
            RecordKind::Descriptor(descriptor) => {
                if zero {
                    return match descriptor.kind {
                        DirectoryKind::Ordinary => {
                            start_directory(reader, image, DirectoryKind::Delay)
                        }
                        DirectoryKind::Delay => Ok(None),
                    };
                }
                if descriptor.index == MAX_SYMBOLS as u64 {
                    return Err(limit(descriptor.kind.descriptor_limit()));
                }
                let (lookup, iat, delay) = match descriptor.kind {
                    DirectoryKind::Ordinary => {
                        let imports = OrdinaryImport::decode(&self.bytes);
                        (
                            imports.lookup_or_iat(reader, image, record.at)?,
                            imports.iat,
                            None,
                        )
                    }
                    DirectoryKind::Delay => {
                        let imports =
                            DelayImport::decode(reader, image, &self.bytes, record.at, self.width)?;
                        (imports.lookup, imports.iat, Some(imports))
                    }
                };
                self.lookup(
                    reader,
                    image,
                    ThunkTable {
                        descriptor,
                        lookup,
                        iat,
                        delay,
                        index: 0,
                    },
                )
                .map(Some)
            }
            RecordKind::Lookup(mut table) => {
                let delta = table.index * self.width;
                let iat = map(reader, image, table.iat + delta, self.width)?;
                if zero {
                    if table.iat == table.lookup {
                        return self.finish_thunks(reader, image, table).map(Some);
                    }
                    return Ok(Some(self.thunk_record(iat, RecordKind::IatEnd(table))));
                }
                if table.index == MAX_SYMBOLS as u64 {
                    return Err(limit("PE import thunks"));
                }
                if self.slot_count == MAX_SYMBOLS {
                    return Err(limit("PE import slots"));
                }
                self.slot_count += 1;
                table.index += 1;
                self.lookup(reader, image, table).map(Some)
            }
            RecordKind::IatEnd(table) => {
                if !zero {
                    return Err(reader.invalid("PE IAT lacks its matching terminator", record.at));
                }
                self.finish_thunks(reader, image, table).map(Some)
            }
            RecordKind::OptionalEnd(descriptor, next) => {
                if !zero {
                    return Err(
                        reader.invalid("PE optional delay IAT lacks a terminator", record.at)
                    );
                }
                if let Some(at) = next {
                    return Ok(Some(
                        self.thunk_record(at, RecordKind::OptionalEnd(descriptor, None)),
                    ));
                }
                next_descriptor(reader, descriptor).map(Some)
            }
        }
    }

    fn lookup<S: ByteSource>(
        &self,
        reader: &Reader<'_, S>,
        image: &Executable,
        table: ThunkTable,
    ) -> Result<Record, FormatError> {
        let at = map(
            reader,
            image,
            table.lookup + table.index * self.width,
            self.width,
        )?;
        Ok(self.thunk_record(at, RecordKind::Lookup(table)))
    }

    fn thunk_record(&self, at: u64, kind: RecordKind) -> Record {
        Record {
            at,
            size: self.width as usize,
            kind,
        }
    }

    fn finish_thunks<S: ByteSource>(
        &mut self,
        reader: &Reader<'_, S>,
        image: &Executable,
        table: ThunkTable,
    ) -> Result<Record, FormatError> {
        let delta = table.index * self.width;
        if delta != 0 {
            let start = map(reader, image, table.iat, delta)?;
            self.spans.push((start, start + delta));
        }
        let descriptor = table.descriptor;
        if let Some(delay) = table.delay {
            let [bound, unload] = delay.optional_terminators(
                reader,
                image,
                self.width,
                table.index,
                descriptor.start..descriptor.start + descriptor.size,
            )?;
            if let Some(at) = bound.or(unload) {
                let next = if bound.is_some() { unload } else { None };
                return Ok(self.thunk_record(at, RecordKind::OptionalEnd(descriptor, next)));
            }
        }
        next_descriptor(reader, descriptor)
    }
}

fn start_directory<S: ByteSource>(
    reader: &Reader<'_, S>,
    image: &Executable,
    kind: DirectoryKind,
) -> Result<Option<Record>, FormatError> {
    let directory = kind.directory(image);
    if !directory.present() {
        return Ok(None);
    }
    let start = directory_offset(reader, image, directory, kind.width() as u64)?;
    Ok(Some(Record {
        at: start,
        size: kind.width(),
        kind: RecordKind::Descriptor(Descriptor {
            kind,
            start,
            size: directory.size,
            index: 0,
        }),
    }))
}

fn next_descriptor<S: ByteSource>(
    reader: &Reader<'_, S>,
    mut descriptor: Descriptor,
) -> Result<Record, FormatError> {
    descriptor.index += 1;
    let size = descriptor.kind.width();
    let delta = descriptor.index * size as u64;
    let at = descriptor.start + delta;
    if descriptor.size.saturating_sub(delta) < size as u64 {
        return Err(reader.invalid(descriptor.kind.missing_end(), at));
    }
    Ok(Record {
        at,
        size,
        kind: RecordKind::Descriptor(descriptor),
    })
}

fn limit(resource: &'static str) -> FormatError {
    FormatError::Limit {
        resource,
        limit: MAX_SYMBOLS,
    }
}
