//! Go 1.18+ pclntab names for linked, file-backed functions.
//!
//! The layout follows Go's debug/gosym and linker's PCLN records. The table is
//! an index to names and code ranges, never a source of speculative branches.

use std::collections::BTreeMap;

use crate::formats::{BinaryFormat, Executable, FileRange, StructureStatus, VirtualAddress};
use crate::{ByteSource, Document, FileOffset, MAX_READ_BYTES};

use super::{MAX_SYMBOL_NAME_BYTES, u32_at, u64_at};

const MAX_TABLE_BYTES: u64 = 16 * 1024 * 1024;
const MAX_PE_BUILD_INFO_BYTES: u64 = 64 * 1024;
const MAX_FUNCTIONS: usize = 131_072;
const MAX_NAMES_BYTES: usize = 4 * 1024 * 1024;
const GO_BUILD_INFO: &[u8] = b"\xFF Go buildinf:";
const GO118_MAGIC: u32 = 0xffff_fff0;
const GO120_MAGIC: u32 = 0xffff_fff1;

#[derive(Debug)]
pub(crate) struct GoFunction {
    pub name: String,
    pub code: FileRange,
}

pub(crate) fn functions<S: ByteSource>(
    document: &mut Document<S>,
    image: &Executable,
) -> Option<BTreeMap<FileOffset, GoFunction>> {
    if image.regions.len() > 64 {
        return None;
    }
    let (range, scan) = match image.format {
        BinaryFormat::Elf32 | BinaryFormat::Elf64 => {
            let mut candidates = image.elf_sections().iter().filter(|section| {
                matches!(
                    section.name.as_str(),
                    ".gopclntab" | ".data.rel.ro.gopclntab"
                ) && section.kind == 1
                    && section.flags & 0x800 == 0
            });
            let section = candidates.next()?;
            if candidates.next().is_some() {
                return None;
            }
            (
                FileRange {
                    offset: FileOffset::new(section.offset),
                    len: section.size,
                },
                false,
            )
        }
        BinaryFormat::MachO32 | BinaryFormat::MachO64 => {
            let mut candidates = image
                .macho_sections()
                .iter()
                .filter(|section| section.name == "__gopclntab")
                .filter_map(|section| image.records.get(section.record))
                .filter(|record| record.status == StructureStatus::Interpreted)
                .filter_map(|record| record.target);
            let section = candidates.next()?;
            if candidates.next().is_some() {
                return None;
            }
            (section, false)
        }
        BinaryFormat::Pe32 | BinaryFormat::Pe64 => {
            let info = pe_section(image, ".data")?;
            let info = FileRange {
                len: info.len.min(MAX_PE_BUILD_INFO_BYTES),
                ..info
            };
            let info = read_range(document, image, info)?;
            if !info
                .windows(GO_BUILD_INFO.len())
                .any(|window| window == GO_BUILD_INFO)
            {
                return None;
            }
            (pe_section(image, ".rdata")?, true)
        }
        _ => return None,
    };
    let bytes = read_range(document, image, range)?;
    if !scan {
        return parse(&bytes, image);
    }
    let mut candidates = bytes
        .as_chunks::<4>()
        .0
        .iter()
        .enumerate()
        .filter(|(_, magic)| matches!(u32_at(*magic, 0, image.endian), GO118_MAGIC | GO120_MAGIC))
        .filter(|(index, _)| {
            bytes
                .get(index * 4 + 4..index * 4 + 8)
                .is_some_and(|header| valid_prefix(header, image))
        });
    // Do not repeatedly parse a decoy table inside a malformed PE section.
    let (index, _) = candidates.next()?;
    if candidates.next().is_some() {
        return None;
    }
    parse(&bytes[index * 4..], image)
}

fn pe_section(image: &Executable, name: &str) -> Option<FileRange> {
    let mut sections = image
        .pe_sections()
        .iter()
        .filter(|section| section.name == name);
    let section = sections.next()?;
    (sections.next().is_none() && section.unavailable.is_none()).then_some(FileRange {
        offset: section.raw_offset,
        len: section.raw_size.min(section.virtual_size),
    })
}

fn read_range<S: ByteSource>(
    document: &mut Document<S>,
    image: &Executable,
    range: FileRange,
) -> Option<Vec<u8>> {
    let end = range.end().ok()?;
    if range.len == 0
        || range.len > MAX_TABLE_BYTES
        || range.offset < image.slice.offset
        || end > image.slice.end().ok()?
        || end.get() > document.len()
    {
        return None;
    }
    let mut bytes = vec![0; usize::try_from(range.len).ok()?];
    for (index, chunk) in bytes.chunks_mut(MAX_READ_BYTES).enumerate() {
        let at = range
            .offset
            .get()
            .checked_add((index * MAX_READ_BYTES) as u64)?;
        if document.read_at(FileOffset::new(at), chunk).ok()? != chunk.len() {
            return None;
        }
    }
    Some(bytes)
}

fn valid_prefix(header: &[u8], image: &Executable) -> bool {
    matches!(header, [0, 0, 1 | 2 | 4, 4 | 8]) && header[3] * 8 == image.bitness
}

