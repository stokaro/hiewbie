//! Stepped preparation of the mapping symbols shared by Decode and F6.

use std::collections::BTreeMap;
use std::sync::Arc;

use super::super::{SHF_ALLOC, SHT_NOBITS, SHT_SYMTAB, extended_index_tables};
use super::scan::{Candidate, MappingSymbolScan};
use super::{ArmMapping, Marker, Reader, Section, SymbolTarget, ranges};
use crate::formats::compressed::DecodeSection;
use crate::formats::elf::metadata::{
    Contents, MAX_METADATA_BYTES, MAX_METADATA_SECTIONS, MAX_METADATA_STEPS,
};
use crate::formats::elf::sections::ArmSections;
use crate::formats::{Executable, FormatError, VirtualAddress};
use crate::symbols::{MAX_SYMBOLS, relocation_reader};
use crate::{ByteSource, Document, FileOffset};

#[derive(Debug, Default)]
pub(crate) struct ArmMappingInventory {
    pub(crate) ranges: Vec<ArmMapping>,
    pub(crate) incomplete: bool,
}

#[derive(Debug)]
struct Table {
    headers: [Option<Section>; 3],
    contents: [Option<Contents>; 3],
    next: usize,
    scan: Option<MappingSymbolScan>,
}

impl Table {
    fn new(symbols: Section, strings: Section, indices: Option<Section>) -> Self {
        Self {
            headers: [Some(symbols), Some(strings), indices],
            contents: [None, None, None],
            next: 0,
            scan: None,
        }
    }
}

#[derive(Debug, Default)]
pub(crate) struct ElfMappingLoad {
    table: Option<Table>,
    next_header: usize,
    extended: BTreeMap<usize, usize>,
    markers: Vec<Marker>,
    incomplete: bool,
    read: usize,
    records: u64,
    decoded: BTreeMap<usize, Arc<crate::formats::compressed::DecodedSection>>,
    decode: Option<DecodeSection>,
    compressed_input: u64,
    compressed_output: u64,
    decode_steps: usize,
}

impl ElfMappingLoad {
    pub(crate) fn new<S: ByteSource>(
        document: &mut Document<S>,
        image: &Executable,
    ) -> Result<Self, FormatError> {
        let reader = relocation_reader(document, image)?;
        let Some(sections) = &image.elf_arm_sections else {
            return Ok(Self {
                incomplete: true,
                ..Self::default()
            });
        };
        let mut load = Self::default();
        if !matches!(sections.file_type, 1..=3) {
            load.incomplete = true;
            load.next_header = sections.headers.len();
        } else if sections
            .headers
            .iter()
            .any(|header| header.kind == SHT_SYMTAB)
        {
            load.extended = extended_index_tables(&reader, &sections.headers)?;
        } else {
            load.next_header = sections.headers.len();
        }
        Ok(load)
    }

    pub(crate) const fn bytes_read(&self) -> usize {
        self.read
    }

    pub(crate) fn step<S: ByteSource>(
        &mut self,
        document: &mut Document<S>,
        image: &Executable,
        mut budget: usize,
    ) -> Result<Option<(ArmMappingInventory, usize)>, FormatError> {
        let mut reader = relocation_reader(document, image)?;
        reader.read_bytes = self.read;
        let Some(sections) = &image.elf_arm_sections else {
            return Ok(Some((
                ArmMappingInventory {
                    incomplete: true,
                    ..ArmMappingInventory::default()
                },
                budget,
            )));
        };
        let table = self.table.take().or_else(|| self.next_table(sections));
        if let Some(mut table) = table {
            let status = self.step_table(&mut reader, image, sections, &mut table, &mut budget);
            self.read = reader.read_bytes;
            match status {
                Ok(false) => {
                    self.table = Some(table);
                    return Ok(None);
                }
                Ok(true) => {}
                Err(error @ FormatError::Document(_)) => return Err(error),
                Err(_) => {
                    self.incomplete = true;
                    self.decode = None;
                }
            }
            if self.next_header < sections.headers.len() {
                return Ok(None);
            }
        }
        let (ranges, incomplete) = ranges(
            &reader,
            image,
            &sections.headers,
            &mut self.markers,
            sections.file_type,
        );
        Ok(Some((
            ArmMappingInventory {
                ranges,
                incomplete: self.incomplete || incomplete,
            },
            budget,
        )))
    }

    fn next_table(&mut self, sections: &ArmSections) -> Option<Table> {
        let headers = &sections.headers;
        while let Some(&symbols) = headers.get(self.next_header) {
            self.next_header += 1;
            if symbols.kind != SHT_SYMTAB {
                continue;
            }
            if let Some(&strings) = headers.get(symbols.link as usize) {
                let indices = self
                    .extended
                    .get(&symbols.index)
                    .map(|&index| headers[index]);
                return Some(Table::new(symbols, strings, indices));
            }
            self.incomplete = true;
        }
        None
    }

