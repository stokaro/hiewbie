use super::{
    Endian, Executable, FileRange, FormatError, MAX_ELF_PROGRAM_READ_BYTES, MAX_FORMAT_ENTRIES,
    MAX_FORMAT_READ_BYTES, MAX_FORMAT_RECORDS, Machine, Reader, StructureKind, StructureRecord,
    StructureStatus, VirtualAddress, image, u32_at,
};
use crate::{ByteSource, FileOffset, MAX_READ_BYTES};

pub(crate) mod dynamic;
pub(crate) mod identity;
mod inspect;
mod layout;
pub(crate) mod metadata;
mod relocations;

pub(crate) use relocations::relocation_width;
pub(crate) mod sections;
pub(crate) use dynamic::DynamicMetadata;
pub(super) use inspect::inspect;
pub(crate) use layout::{Layout, SHN_LORESERVE, SHN_XINDEX};

const EF_ARM_BE8: u32 = 0x0080_0000;
const EM_PPC64: u32 = 21;
const SHT_PROGBITS: u32 = 1;
const SHF_COMPRESSED: u64 = 0x800;

/// Canonical program and section header entry sizes, in bytes.
pub(super) const fn entry_sizes(wide: bool) -> (usize, usize) {
    if wide { (56, 64) } else { (32, 40) }
}

const HEADER_CHECKS: [&str; 4] = [
    "ELF.ProgramHeaderEntrySize",
    "ELF.SectionHeaderEntrySize",
    "ELF.IdentificationVersion",
    "ELF.HeaderVersion",
];

impl Executable {
    /// The parser's diagnostic for one stored ELF header field. A larger
    /// stride is readable but unusual. A zero stride is normal only for an
    /// empty table. The checked image supplies resolved extended counts.
    pub fn elf_header_note(&self, name: &str) -> Option<String> {
        let wide = match self.format {
            super::BinaryFormat::Elf32 => false,
            super::BinaryFormat::Elf64 => true,
            _ => return None,
        };
        let value = |key| match &self.inspection {
            Some(header) => header.field(key)?.value(),
            None => self
                .fields
                .iter()
                .find(|field| field.name == key)
                .map(|field| field.value),
        };
        let (program, section) = entry_sizes(wide);
        let (field, expected, count) = match name {
            "ELF.IdentificationVersion" | "ELF.HeaderVersion" => {
                let version = value(name)?;
                let field = if name == "ELF.IdentificationVersion" {
                    "EI_VERSION"
                } else {
                    "e_version"
                };
                return (version != 1).then(|| format!("ELF {field} is 0x{version:X}, expected 1"));
            }
            "ELF.ProgramHeaderEntrySize" => ("e_phentsize", program, "ELF.ProgramHeaderCount"),
            "ELF.SectionHeaderEntrySize" => ("e_shentsize", section, "ELF.SectionHeaderCount"),
            _ => return None,
        };
        let stored = value(name)?;
        if stored == expected as u64 || (stored == 0 && value(count)? == 0) {
            return None;
        }
        Some(format!(
            "ELF {field} is {stored} (0x{stored:X}), expected {expected} (0x{expected:X})"
        ))
    }

    /// Nonfatal header diagnostics in the order of HIEW's entry size checks.
    pub fn elf_header_notes(&self) -> impl Iterator<Item = String> + '_ {
        HEADER_CHECKS
            .into_iter()
            .filter_map(|name| self.elf_header_note(name))
    }

    /// Program headers kept as structure records, in table order.
    pub fn elf_programs(&self) -> &[super::ElfProgram] {
        &self.elf_programs
    }

    /// Section headers kept as structure records, in table order.
    pub fn elf_sections(&self) -> &[super::ElfSection] {
        &self.elf_sections
    }

    pub(crate) fn is_powerpc64(&self) -> bool {
        self.machine == Machine::Other(EM_PPC64)
    }

    /// Whether the header names the second ABI of 64-bit PowerPC, which has no
    /// function descriptors.
    fn is_powerpc64_v2(&self) -> bool {
        self.is_powerpc64()
            && self
                .header_value("ELF.Flags")
                .is_some_and(|flags| flags & 3 == 2)
    }

    /// The table of function descriptors, section `.opd`. In the first ABI of
    /// 64-bit PowerPC the entry point and the function symbols are addresses
    /// of descriptors, which hold the address of the code.
    pub(crate) fn function_descriptors(&self) -> Option<FileRange> {
        let section = self
            .elf_sections
            .iter()
            .filter(|_| self.is_powerpc64())
            .find(|section| {
                section.name == ".opd"
                    && section.kind == SHT_PROGBITS
                    && section.flags & SHF_COMPRESSED == 0
            })?;
        let start = self.slice.offset.get().checked_add(section.offset)?;
        Some(FileRange {
            offset: FileOffset::new(start),
            len: section.size,
        })
    }

    pub(crate) fn is_function_descriptor(&self, offset: FileOffset) -> bool {
        if self.is_powerpc64_v2() {
            return false;
        }
        if self.is_entry_descriptor(offset) {
            return true;
        }
        // Without section headers only the segment tells data from code.
        let powerpc64 = self.is_powerpc64() && self.elf_sections.is_empty();
        if powerpc64 || self.is_ia64_image() {
            return self
                .regions
                .iter()
                .find(|region| region.file.contains(offset))
                .is_some_and(|region| !region.executable);
        }
        self.function_descriptors()
            .is_some_and(|range| range.contains(offset))
    }
}

