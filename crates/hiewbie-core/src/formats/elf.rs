use super::{
    Endian, Executable, FileRange, FormatError, MAX_ELF_PROGRAM_READ_BYTES, MAX_FORMAT_ENTRIES,
    MAX_FORMAT_READ_BYTES, Machine, Reader, Region, StructureKind, StructureRecord,
    StructureStatus, VirtualAddress, image, u32_at, u64_at,
};
use crate::{ByteSource, MAX_READ_BYTES};

pub(crate) mod dynamic;
mod layout;
pub(crate) mod metadata;
mod relocations;

pub(crate) use relocations::relocation_width;
pub(crate) mod sections;
pub(crate) use dynamic::DynamicMetadata;
pub(crate) use layout::{Layout, SHN_LORESERVE, SHN_XINDEX};

const EF_ARM_BE8: u32 = 0x0080_0000;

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
            parse_program(reader, &mut result, bytes, first + relative, kind, at)?;
            sections::program(reader, &mut result, bytes, first + relative, kind, at)?;
        }
    }
    if let Some(segment) = dynamic_segment {
        result.elf_dynamic = Some(dynamic::inspect(
            reader,
            &mut result,
            segment,
            multiple_dynamic_segments,
        )?);
    }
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

fn parse_program<S: ByteSource>(
    reader: &Reader<'_, S>,
    result: &mut Executable,
    bytes: &[u8],
    index: usize,
    kind: u32,
    at: u64,
) -> Result<(), FormatError> {
    sections::field(
        reader,
        result,
        format!("Program[{index}].Type"),
        u64::from(kind),
        at,
        4,
    )?;
    if kind != 1 {
        return Ok(());
    }
    let endian = result.endian;
    let bitness = result.bitness;
    let (offset, address, file_size, memory_size, flags, alignment) = if bitness == 64 {
        (
            u64_at(bytes, 8, endian),
            u64_at(bytes, 16, endian),
            u64_at(bytes, 32, endian),
            u64_at(bytes, 40, endian),
            u32_at(bytes, 4, endian),
            u64_at(bytes, 48, endian),
        )
    } else {
        (
            u64::from(u32_at(bytes, 4, endian)),
            u64::from(u32_at(bytes, 8, endian)),
            u64::from(u32_at(bytes, 16, endian)),
            u64::from(u32_at(bytes, 20, endian)),
            u32_at(bytes, 24, endian),
            u64::from(u32_at(bytes, 28, endian)),
        )
    };
    if file_size > memory_size {
        return Err(reader.invalid("ELF load segment has more file bytes than memory", at));
    }
    if alignment > 1 && (!alignment.is_power_of_two() || address % alignment != offset % alignment)
    {
        return Err(reader.invalid("ELF load segment has invalid alignment", at));
    }
    if bitness == 32 && memory_size > (1_u64 << 32) - address {
        return Err(reader.invalid("ELF32 virtual range exceeds 32 bits", at));
    }
    reader.region(
        result,
        Region {
            name: format!("LOAD[{index}]"),
            file: reader.range(offset, file_size)?,
            address: VirtualAddress::new(address),
            memory_size,
            readable: flags & 4 != 0,
            writable: flags & 2 != 0,
            executable: flags & 1 != 0,
            header: reader.range(at, bytes.len() as u64)?,
        },
    )?;
    let scalar_size = u64::from(bitness / 8);
    for (label, value, relative) in [
        ("Offset", offset, if bitness == 64 { 8 } else { 4 }),
        (
            "VirtualAddress",
            address,
            if bitness == 64 { 16 } else { 8 },
        ),
        ("FileSize", file_size, if bitness == 64 { 32 } else { 16 }),
        (
            "MemorySize",
            memory_size,
            if bitness == 64 { 40 } else { 20 },
        ),
        ("Alignment", alignment, if bitness == 64 { 48 } else { 28 }),
    ] {
        sections::field(
            reader,
            result,
            format!("Program[{index}].{label}"),
            value,
            at + relative,
            scalar_size,
        )?;
    }
    Ok(())
}