fn text_base(image: &Executable) -> Option<u64> {
    match image.format {
        BinaryFormat::Elf32 | BinaryFormat::Elf64 => image
            .elf_sections()
            .iter()
            .find(|section| section.name == ".text" && section.flags & 4 != 0)
            .map(|section| section.address),
        BinaryFormat::MachO32 | BinaryFormat::MachO64 => image
            .macho_sections()
            .iter()
            .find(|section| section.name == "__text" && section.segment == "__TEXT")
            .map(|section| section.address),
        BinaryFormat::Pe32 | BinaryFormat::Pe64 => {
            let section = image.pe_sections().iter().find(|section| {
                section.name == ".text" && section.characteristics & 0x2000_0000 != 0
            })?;
            image.image_base?.get().checked_add(section.rva.get())
        }
        _ => None,
    }
}

fn parse(bytes: &[u8], image: &Executable) -> Option<BTreeMap<FileOffset, GoFunction>> {
    let endian = image.endian;
    if !valid_prefix(bytes.get(4..8)?, image)
        || !matches!(u32_at(bytes, 0, endian), GO118_MAGIC | GO120_MAGIC)
    {
        return None;
    }
    let width = usize::from(bytes[7]);
    let word = |index: usize| {
        let word = bytes.get(8 + index * width..8 + (index + 1) * width)?;
        Some(if width == 8 {
            u64_at(word, 0, endian)
        } else {
            u64::from(u32_at(word, 0, endian))
        })
    };
    let count = usize::try_from(word(0)?).ok()?;
    if !(1..=MAX_FUNCTIONS).contains(&count) {
        return None;
    }
    let base = match word(2)? {
        0 => text_base(image)?,
        start => start,
    };
    let mut offsets = [0; 5];
    for (index, offset) in offsets.iter_mut().enumerate() {
        *offset = usize::try_from(word(index + 3)?).ok()?;
    }
    if offsets[0] < 8 + 8 * width || !offsets.windows(2).all(|pair| pair[0] <= pair[1]) {
        return None;
    }
    let names = bytes.get(offsets[0]..offsets[1])?;
    let functions = bytes.get(offsets[4]..)?;
    let table_bytes = count * 8 + 4;
    let entries = functions.get(..table_bytes)?;
    let mut result = BTreeMap::new();
    let mut name_bytes = 0;
    for index in 0..count {
        let entry = u32_at(entries, index * 8, endian);
        let next = u32_at(entries, index * 8 + 8, endian);
        if next <= entry {
            return None;
        }
        let function = u32_at(entries, index * 8 + 4, endian) as usize;
        if function < table_bytes {
            return None;
        }
        let record = functions.get(function..function.checked_add(8)?)?;
        if u32_at(record, 0, endian) != entry {
            return None;
        }
        let name = names.get(u32_at(record, 4, endian) as usize..)?;
        let name_end = name
            .iter()
            .take(MAX_SYMBOL_NAME_BYTES + 1)
            .position(|byte| *byte == 0)?;
        let name = std::str::from_utf8(&name[..name_end]).ok()?;
        if name.is_empty() || name.chars().any(char::is_control) {
            continue;
        }
        name_bytes += name.len();
        if name_bytes > MAX_NAMES_BYTES {
            return None;
        }
        let start = base.checked_add(u64::from(entry))?;
        let end = base.checked_add(u64::from(next))?;
        let start = image.va_to_file(VirtualAddress::new(start)).ok()?;
        let last = image
            .va_to_file(VirtualAddress::new(end.checked_sub(1)?))
            .ok()?;
        let len = u64::from(next - entry);
        if last.get().checked_sub(start.get())? != len - 1
            || !image.regions.iter().any(|region| {
                region.executable && region.file.contains(start) && region.file.contains(last)
            })
        {
            return None;
        }
        let definition = GoFunction {
            name: name.to_owned(),
            code: FileRange { offset: start, len },
        };
        if result.insert(definition.code.offset, definition).is_some() {
            return None;
        }
    }
    (!result.is_empty()).then_some(result)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{MemorySource, formats, isa_images};

    #[test]
    fn pclntab_checks_function_records_and_their_file_ranges() {
        let source = isa_images::elf(
            isa_images::Header {
                machine: 62,
                wide: true,
                big: false,
                flags: 0,
            },
            &[0x90; 32],
        );
        let mut document = Document::new(MemorySource::new(source));
        let image = formats::inspect(&mut document, None).unwrap().unwrap();
        let address = image.entry.unwrap().get();
        let mut data = Vec::new();
        data.extend_from_slice(&GO120_MAGIC.to_le_bytes());
        data.extend_from_slice(&[0, 0, 1, 8]);
        for word in [2, 0, address, 72, 96, 96, 96, 96] {
            data.extend_from_slice(&word.to_le_bytes());
        }
        data.extend_from_slice(b"main.start\0main.worker\0\0");
        for word in [0u32, 20, 8, 28, 16, 0, 0, 8, 11] {
            data.extend_from_slice(&word.to_le_bytes());
        }
        let result = parse(&data, &image).unwrap();
        assert_eq!(result.len(), 2);
        let functions: Vec<_> = result.values().collect();
        assert_eq!(functions[0].name, "main.start");
        assert_eq!(functions[1].name, "main.worker");
        assert_eq!(functions[1].code.offset.get(), isa_images::ELF_OFFSET + 8);
        assert_eq!(functions[1].code.len, 8);
        assert!(parse(&data[..data.len() - 1], &image).is_none());
        let mut unmapped = data.clone();
        unmapped[112..116].copy_from_slice(&32_000u32.to_le_bytes());
        assert!(parse(&unmapped, &image).is_none());
        data[100..104].copy_from_slice(&4u32.to_le_bytes());
        assert!(parse(&data, &image).is_none());
    }
}
