//! Shared ELF header and table geometry for format and symbol inspection.

use crate::FileOffset;
use crate::formats::{BinaryFormat, Endian, FileRange, FormatError, u16_at, u32_at, u64_at};

pub(crate) const SHN_LORESERVE: u16 = 0xff00;
pub(crate) const SHN_XINDEX: u16 = 0xffff;
const PN_XNUM: u16 = 0xffff;
// This bounds decoded geometry even when offsets refer to a sparse file.
pub(super) const MAX_ELF_TABLE_ENTRIES: usize = 131_072;

#[derive(Clone, Copy)]
pub(super) struct Number {
    pub value: u64,
    pub offset: u64,
    pub width: u64,
}

impl Number {
    fn new(value: impl Into<u64>, offset: u64, width: u64) -> Self {
        Self {
            value: value.into(),
            offset,
            width,
        }
    }
}

pub(crate) struct Table {
    pub(crate) offset: u64,
    pub(crate) stride: usize,
    pub(crate) minimum_stride: usize,
    pub(super) count_field: Number,
    count: usize,
}

impl Table {
    pub(crate) fn count(&self) -> usize {
        self.count
    }

    fn validate(
        &mut self,
        file_len: u64,
        invalid: &impl Fn(&'static str, u64) -> FormatError,
    ) -> Result<(), FormatError> {
        let count = self.count_field.value;
        if count > MAX_ELF_TABLE_ENTRIES as u64 {
            return Err(FormatError::Limit {
                resource: "ELF header table entries",
                limit: MAX_ELF_TABLE_ENTRIES,
            });
        }
        if count == 0 {
            if self.offset > file_len {
                return Err(invalid(
                    "ELF empty table offset is outside the file",
                    self.offset,
                ));
            }
        } else if self.offset == 0
            || self.stride < self.minimum_stride
            || self.offset > file_len
            || count * self.stride as u64 > file_len - self.offset
        {
            return Err(invalid(
                "invalid ELF header table extent or stride",
                self.offset,
            ));
        }
        self.count = count as usize;
        Ok(())
    }
}

pub(crate) struct Layout {
    pub(crate) format: BinaryFormat,
    pub(crate) endian: Endian,
    pub(crate) bitness: u8,
    pub(crate) file_type: u16,
    pub(super) raw_machine: u16,
    pub(super) identification: [u8; 16],
    pub(super) header_version: u32,
    pub(super) entry: u64,
    pub(super) flags: u32,
    pub(super) header_size: u64,
    pub(super) programs: Table,
    pub(crate) sections: Table,
    pub(super) section_names: Number,
    pub(super) stored_table_numbers: [Number; 3],
    pub(crate) section_problem: Option<FormatError>,
    pub(crate) section_name_problem: Option<FormatError>,
}

impl Layout {
    /// The validated section-name string-table index, if one is declared.
    pub(crate) fn section_name_index(&self) -> Option<usize> {
        (self.section_name_problem.is_none() && self.section_names.value != 0)
            .then_some(self.section_names.value as usize)
    }

