//! Incremental marker discovery across stored and decoded ELF symbol tables.

use super::super::{
    Entry, SHT_STRTAB, SHT_SYMTAB, SHT_SYMTAB_SHNDX, decode_entry, symbol_section_index,
};
use super::{ArmMappingKind, Marker, Reader, Section};
use crate::ByteSource;
use crate::formats::elf::metadata::Contents;
use crate::formats::{Endian, FormatError, Machine, u32_at};
use crate::symbols::{MAX_SYMBOL_NAME_BYTES, MAX_SYMBOLS};

const MAX_WORK: usize = 128;

#[derive(Clone, Copy, Debug)]
pub(super) struct Candidate {
    pub(super) section: usize,
    pub(super) kind: ArmMappingKind,
    pub(super) entry: Entry,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Field {
    StartNul,
    EndNul,
    Entry,
    Index,
    Name,
    NameSuffix,
}

/// Construction reads no payload bytes. Each step retains a partial field
/// and caps both bytes consumed and decoded fields.
#[derive(Debug)]
pub(super) struct MappingSymbolScan {
    symbols: Section,
    symbol_bytes: Contents,
    strings: Contents,
    indices: Option<Contents>,
    is_64: bool,
    endian: Endian,
    machine: Machine,
    section_count: usize,
    count: u64,
    row: u64,
    field: Field,
    next: u64,
    width: usize,
    filled: usize,
    field_bytes: [u8; 24],
    entry: Option<Entry>,
    index: Option<usize>,
    candidates: Vec<Candidate>,
    suffix_limit: u64,
    marker_kind: Option<ArmMappingKind>,
}

impl MappingSymbolScan {
    pub(super) fn new<S: ByteSource>(
        reader: &Reader<'_, S>,
        (symbols, strings, indices): (Section, Section, Option<Section>),
        (symbol_bytes, string_bytes, index_bytes): (Contents, Contents, Option<Contents>),
        (is_64, endian, machine, section_count): (bool, Endian, Machine, usize),
    ) -> Result<Self, FormatError> {
        let entry_width = if is_64 { 24 } else { 16 };
        let invalid = |message| reader.invalid(message, symbols.header);
        if symbols.kind != SHT_SYMTAB
            || strings.kind != SHT_STRTAB
            || symbols.link as usize != strings.index
            || indices.is_some_and(|table| {
                table.kind != SHT_SYMTAB_SHNDX || table.link as usize != symbols.index
            })
        {
            return Err(invalid(
                "ELF mapping symbols require associated symbol, string and index tables",
            ));
        }
        let len = symbol_bytes.len();
        if symbols.entry_size < entry_width || !len.is_multiple_of(symbols.entry_size) {
            return Err(invalid("invalid ELF symbol table entry size"));
        }
        let count = len / symbols.entry_size;
        if count > MAX_SYMBOLS as u64 {
            return Err(FormatError::Limit {
                resource: "ELF symbol records",
                limit: MAX_SYMBOLS,
            });
        }
        if u64::from(symbols.info) > count || (count != 0 && symbols.info == 0) {
            return Err(invalid("ELF first non-local symbol index is out of range"));
        }
        match (indices, &index_bytes) {
            (None, None) => {}
            (Some(table), Some(bytes)) if table.entry_size == 4 && bytes.len() == count * 4 => {}
            _ => return Err(invalid("ELF index table must contain one word per symbol")),
        }
        let empty_strings = string_bytes.len() == 0;
        let mut value = Self {
            symbols,
            symbol_bytes,
            strings: string_bytes,
            indices: index_bytes,
            is_64,
            endian,
            machine,
            section_count,
            count,
            row: 0,
            field: Field::StartNul,
            next: 0,
            width: 1,
            filled: 0,
            field_bytes: [0; 24],
            entry: None,
            index: None,
            candidates: Vec::new(),
            suffix_limit: 0,
            marker_kind: None,
        };
        if empty_strings {
            value.begin_entry();
        }
        Ok(value)
    }

    pub(super) const fn count(&self) -> u64 {
        self.count
    }

