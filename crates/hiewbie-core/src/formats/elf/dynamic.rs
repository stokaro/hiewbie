//! Shared ELF program-header and dynamic-tag geometry.

use super::{Layout, sections};
use crate::ByteSource;
use crate::formats::{
    Endian, Executable, FormatError, MAX_ELF_STRUCTURE_READ_BYTES, Machine, Reader, StructureKind,
    StructureRecord, StructureStatus, u32_at, u64_at,
};

pub(crate) const DT_NEEDED: u64 = 1;
pub(crate) const DT_PLTRELSZ: u64 = 2;
pub(crate) const DT_HASH: u64 = 4;
pub(crate) const DT_STRTAB: u64 = 5;
pub(crate) const DT_SYMTAB: u64 = 6;
pub(crate) const DT_RELA: u64 = 7;
pub(crate) const DT_RELASZ: u64 = 8;
pub(crate) const DT_RELAENT: u64 = 9;
pub(crate) const DT_STRSZ: u64 = 10;
pub(crate) const DT_SYMENT: u64 = 11;
pub(crate) const DT_REL: u64 = 17;
pub(crate) const DT_RELSZ: u64 = 18;
pub(crate) const DT_RELENT: u64 = 19;
pub(crate) const DT_PLTREL: u64 = 20;
pub(crate) const DT_JMPREL: u64 = 23;
pub(crate) const DT_RELRSZ: u64 = 35;
pub(crate) const DT_RELR: u64 = 36;
pub(crate) const DT_RELRENT: u64 = 37;
pub(crate) const DT_GNU_HASH: u64 = 0x6fff_fef5;
pub(crate) const DT_VERSYM: u64 = 0x6fff_fff0;
pub(crate) const DT_VERDEF: u64 = 0x6fff_fffc;
pub(crate) const DT_VERDEFNUM: u64 = 0x6fff_fffd;
pub(crate) const DT_VERNEED: u64 = 0x6fff_fffe;
pub(crate) const DT_VERNEEDNUM: u64 = 0x6fff_ffff;

pub(crate) const MAX_DYNAMIC_TAGS: usize = 512;

pub(crate) const fn name(kind: u64) -> &'static str {
    match kind {
        0 => "DT_NULL",
        DT_NEEDED => "DT_NEEDED",
        DT_PLTRELSZ => "DT_PLTRELSZ",
        DT_HASH => "DT_HASH",
        DT_STRTAB => "DT_STRTAB",
        DT_SYMTAB => "DT_SYMTAB",
        DT_RELA => "DT_RELA",
        DT_RELASZ => "DT_RELASZ",
        DT_RELAENT => "DT_RELAENT",
        DT_STRSZ => "DT_STRSZ",
        DT_SYMENT => "DT_SYMENT",
        DT_REL => "DT_REL",
        DT_RELSZ => "DT_RELSZ",
        DT_RELENT => "DT_RELENT",
        DT_PLTREL => "DT_PLTREL",
        DT_JMPREL => "DT_JMPREL",
        DT_RELRSZ => "DT_RELRSZ",
        DT_RELR => "DT_RELR",
        DT_RELRENT => "DT_RELRENT",
        DT_GNU_HASH => "DT_GNU_HASH",
        DT_VERSYM => "DT_VERSYM",
        DT_VERDEF => "DT_VERDEF",
        DT_VERDEFNUM => "DT_VERDEFNUM",
        DT_VERNEED => "DT_VERNEED",
        DT_VERNEEDNUM => "DT_VERNEEDNUM",
        _ => "unknown",
    }
}

pub(crate) fn is_relative_pointer(machine: Machine, bits: u8, kind: u32) -> bool {
    matches!(
        (machine, bits, kind),
        (Machine::X86, 32, 8)
            | (Machine::X86_64, 32 | 64, 8)
            | (Machine::Arm, 32, 23)
            | (Machine::Aarch64, 64, 1027)
    )
}

