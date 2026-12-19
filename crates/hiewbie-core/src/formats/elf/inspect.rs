//! The tolerant reading of an ELF header that strict parsing refused
//! (UX register HDR-05, #1037).

use super::super::{
    BinaryFormat, Endian, Executable, FormatError, HeaderInspection, InspectedField,
    MAX_FORMAT_ENTRIES, Machine, Reader, image,
};
use super::layout::MAX_ELF_TABLE_ENTRIES;
use crate::{ByteSource, FileOffset};

const PT_LOAD: u64 = 1;
const PN_XNUM: u64 = 0xffff;
const SHN_LORESERVE: u64 = 0xff00;
/// The tables show at most 17 characters of a section name.
const NAME_LIMIT: u64 = 32;

/// The identification bytes that the header window shows.
const IDENTIFICATION: [(&str, u64, usize); 4] = [
    ("ELF.Magic", 0, 4),
    ("ELF.Class", 4, 1),
    ("ELF.Data", 5, 1),
    ("ELF.IdentificationVersion", 6, 1),
];

/// The header fields after the identification, for ELF32 or ELF64.
fn header_fields(wide: bool) -> [(&'static str, u64, usize); 13] {
    let (word, programs, sections, flags) = if wide {
        (8, 32, 40, 48)
    } else {
        (4, 28, 32, 36)
    };
    let sizes = flags + 4;
    [
        ("ELF.Type", 16, 2),
        ("ELF.Machine", 18, 2),
        ("ELF.HeaderVersion", 20, 4),
        ("ELF.Entry", 24, word),
        ("ELF.ProgramHeaderOffset", programs, word),
        ("ELF.SectionHeaderOffset", sections, word),
        ("ELF.Flags", flags, 4),
        ("ELF.HeaderSize", sizes, 2),
        ("ELF.ProgramHeaderEntrySize", sizes + 2, 2),
        ("ELF.ProgramHeaderCount", sizes + 4, 2),
        ("ELF.SectionHeaderEntrySize", sizes + 6, 2),
        ("ELF.SectionHeaderCount", sizes + 8, 2),
        ("ELF.SectionNameIndex", sizes + 10, 2),
    ]
}

/// The fields of one program header, and its size.
fn program_fields(wide: bool) -> ([(&'static str, u64, usize); 8], usize) {
    if wide {
        (
            [
                ("Type", 0, 4),
                ("Flags", 4, 4),
                ("Offset", 8, 8),
                ("VirtAddr", 16, 8),
                ("PhysAddr", 24, 8),
                ("FileSize", 32, 8),
                ("MemSize", 40, 8),
                ("Align", 48, 8),
            ],
            56,
        )
    } else {
        (
            [
                ("Type", 0, 4),
                ("Offset", 4, 4),
                ("VirtAddr", 8, 4),
                ("PhysAddr", 12, 4),
                ("FileSize", 16, 4),
                ("MemSize", 20, 4),
                ("Flags", 24, 4),
                ("Align", 28, 4),
            ],
            32,
        )
    }
}

/// The fields of one section header, and its size.
fn section_fields(wide: bool) -> ([(&'static str, u64, usize); 10], usize) {
    let word = if wide { 8 } else { 4 };
    let at = |narrow: u64, wide_at: u64| if wide { wide_at } else { narrow };
    (
        [
            ("NameOffset", 0, 4),
            ("Type", 4, 4),
            ("Flags", 8, word),
            ("Addr", at(12, 16), word),
            ("Offset", at(16, 24), word),
            ("Size", at(20, 32), word),
            ("Link", at(24, 40), 4),
            ("Info", at(28, 44), 4),
            ("Align", at(32, 48), word),
            ("EntrySize", at(36, 56), word),
        ],
        if wide { 64 } else { 40 },
    )
}

/// Check the geometry of the program or section header table. Its rows can
/// be listed when the offset, stride and count are stored and the table
/// starts inside the file; otherwise the reason says why not.
fn table(
    inspection: &mut HeaderInspection,
    kind: &str,
    stored: u64,
    minimum: usize,
) -> Result<(u64, u64, u64), &'static str> {
    let name = |field: &str| format!("ELF.{kind}Header{field}");
    let unchecked = if kind == "Program" {
        "The program header table is not stored or not valid"
    } else {
        "The section header table is not stored or not valid"
    };
    let count = inspection.valid(&name("Count")).ok_or(unchecked)?;
    let offset = inspection.valid(&name("Offset")).ok_or(unchecked)?;
    let extended = if kind == "Program" {
        count == PN_XNUM
    } else {
        (count == 0 && offset != 0) || count >= SHN_LORESERVE
    };
    if extended {
        return Err("The table uses an extended count, which only the checked image reads");
    }
    if count == 0 {
        return Err(if kind == "Program" {
            "This file declares no program headers"
        } else {
            "This file declares no section headers"
        });
    }
    if count > MAX_ELF_TABLE_ENTRIES as u64 {
        inspection.reject(&name("Count"), "exceeds the table limit");
    }
    if offset == 0 {
        inspection.reject(&name("Offset"), "is zero for a table with entries");
        return Err(unchecked);
    }
    let stride = inspection.valid(&name("EntrySize")).ok_or(unchecked)?;
    if stride < minimum as u64 {
        inspection.reject(&name("EntrySize"), "is smaller than one header");
        return Err(unchecked);
    }
    if offset >= stored {
        inspection.reject(&name("Offset"), "is past the end of the file");
        return Err(unchecked);
    }
    if count * stride > stored - offset {
        inspection.reject(&name("Count"), "the table ends past the end of the file");
    }
    Ok((offset, stride, count.min(MAX_FORMAT_ENTRIES as u64)))
}

/// Read the ELF header and its header tables as the file stores them, after
/// strict parsing refused the image with `problem` (UX register HDR-05).
/// Each stored value is checked on its own; a byte past the end of the file
/// stays unknown.
pub(in crate::formats) fn inspect<S: ByteSource>(
    reader: &mut Reader<'_, S>,
    generation: u64,
    problem: &str,
) -> Result<Executable, FormatError> {
    let stored = reader.slice.len;
    let mut inspection = HeaderInspection::new(problem);
    let identification = reader.stored(0, 16)?;
    inspection.add_in("", 0, &identification, &IDENTIFICATION, Endian::Big);
    let class = inspection.valid("ELF.Class");
    let data = inspection.valid("ELF.Data");
    if class.is_some_and(|class| !matches!(class, 1 | 2)) {
        inspection.reject("ELF.Class", "is neither 32-bit nor 64-bit");
    }
    if data.is_some_and(|data| !matches!(data, 1 | 2)) {
        inspection.reject("ELF.Data", "is neither little nor big endian");
    }
    if inspection
        .valid("ELF.IdentificationVersion")
        .is_some_and(|version| version != 1)
    {
        inspection.reject("ELF.IdentificationVersion", "is not 1");
    }
    // An unknown class reads as ELF32 and an unknown byte order as little.
    let wide = class == Some(2);
    let endian = if data == Some(2) {
        Endian::Big
    } else {
        Endian::Little
    };
    let header_size: usize = if wide { 64 } else { 52 };
    let bytes = reader.stored(0, header_size)?;
    inspection.add_in("", 0, &bytes, &header_fields(wide), endian);
    if inspection
        .valid("ELF.HeaderVersion")
        .is_some_and(|version| version != 1)
    {
        inspection.reject("ELF.HeaderVersion", "is not 1");
    }
    if inspection
        .valid("ELF.HeaderSize")
        .is_some_and(|size| size < header_size as u64 || size > stored)
    {
        inspection.reject(
            "ELF.HeaderSize",
            "is smaller than the ELF header or past the end of the file",
        );
    }

    let (layout, size) = program_fields(wide);
    let programs = table(&mut inspection, "Program", stored, size);
    if let Ok((offset, stride, count)) = programs {
        for index in 0..count {
            let at = offset + index * stride;
            let bytes = reader.stored(at, size)?;
            inspection.add_in(&format!("Program[{index}]."), at, &bytes, &layout, endian);
        }
    }
    let (layout, size) = section_fields(wide);
    let sections = table(&mut inspection, "Section", stored, size);
    if let Ok((offset, stride, count)) = sections {
        for index in 0..count {
            let at = offset + index * stride;
            let bytes = reader.stored(at, size)?;
            inspection.add_in(&format!("Section[{index}]."), at, &bytes, &layout, endian);
        }
        if let Some(names) = inspection.valid("ELF.SectionNameIndex")
            && names != 0
        {
            if names >= count {
                inspection.reject("ELF.SectionNameIndex", "is outside the section table");
            } else {
                read_names(reader, &mut inspection, names, count, stored)?;
            }
        }
    }
    inspection.entry_problem = entry(&mut inspection, programs.is_ok(), stored);
    let machine = match inspection.valid("ELF.Machine") {
        Some(3) => Machine::X86,
        Some(62) => Machine::X86_64,
        Some(40) => Machine::Arm,
        Some(183) => Machine::Aarch64,
        value => Machine::Other(value.map_or(0, |value| value as u32)),
    };
    let (format, bitness) = if wide {
        (BinaryFormat::Elf64, 64)
    } else {
        (BinaryFormat::Elf32, 32)
    };
    let mut result = image(reader, generation, format, machine, endian, bitness);
    result.inspection = Some(Box::new(inspection));
    Ok(result)
}

/// Read the section names from the string table that `names` selects, when
/// that section's data is stored. A name keeps its stored bytes up to the
/// terminating zero, at most [`NAME_LIMIT`] of them.
fn read_names<S: ByteSource>(
    reader: &mut Reader<'_, S>,
    inspection: &mut HeaderInspection,
    names: u64,
    count: u64,
    stored: u64,
) -> Result<(), FormatError> {
    let table = format!("Section[{names}].");
    let (Some(start), Some(size)) = (
        inspection.valid(&format!("{table}Offset")),
        inspection.valid(&format!("{table}Size")),
    ) else {
        return Ok(());
    };
    if start >= stored {
        return Ok(());
    }
    for index in 0..count {
        let Some(offset) = inspection
            .valid(&format!("Section[{index}].NameOffset"))
            .filter(|offset| *offset < size)
        else {
            continue;
        };
        let at = start + offset;
        let bytes = reader.stored(at, (size - offset).min(NAME_LIMIT) as usize)?;
        let name: Vec<_> = bytes
            .into_iter()
            .take_while(|byte| *byte != Some(0))
            .collect();
        if !name.is_empty() {
            inspection.push(InspectedField::new(
                format!("Section[{index}].Name"),
                at,
                name,
                Endian::Big,
            ));
        }
    }
    Ok(())
}

/// The file offset of the entry point through a stored `PT_LOAD` segment,
/// or why there is none.
fn entry(inspection: &mut HeaderInspection, programs: bool, stored: u64) -> Option<&'static str> {
    let entry = match inspection.valid("ELF.Entry") {
        None => return Some("The entry point is not stored or not valid"),
        Some(0) => return Some("The image declares no entry point"),
        Some(entry) => entry,
    };
    if !programs {
        return Some("The program headers that map the entry are not stored or not valid");
    }
    let mapped = (0..)
        .map_while(|index| {
            inspection
                .field(&format!("Program[{index}].Type"))
                .map(|_| index)
        })
        .find_map(|index| {
            let value = |label: &str| inspection.valid(&format!("Program[{index}].{label}"));
            if value("Type")? != PT_LOAD {
                return None;
            }
            let (address, offset, size) =
                (value("VirtAddr")?, value("Offset")?, value("FileSize")?);
            let delta = entry.checked_sub(address).filter(|delta| *delta < size)?;
            offset
                .checked_add(size)
                .filter(|end| *end <= stored)
                .map(|_| offset + delta)
        });
    match mapped {
        Some(offset) => {
            inspection.entry = Some(FileOffset::new(offset));
            None
        }
        None => Some("The entry point is in no segment that the file stores"),
    }
}