    pub(super) fn step<S: ByteSource>(
        &mut self,
        reader: &mut Reader<'_, S>,
        budget: &mut usize,
    ) -> Result<Option<Vec<Candidate>>, FormatError> {
        for _ in 0..MAX_WORK {
            if self.field == Field::Entry && self.row == self.count {
                return Ok(Some(std::mem::take(&mut self.candidates)));
            }
            let count = (*budget).min(self.width - self.filled);
            if count == 0 {
                return Ok(None);
            }
            let at = self.next + self.filled as u64;
            let bytes = match self.field {
                Field::Entry => &self.symbol_bytes,
                Field::Index => self.indices.as_ref().ok_or_else(|| {
                    reader.invalid("missing ELF index table", self.symbols.header)
                })?,
                Field::StartNul | Field::EndNul | Field::Name | Field::NameSuffix => &self.strings,
            };
            bytes.read(
                at,
                &mut self.field_bytes[self.filled..self.filled + count],
                |at, out| reader.read_into(at, out),
            )?;
            self.filled += count;
            *budget -= count;
            if self.filled != self.width {
                return Ok(None);
            }
            self.finish_field(reader)?;
        }
        Ok(None)
    }

    fn finish_field<S: ByteSource>(&mut self, reader: &Reader<'_, S>) -> Result<(), FormatError> {
        let at = self.symbols.offset + self.row * self.symbols.entry_size;
        let invalid = |message| reader.invalid(message, at);
        match self.field {
            Field::StartNul | Field::EndNul => {
                if self.field_bytes[0] != 0 {
                    return Err(invalid("ELF string table must start and end with NUL"));
                }
                if self.field == Field::StartNul {
                    self.begin(Field::EndNul, self.strings.len() - 1, 1);
                } else {
                    self.begin_entry();
                }
            }
            Field::Entry => {
                let entry = decode_entry(&self.field_bytes, self.is_64, self.endian);
                if self.row == 0 {
                    if self.field_bytes[..self.width].iter().any(|byte| *byte != 0) {
                        return Err(invalid("ELF reserved symbol zero is not empty"));
                    }
                } else if (self.row < u64::from(self.symbols.info)) != (entry.binding == 0) {
                    return Err(invalid("ELF local symbols disagree with sh_info"));
                }
                self.entry = Some(entry);
                if self.indices.is_some() {
                    self.begin(Field::Index, self.row * 4, 4);
                } else {
                    self.prepare_name(reader, 0)?;
                }
            }
            Field::Index => {
                self.prepare_name(reader, u32_at(&self.field_bytes, 0, self.endian))?;
            }
            Field::Name => {
                let prefix = &self.field_bytes[..self.width];
                if prefix.len() == 3 && prefix[0] == b'$' && matches!(prefix[2], 0 | b'.') {
                    let name = std::str::from_utf8(&prefix[..2]).unwrap_or_default();
                    if let Some(kind) = Marker::kind(self.machine, name) {
                        if prefix[2] == 0 {
                            self.push_candidate(reader, kind)?;
                        } else {
                            let next = self.next + 3;
                            self.marker_kind = Some(kind);
                            self.begin_suffix(reader, next)?;
                        }
                    } else {
                        self.advance();
                    }
                } else {
                    self.advance();
                }
            }
            Field::NameSuffix => {
                if self.field_bytes[..self.width].contains(&0) {
                    let kind = self
                        .marker_kind
                        .take()
                        .ok_or_else(|| invalid("missing ELF mapping symbol kind"))?;
                    self.push_candidate(reader, kind)?;
                } else {
                    self.begin_suffix(reader, self.next + self.width as u64)?;
                }
            }
        }
        Ok(())
    }

    fn prepare_name<S: ByteSource>(
        &mut self,
        reader: &Reader<'_, S>,
        extended: u32,
    ) -> Result<(), FormatError> {
        let at = self.symbols.offset + self.row * self.symbols.entry_size;
        let entry = self
            .entry
            .ok_or_else(|| reader.invalid("missing ELF symbol entry", at))?;
        self.index = symbol_section_index(entry.section, extended, self.section_count)
            .map_err(|message| reader.invalid(message, at))?;
        if entry.name == 0 {
            self.advance();
        } else {
            let relative = u64::from(entry.name);
            if relative >= self.strings.len() {
                return Err(reader.invalid("ELF symbol name is outside its string table", at));
            }
            self.suffix_limit = self
                .strings
                .len()
                .min(relative + MAX_SYMBOL_NAME_BYTES as u64);
            self.begin(
                Field::Name,
                relative,
                (self.strings.len() - relative).min(3) as usize,
            );
        }
        Ok(())
    }