    fn step_table<S: ByteSource>(
        &mut self,
        reader: &mut Reader<'_, S>,
        image: &Executable,
        sections: &ArmSections,
        table: &mut Table,
        budget: &mut usize,
    ) -> Result<bool, FormatError> {
        while table.next < table.headers.len() {
            if let Some(section) = table.headers[table.next] {
                let Some(contents) =
                    self.prepare_contents(reader, image, sections, section, budget)?
                else {
                    return Ok(false);
                };
                table.contents[table.next] = Some(contents);
            }
            table.next += 1;
        }
        let scan = if let Some(scan) = &mut table.scan {
            scan
        } else {
            let [Some(symbols), Some(strings), indices] = table.headers else {
                return Err(FormatError::Unsupported(
                    "missing ELF mapping symbol tables",
                ));
            };
            let [Some(symbol_bytes), Some(string_bytes), index_bytes] =
                std::mem::take(&mut table.contents)
            else {
                return Err(FormatError::Unsupported("unread ELF mapping symbol tables"));
            };
            let scan = MappingSymbolScan::new(
                reader,
                (symbols, strings, indices),
                (symbol_bytes, string_bytes, index_bytes),
                (
                    image.bitness == 64,
                    image.endian,
                    image.machine,
                    sections.headers.len(),
                ),
            )?;
            self.records = self
                .records
                .checked_add(scan.count())
                .filter(|count| *count <= MAX_SYMBOLS as u64)
                .ok_or(FormatError::Limit {
                    resource: "ELF mapping symbol records",
                    limit: MAX_SYMBOLS,
                })?;
            table.scan.insert(scan)
        };
        let Some(candidates) = scan.step(reader, budget)? else {
            return Ok(false);
        };
        self.markers.extend(
            candidates
                .into_iter()
                .filter_map(|candidate| marker(reader, image, sections, candidate)),
        );
        Ok(true)
    }

    fn prepare_contents<S: ByteSource>(
        &mut self,
        reader: &mut Reader<'_, S>,
        image: &Executable,
        sections: &ArmSections,
        section: Section,
        budget: &mut usize,
    ) -> Result<Option<Contents>, FormatError> {
        let compressed = sections.compressed[section.index].ok_or_else(|| {
            reader.invalid("ELF mapping table encoding unavailable", section.header)
        })?;
        if !compressed {
            reader.range(section.offset, section.size)?;
            return Ok(Some(Contents::Stored {
                offset: section.offset,
                len: section.size,
            }));
        }
        if let Some(decoded) = self.decoded.get(&section.index) {
            return Ok(Some(Contents::Logical(Arc::clone(decoded))));
        }
        if self.decode.is_none() {
            let source = image
                .compressed_sections()
                .iter()
                .find(|source| source.index == section.index)
                .ok_or_else(|| {
                    reader.invalid("ELF mapping compression header unavailable", section.header)
                })?;
            if self.decoded.len() >= MAX_METADATA_SECTIONS
                || source.payload.len > MAX_METADATA_BYTES - self.compressed_input
                || source.decoded_len > MAX_METADATA_BYTES - self.compressed_output
            {
                return Err(FormatError::Limit {
                    resource: "compressed ELF mapping metadata",
                    limit: MAX_METADATA_BYTES as usize,
                });
            }
            let decode = DecodeSection::new(*source, image.generation, image.slice)?;
            self.compressed_input += source.payload.len;
            self.compressed_output += source.decoded_len;
            self.decode = Some(decode);
        }
        let decode = self
            .decode
            .as_mut()
            .ok_or(FormatError::Unsupported("missing ELF mapping decoder"))?;
        let progress = decode.progress();
        if progress.input_read == progress.input_len {
            if self.decode_steps == MAX_METADATA_STEPS {
                return Err(FormatError::Limit {
                    resource: "ELF mapping decode steps",
                    limit: MAX_METADATA_STEPS,
                });
            }
            self.decode_steps += 1;
        }
        let decoded = decode.advance_with_budget(*budget, |at, bytes| {
            reader.read_into(at, bytes)?;
            *budget -= bytes.len();
            Ok(())
        })?;
        Ok(decoded.map(|decoded| {
            self.decode = None;
            let decoded = Arc::new(decoded);
            self.decoded.insert(section.index, Arc::clone(&decoded));
            Contents::Logical(decoded)
        }))
    }
}

fn marker<S: ByteSource>(
    reader: &Reader<'_, S>,
    image: &Executable,
    sections: &ArmSections,
    candidate: Candidate,
) -> Option<Marker> {
    let section = sections.headers[candidate.section];
    let relocatable = sections.file_type == 1;
    if section.kind == SHT_NOBITS || (!relocatable && section.flags & SHF_ALLOC == 0) {
        return None;
    }
    let file = (section.kind != 0 && sections.compressed[section.index] == Some(false))
        .then(|| {
            let backing = reader.range(section.offset, section.size).ok()?;
            let relative = if relocatable {
                candidate.entry.value
            } else {
                candidate.entry.value.checked_sub(section.address)?
            };
            let offset = FileOffset::new(backing.offset.get().checked_add(relative)?);
            if !backing.contains(offset)
                || candidate.entry.size > backing.len - relative
                || (!relocatable
                    && image
                        .va_to_file(VirtualAddress::new(candidate.entry.value))
                        .ok()
                        != Some(offset))
            {
                return None;
            }
            Some(offset)
        })
        .flatten();
    let target = file.map_or(SymbolTarget::Unavailable, SymbolTarget::File);
    Some(Marker::new(
        image,
        candidate.section,
        candidate.entry,
        candidate.kind,
        target,
    ))
}