// Include the three encoded forms of extended header counts, up to ten
// fields per retained record, and complete headers for independently kept
// PT_LOAD regions when the structure list is full.
pub(super) const MAX_FIELDS: usize = 23 + 10 * MAX_FORMAT_RECORDS + 8 * MAX_FORMAT_ENTRIES;

pub(super) fn parse<S: ByteSource>(
    reader: &mut Reader<'_, S>,
    generation: u64,
) -> Result<Executable, FormatError> {
    let layout = Layout::read(reader.slice, |at, bytes| reader.read_into(at, bytes))?;
    let machine = match layout.raw_machine {
        3 => Machine::X86,
        62 => Machine::X86_64,
        40 => Machine::Arm,
        183 => Machine::Aarch64,
        value => Machine::Other(u32::from(value)),
    };
    let mut result = image(
        reader,
        generation,
        layout.format,
        machine,
        layout.endian,
        layout.bitness,
    );
    result.add_decode_header("ELF header", reader.range(0, layout.header_size));
    result.add_decode_header(
        "ELF program headers",
        reader.range(
            layout.programs.offset,
            layout.programs.count() as u64 * layout.programs.stride as u64,
        ),
    );
    if layout.section_problem.is_none() {
        result.add_decode_header(
            "ELF section headers",
            reader.range(
                layout.sections.offset,
                layout.sections.count() as u64 * layout.sections.stride as u64,
            ),
        );
    }
    result
        .file_inventory
        .claim(reader.range(0, layout.header_size));
    result.file_inventory.claim(reader.range(
        layout.programs.offset,
        layout.programs.count() as u64 * layout.programs.stride as u64,
    ));
    result.entry = (layout.entry != 0).then_some(VirtualAddress::new(layout.entry));
    let is_64 = layout.bitness == 64;
    let word_width = u64::from(layout.bitness / 8);
    let size_at = if is_64 { 52 } else { 40 };
    if machine == Machine::Arm && layout.flags & EF_ARM_BE8 != 0 {
        if !is_64 && matches!(layout.file_type, 2 | 3) {
            result.arm_be8 = true;
        } else {
            reader.note(
                &mut result,
                "ARM BE8 requires a linked ELF32 image. Using the stored ELF byte order.",
            )?;
        }
    }
    for (name, value, offset, width) in [
        ("Class", u64::from(layout.identification[4]), 4, 1),
        ("Data", u64::from(layout.identification[5]), 5, 1),
        ("Type", u64::from(layout.file_type), 16, 2),
        ("Machine", u64::from(layout.raw_machine), 18, 2),
        ("Entry", layout.entry, 24, word_width),
        (
            "ProgramHeaderOffset",
            layout.programs.offset,
            if is_64 { 32 } else { 28 },
            word_width,
        ),
        (
            "SectionHeaderOffset",
            layout.sections.offset,
            if is_64 { 40 } else { 32 },
            word_width,
        ),
    ] {
        reader.field(&mut result, format!("ELF.{name}"), value, offset, width)?;
    }
    for ((name, field), stored) in [
        ("ProgramHeaderCount", layout.programs.count_field),
        ("SectionHeaderCount", layout.sections.count_field),
        ("SectionNameIndex", layout.section_names),
    ]
    .into_iter()
    .zip(layout.stored_table_numbers)
    {
        reader.field(
            &mut result,
            format!("ELF.{name}"),
            field.value,
            field.offset,
            field.width,
        )?;
        if field.offset != stored.offset {
            reader.field(
                &mut result,
                format!("ELF.{name}Encoded"),
                stored.value,
                stored.offset,
                stored.width,
            )?;
        }
    }

    // Treat identification as a byte string regardless of the image's byte order.
    let mut padding = [0; 8];
    padding[1..].copy_from_slice(&layout.identification[9..]);
    for (name, value, offset, width) in [
        (
            "Magic",
            u64::from(u32_at(&layout.identification, 0, Endian::Big)),
            0,
            4,
        ),
        (
            "IdentificationVersion",
            u64::from(layout.identification[6]),
            6,
            1,
        ),
        ("OsAbi", u64::from(layout.identification[7]), 7, 1),
        ("AbiVersion", u64::from(layout.identification[8]), 8, 1),
        ("IdentificationPadding", u64::from_be_bytes(padding), 9, 7),
        ("HeaderVersion", u64::from(layout.header_version), 20, 4),
        ("Flags", u64::from(layout.flags), size_at - 4, 4),
        ("HeaderSize", layout.header_size, size_at, 2),
        (
            "ProgramHeaderEntrySize",
            layout.programs.stride as u64,
            size_at + 2,
            2,
        ),
        (
            "SectionHeaderEntrySize",
            layout.sections.stride as u64,
            size_at + 6,
            2,
        ),
    ] {
        reader.field(&mut result, format!("ELF.{name}"), value, offset, width)?;
    }

    for name in HEADER_CHECKS {
        if let Some(note) = result.elf_header_note(name) {
            reader.note(&mut result, note)?;
        }
    }
    let table = &layout.programs;
    let size = table.minimum_stride;
    let large_table = table.count() > MAX_FORMAT_ENTRIES;
    let limit = if large_table {
        MAX_ELF_PROGRAM_READ_BYTES
    } else {
        MAX_FORMAT_READ_BYTES
    };
    // Read large tables in blocks even with padding so sparse inputs cannot
    // turn the extended count allowance into one file request per entry.
    let width = if large_table { table.stride } else { size };
    if large_table
        && table.count() as u64 * width as u64 > limit.saturating_sub(reader.read_bytes) as u64
    {
        return Err(FormatError::Limit {
            resource: "read bytes",
            limit,
        });
    }
    let batch = if width == table.stride {
        (MAX_READ_BYTES / width).min(table.count()).max(1)
    } else {
        1
    };
    let mut buffer = vec![0; batch * width];
    let mut dynamic_segment = None;
    let mut multiple_dynamic_segments = false;
    let mut damaged_loads = Vec::new();
    for first in (0..table.count()).step_by(batch) {
        let count = batch.min(table.count() - first);
        let at = table.offset + first as u64 * table.stride as u64;
        let bytes = &mut buffer[..count * width];
        reader.read_into_with_limit(at, bytes, limit)?;
        for (relative, bytes) in bytes.chunks_exact(width).enumerate() {
            let bytes = &bytes[..size];
            let kind = u32_at(bytes, 0, layout.endian);
            if large_table && kind == 0 {
                continue;
            }
            let at = at + relative as u64 * table.stride as u64;
            if kind == 2 {
                multiple_dynamic_segments |= dynamic_segment
                    .replace(dynamic::Segment::read(bytes, at, &layout))
                    .is_some();
            }
            sections::program(
                reader,
                &mut result,
                bytes,
                first + relative,
                kind,
                at,
                &mut damaged_loads,
            )?;
        }
    }
    sections::exclude_damaged_loads(reader, &mut result, &damaged_loads)?;
    if let Some(segment) = dynamic_segment {
        result.elf_dynamic = Some(dynamic::inspect(
            reader,
            &mut result,
            segment,
            multiple_dynamic_segments,
        )?);
    }
    result.elf_sectionless = layout.section_problem.is_none() && layout.sections.count() == 0;
    if let Some(error) = &layout.section_problem {
        result.file_inventory.incomplete = true;
        report_section_problem(
            reader,
            &mut result,
            "ELF.SectionTable",
            reader.range(if is_64 { 40 } else { 32 }, word_width)?,
            format!("ELF section inventory unavailable: {error}"),
        )?;
    } else {
        if let Some(error) = &layout.section_name_problem {
            report_section_problem(
                reader,
                &mut result,
                "ELF.SectionNameTable",
                reader.range(layout.section_names.offset, layout.section_names.width)?,
                format!("ELF section names unavailable: {error}"),
            )?;
        }
        sections::inspect(reader, &mut result, &layout)?;
    }
    Ok(result)
}

fn report_section_problem<S: ByteSource>(
    reader: &Reader<'_, S>,
    image: &mut Executable,
    name: &str,
    record: FileRange,
    detail: String,
) -> Result<(), FormatError> {
    sections::note(reader, image, detail.clone())?;
    sections::push(
        reader,
        image,
        StructureRecord {
            name: name.into(),
            kind: StructureKind::DataDirectory,
            record,
            target: None,
            status: StructureStatus::Unsupported,
            detail,
        },
    )?;
    Ok(())
}