    fn push_candidate<S: ByteSource>(
        &mut self,
        reader: &Reader<'_, S>,
        kind: ArmMappingKind,
    ) -> Result<(), FormatError> {
        let at = self.symbols.offset + self.row * self.symbols.entry_size;
        let section = self
            .index
            .ok_or_else(|| reader.invalid("ELF mapping symbol does not name a section", at))?;
        let entry = self
            .entry
            .ok_or_else(|| reader.invalid("missing ELF symbol entry", at))?;
        self.candidates.push(Candidate {
            section,
            kind,
            entry,
        });
        self.advance();
        Ok(())
    }

    fn begin_suffix<S: ByteSource>(
        &mut self,
        reader: &Reader<'_, S>,
        next: u64,
    ) -> Result<(), FormatError> {
        if next >= self.suffix_limit {
            return Err(reader.invalid(
                "ELF mapping symbol name is not terminated within its bound",
                next,
            ));
        }
        self.begin(
            Field::NameSuffix,
            next,
            (self.suffix_limit - next).min(self.field_bytes.len() as u64) as usize,
        );
        Ok(())
    }

    fn advance(&mut self) {
        self.row += 1;
        self.entry = None;
        self.index = None;
        self.begin_entry();
    }

    fn begin_entry(&mut self) {
        self.begin(
            Field::Entry,
            self.row * self.symbols.entry_size,
            if self.is_64 { 24 } else { 16 },
        );
    }