pub(crate) fn word(bytes: &[u8], at: usize, width: usize, endian: Endian) -> u64 {
    if width == 8 {
        u64_at(bytes, at, endian)
    } else {
        u64::from(u32_at(bytes, at, endian))
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) struct DynamicTag {
    pub kind: u64,
    pub value: u64,
    pub offset: u64,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct DynamicTable {
    pub address: u64,
    pub offset: u64,
    pub length: u64,
    pub tags: Vec<DynamicTag>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) enum DynamicMetadata {
    Table(DynamicTable),
    Unavailable,
}

impl DynamicMetadata {
    /// Whether the linker marked the file as a position-independent program.
    pub(crate) fn is_program(&self) -> bool {
        const DT_FLAGS_1: u64 = 0x6fff_fffb;
        const DF_1_PIE: u64 = 0x0800_0000;
        matches!(self, Self::Table(table) if table
            .tags
            .iter()
            .any(|tag| tag.kind == DT_FLAGS_1 && tag.value & DF_1_PIE != 0))
    }
}

#[derive(Clone, Copy)]
pub(super) struct Segment {
    offset: u64,
    address: u64,
    file_size: u64,
    memory_size: u64,
    header: u64,
}

impl Segment {
    pub(super) fn read(bytes: &[u8], header: u64, layout: &Layout) -> Self {
        let width = usize::from(layout.bitness / 8);
        let get = |at| word(bytes, at, width, layout.endian);
        let start = if width == 8 { 8 } else { 4 };
        Self {
            header,
            offset: get(start),
            address: get(start + width),
            file_size: get(start + 3 * width),
            memory_size: get(start + 4 * width),
        }
    }
}

pub(super) fn inspect<S: ByteSource>(
    reader: &mut Reader<'_, S>,
    image: &mut Executable,
    segment: Segment,
    multiple: bool,
) -> Result<DynamicMetadata, FormatError> {
    match read_table(reader, image, segment, multiple) {
        Ok(table) => Ok(DynamicMetadata::Table(table)),
        Err(error @ FormatError::Document(_)) => Err(error),
        Err(error) => {
            sections::note(
                reader,
                image,
                format!("ELF PT_DYNAMIC unavailable: {error}"),
            )?;
            Ok(DynamicMetadata::Unavailable)
        }
    }
}

fn read_table<S: ByteSource>(
    reader: &mut Reader<'_, S>,
    image: &mut Executable,
    segment: Segment,
    multiple: bool,
) -> Result<DynamicTable, FormatError> {
    let width = usize::from(image.bitness / 8);
    let stride = 2 * width;
    if multiple {
        return Err(reader.invalid("multiple ELF PT_DYNAMIC segments", segment.header));
    }
    if segment.file_size == 0
        || segment.file_size > segment.memory_size
        || !segment.file_size.is_multiple_of(stride as u64)
        || segment.address.checked_add(segment.memory_size).is_none()
        || (image.bitness == 32 && segment.address + segment.memory_size > 1_u64 << 32)
    {
        return Err(reader.invalid("invalid ELF PT_DYNAMIC geometry", segment.header));
    }
    reader.range(segment.offset, segment.file_size)?;
    let count = segment.file_size / stride as u64;
    let limit = count.min(MAX_DYNAMIC_TAGS as u64) as usize;
    let mut bytes = vec![0; limit * stride];
    reader.read_into_with_limit(segment.offset, &mut bytes, MAX_ELF_STRUCTURE_READ_BYTES)?;
    let mut tags = Vec::new();
    for (index, bytes) in bytes.chunks_exact(stride).enumerate() {
        let kind = word(bytes, 0, width, image.endian);
        let value = word(bytes, width, width, image.endian);
        let offset = segment.offset + (index * stride) as u64;
        let label = name(kind);
        if sections::room(reader, image, 1)? {
            sections::push(
                reader,
                image,
                StructureRecord {
                    name: format!("Dynamic[{index}].{label}"),
                    kind: StructureKind::DataDirectory,
                    record: reader.range(offset, stride as u64)?,
                    target: None,
                    status: if label == "unknown" {
                        StructureStatus::Unsupported
                    } else {
                        StructureStatus::Interpreted
                    },
                    detail: format!("ELF PT_DYNAMIC tag 0x{kind:X}; stored value 0x{value:X}"),
                },
            )?;
        }
        if kind == 0 {
            return Ok(DynamicTable {
                address: segment.address,
                offset: segment.offset,
                length: ((index + 1) * stride) as u64,
                tags,
            });
        }
        tags.push(DynamicTag {
            kind,
            value,
            offset,
        });
    }
    if count > MAX_DYNAMIC_TAGS as u64 {
        Err(FormatError::Limit {
            resource: "ELF dynamic tags before DT_NULL",
            limit: MAX_DYNAMIC_TAGS,
        })
    } else {
        Err(reader.invalid("ELF PT_DYNAMIC lacks a DT_NULL terminator", segment.offset))
    }
}