    pub(crate) fn read(
        slice: FileRange,
        mut read: impl FnMut(u64, &mut [u8]) -> Result<(), FormatError>,
    ) -> Result<Self, FormatError> {
        let invalid = |message, offset| FormatError::Invalid {
            message,
            offset: FileOffset::new(slice.offset.get().saturating_add(offset)),
        };
        let mut identification = [0; 16];
        read(0, &mut identification)?;
        if identification[..4] != *b"\x7fELF" {
            return Err(invalid("invalid ELF identification", 0));
        }
        let (format, bitness, header_size) = match identification[4] {
            1 => (BinaryFormat::Elf32, 32, 52),
            2 => (BinaryFormat::Elf64, 64, 64),
            _ => return Err(FormatError::Unsupported("this ELF class")),
        };
        let (program_size, section_size) = super::entry_sizes(bitness == 64);
        let endian = match identification[5] {
            1 => Endian::Little,
            2 => Endian::Big,
            _ => return Err(FormatError::Unsupported("this ELF byte order")),
        };
        let mut header = [0; 64];
        read(16, &mut header[16..header_size])?;
        // The stored versions are descriptive. The class, byte order and
        // validated extents still determine how to read the tables.
        let header_version = u32_at(&header, 20, endian);

        let (phoff_at, shoff_at, size_at, sh_size_at, sh_link_at) = if bitness == 64 {
            (32, 40, 52, 32, 40)
        } else {
            (28, 32, 40, 20, 24)
        };
        let word_width = u64::from(bitness / 8);
        let word = |bytes: &[u8], at| {
            if bitness == 64 {
                u64_at(bytes, at, endian)
            } else {
                u64::from(u32_at(bytes, at, endian))
            }
        };
        let half = |at| u16_at(&header, at, endian);
        let declared_header_size = usize::from(half(size_at));
        if declared_header_size < header_size || declared_header_size as u64 > slice.len {
            return Err(invalid("invalid ELF declared header size", size_at as u64));
        }
        let raw_program_count = half(size_at + 4);
        let raw_section_count = half(size_at + 8);
        let raw_section_names = half(size_at + 10);
        let mut programs = Table {
            offset: word(&header, phoff_at),
            stride: usize::from(half(size_at + 2)),
            minimum_stride: program_size,
            count_field: Number::new(raw_program_count, (size_at + 4) as u64, 2),
            count: 0,
        };
        let mut sections = Table {
            offset: word(&header, shoff_at),
            stride: usize::from(half(size_at + 6)),
            minimum_stride: section_size,
            count_field: Number::new(raw_section_count, (size_at + 8) as u64, 2),
            count: 0,
        };
        let mut section_names = Number::new(raw_section_names, (size_at + 10) as u64, 2);
        let stored_table_numbers = [programs.count_field, sections.count_field, section_names];
        let section_zero = (|| {
            if sections.offset == 0 {
                if raw_program_count == PN_XNUM {
                    return Err(invalid(
                        "ELF numbering requires section header zero",
                        shoff_at as u64,
                    ));
                }
                return Ok(None);
            }
            if sections.stride < section_size {
                return Err(invalid(
                    "ELF section header entry is too small",
                    (size_at + 6) as u64,
                ));
            }
            let mut zero = [0; 64];
            read(sections.offset, &mut zero[..section_size])?;
            if u32_at(&zero, 4, endian) != 0 {
                return Err(invalid("ELF section zero is not SHT_NULL", sections.offset));
            }
            Ok(Some(zero))
        })();
        let (section_zero, mut section_problem) = match section_zero {
            Ok(zero) => (zero, None),
            Err(error @ FormatError::Document(_)) => return Err(error),
            Err(error) if raw_program_count == PN_XNUM => return Err(error),
            Err(error) => (None, Some(error)),
        };
        if let Some(zero) = &section_zero {
            if raw_program_count == PN_XNUM {
                let at = sh_link_at + 4;
                programs.count_field =
                    Number::new(u32_at(zero, at, endian), sections.offset + at as u64, 4);
                if programs.count_field.value < u64::from(PN_XNUM) {
                    return Err(invalid(
                        "invalid extended ELF program count",
                        programs.count_field.offset,
                    ));
                }
            }
            if raw_section_count == 0 {
                sections.count_field = Number::new(
                    word(zero, sh_size_at),
                    sections.offset + sh_size_at as u64,
                    word_width,
                );
                if sections.count_field.value < u64::from(SHN_LORESERVE) {
                    section_problem = Some(invalid(
                        "invalid extended ELF section count",
                        sections.count_field.offset,
                    ));
                }
            }
            if raw_section_names == SHN_XINDEX {
                section_names = Number::new(
                    u32_at(zero, sh_link_at, endian),
                    sections.offset + sh_link_at as u64,
                    4,
                );
            }
        }
        if programs.count_field.value != 0 && programs.stride < program_size {
            return Err(FormatError::InvalidValue {
                field: "ELF e_phentsize",
                stored: programs.stride as u64,
                expected: program_size as u64,
                offset: FileOffset::new(slice.offset.get().saturating_add((size_at + 2) as u64)),
            });
        }
        programs.validate(slice.len, &invalid)?;
        let section_problem = section_problem.or_else(|| {
            if raw_section_count >= SHN_LORESERVE {
                Some(invalid(
                    "reserved ELF section count",
                    sections.count_field.offset,
                ))
            } else {
                sections.validate(slice.len, &invalid).err()
            }
        });
        let section_name_problem = if section_problem.is_some() {
            None
        } else if (SHN_LORESERVE..SHN_XINDEX).contains(&raw_section_names) {
            Some(invalid(
                "reserved ELF section-name index",
                section_names.offset,
            ))
        } else if raw_section_names == SHN_XINDEX && section_names.value < u64::from(SHN_LORESERVE)
        {
            Some(invalid(
                "invalid extended ELF section-name index",
                section_names.offset,
            ))
        } else if section_names.value != 0 && section_names.value >= sections.count_field.value {
            Some(invalid(
                "ELF section-name index is outside the section table",
                section_names.offset,
            ))
        } else {
            None
        };
        Ok(Self {
            format,
            endian,
            bitness,
            file_type: half(16),
            raw_machine: half(18),
            identification,
            header_version,
            entry: word(&header, 24),
            flags: u32_at(&header, size_at - 4, endian),
            header_size: declared_header_size as u64,
            programs,
            sections,
            section_names,
            stored_table_numbers,
            section_problem,
            section_name_problem,
        })
    }
}