    fn begin(&mut self, field: Field, next: u64, width: usize) {
        self.field = field;
        self.next = next;
        self.width = width;
        self.filled = 0;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::formats::FileRange;
    use crate::{Document, FileOffset, MemorySource};

    fn section(kind: u32, offset: usize, size: usize, entry_size: usize, info: u32) -> Section {
        Section {
            index: 0,
            name: 0,
            kind,
            flags: 0,
            address: 0,
            offset: offset as u64,
            size: size as u64,
            link: 0,
            info,
            alignment: 1,
            entry_size: entry_size as u64,
            header: 0,
        }
    }

    fn put(bytes: &mut [u8], at: usize, value: u64, width: usize, endian: Endian) {
        match endian {
            Endian::Little => bytes[at..at + width].copy_from_slice(&value.to_le_bytes()[..width]),
            Endian::Big => bytes[at..at + width].copy_from_slice(&value.to_be_bytes()[8 - width..]),
        }
    }

    #[test]
    fn mapping_candidates_resume_partial_reads_for_both_classes_and_byte_orders() {
        const ROWS: usize = 405;
        let names = b"\0$x\0$t\0$d.suffix_long_enough_to_cross_several_budgeted_reads\0$xylophone\0ordinary\0";
        let data = names
            .windows(3)
            .position(|prefix| prefix == b"$d.")
            .unwrap();
        let noise = names
            .windows(4)
            .position(|prefix| prefix == b"$xyl")
            .unwrap();
        let ordinary = names
            .windows(8)
            .position(|name| name == b"ordinary")
            .unwrap();
        for endian in [Endian::Little, Endian::Big] {
            for is_64 in [false, true] {
                let (machine, start_name, start_kind) = if is_64 {
                    (Machine::Aarch64, 1, ArmMappingKind::Aarch64)
                } else {
                    (Machine::Arm, 4, ArmMappingKind::Thumb)
                };
                let entry_width = if is_64 { 24 } else { 16 };
                let strings_at = ROWS * entry_width;
                let indices_at = strings_at + names.len();
                let mut bytes = vec![0; indices_at + ROWS * 4];
                for row in 1..ROWS {
                    let (name, value, section, binding) = match row {
                        1 => (start_name, 0, 1, 0),
                        2 => (data, 16, 0xffff, 0),
                        3 => (noise, 0, 1, 0),
                        _ => (ordinary, 0, 1, 0x10),
                    };
                    let at = row * entry_width;
                    put(&mut bytes, at, name as u64, 4, endian);
                    if is_64 {
                        bytes[at + 4] = binding;
                        put(&mut bytes, at + 6, section, 2, endian);
                        put(&mut bytes, at + 8, value, 8, endian);
                    } else {
                        put(&mut bytes, at + 4, value, 4, endian);
                        bytes[at + 12] = binding;
                        put(&mut bytes, at + 14, section, 2, endian);
                    }
                }
                bytes[strings_at..indices_at].copy_from_slice(names);
                put(&mut bytes, indices_at + 8, 0xff00, 4, endian);
                let len = bytes.len() as u64;
                let mut document = Document::new(MemorySource::new(bytes));
                let mut reader = Reader {
                    document: &mut document,
                    slice: FileRange {
                        offset: FileOffset::new(0),
                        len,
                    },
                    read_bytes: 0,
                    text_bytes: 0,
                    windows: None,
                    read_limit: crate::symbols::MAX_SYMBOL_READ_BYTES,
                    text_limit: crate::symbols::MAX_SYMBOL_TEXT_BYTES,
                    canceled: None,
                };
                let mut scan = MappingSymbolScan::new(
                    &reader,
                    (
                        section(2, 0, strings_at, entry_width, 4),
                        section(3, strings_at, names.len(), 0, 0),
                        Some(section(18, indices_at, ROWS * 4, 4, 0)),
                    ),
                    (
                        Contents::Stored {
                            offset: 0,
                            len: strings_at as u64,
                        },
                        Contents::Stored {
                            offset: strings_at as u64,
                            len: names.len() as u64,
                        },
                        Some(Contents::Stored {
                            offset: indices_at as u64,
                            len: (ROWS * 4) as u64,
                        }),
                    ),
                    (is_64, endian, machine, 0xff01),
                )
                .unwrap();
                assert_eq!(reader.read_bytes, 0);
                let results = (0..10000)
                    .find_map(|_| {
                        let mut budget = 3;
                        let before = reader.read_bytes;
                        let step = scan.step(&mut reader, &mut budget).unwrap();
                        assert_eq!(reader.read_bytes - before, 3 - budget);
                        step
                    })
                    .expect("discovery finishes with a finite byte budget");
                assert_eq!(results.len(), 2);
                assert_eq!(
                    (results[0].section, results[0].kind, results[0].entry.value),
                    (1, start_kind, 0)
                );
                assert_eq!(
                    (results[1].section, results[1].kind, results[1].entry.value),
                    (0xff00, ArmMappingKind::Data, 16)
                );
            }
        }
    }

    #[test]
    fn invalid_mapping_suffix_never_publishes_partial_candidates() {
        let strings = b"\0$x\0$d.";
        let strings_at = 72;
        let mut bytes = vec![0; strings_at];
        bytes.extend_from_slice(strings);
        bytes.extend(std::iter::repeat_n(b'z', MAX_SYMBOL_NAME_BYTES));
        bytes.push(0);
        put(&mut bytes, 24, 1, 4, Endian::Little);
        put(&mut bytes, 30, 1, 2, Endian::Little);
        put(&mut bytes, 48, 4, 4, Endian::Little);
        put(&mut bytes, 54, 1, 2, Endian::Little);
        let len = bytes.len() as u64;
        let mut document = Document::new(MemorySource::new(bytes));
        let mut reader = Reader {
            document: &mut document,
            slice: FileRange {
                offset: FileOffset::new(0),
                len,
            },
            read_bytes: 0,
            text_bytes: 0,
            windows: None,
            read_limit: crate::symbols::MAX_SYMBOL_READ_BYTES,
            text_limit: crate::symbols::MAX_SYMBOL_TEXT_BYTES,
            canceled: None,
        };
        let mut scan = MappingSymbolScan::new(
            &reader,
            (
                section(SHT_SYMTAB, 0, strings_at, 24, 3),
                section(SHT_STRTAB, strings_at, len as usize - strings_at, 0, 0),
                None,
            ),
            (
                Contents::Stored {
                    offset: 0,
                    len: strings_at as u64,
                },
                Contents::Stored {
                    offset: strings_at as u64,
                    len: len - strings_at as u64,
                },
                None,
            ),
            (true, Endian::Little, Machine::Aarch64, 2),
        )
        .unwrap();
        let failure = (0..MAX_SYMBOL_NAME_BYTES)
            .find_map(|_| {
                let mut budget = 7;
                let before = reader.read_bytes;
                let step = scan.step(&mut reader, &mut budget);
                assert_eq!(reader.read_bytes - before, 7 - budget);
                match step {
                    Ok(None) => None,
                    Ok(Some(_)) => panic!("a malformed marker must prevent partial publication"),
                    Err(error) => Some(error),
                }
            })
            .expect("oversized suffix is rejected");
        assert!(
            failure
                .to_string()
                .contains("not terminated within its bound")
        );
    }
}
