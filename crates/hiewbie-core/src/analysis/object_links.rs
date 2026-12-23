//! Branches inside a relocatable ELF file.
//!
//! Its sections have no virtual addresses yet, so Code shows file offsets.
//! HIEW 8.63 marks every branch there with `X` and does not follow it. The
//! decoder of an extension can name files that come only in this form, such as
//! eBPF programs, so its branches have keys when the file itself settles the
//! target: the target is in the section of the instruction, and no relocation
//! changes the bytes of the instruction.

use std::ops::Range;

use super::{Analysis, elf_file_type};
use crate::formats::{Executable, MAX_FORMAT_ENTRIES, elf::dynamic::word};
use crate::{ByteSource, Document, DocumentRevision, Error, FileOffset};

const ET_REL: u64 = 1;
const SHT_RELA: u32 = 4;
const SHT_NOBITS: u32 = 8;
const SHT_REL: u32 = 9;
/// Packed tables: `SHT_CREL`, `SHT_ANDROID_REL` and `SHT_ANDROID_RELA`.
const PACKED_TABLES: [u32; 3] = [0x4000_0014, 0x6000_0001, 0x6000_0002];
const SHF_COMPRESSED: u64 = 0x800;
/// The most relocation entries read for one section.
const MAX_ENTRIES: u64 = 1 << 16;
/// A multiple of every entry size: 8, 12, 16 and 24 bytes.
const CHUNK: usize = 48 * 1024;

/// The section of the last rows and the offsets that relocations change.
#[derive(Debug)]
pub(super) struct ObjectSection {
    revision: DocumentRevision,
    file: Range<u64>,
    /// Sorted file offsets. `None` when the tables were not read in full.
    relocated: Option<Vec<u64>>,
}

impl ObjectSection {
    fn links(&self, instruction: Range<u64>, target: u64) -> bool {
        self.file.contains(&target)
            && self.relocated.as_ref().is_some_and(|sites| {
                let next = sites.partition_point(|&site| site < instruction.start);
                sites.get(next).is_none_or(|&site| site >= instruction.end)
            })
    }
}

/// Whether every row of the file is at its file offset.
fn is_object_file(image: &Executable) -> bool {
    image.regions.is_empty() && elf_file_type(image) == Some(ET_REL)
}

impl Analysis {
    pub(super) fn shows_object_file(&self) -> bool {
        self.active_map().is_none() && self.executable.as_ref().is_some_and(is_object_file)
    }

    /// Whether the branch in the bytes at `instruction` of an object file
    /// leads to file offset `target`.
    pub(super) fn links_in_object<S: ByteSource>(
        &mut self,
        document: &mut Document<S>,
        instruction: Range<u64>,
        target: u64,
    ) -> Result<bool, Error> {
        if !self.shows_object_file() {
            return Ok(false);
        }
        let revision = document.revision()?;
        let known = self.object_section.as_ref().is_some_and(|section| {
            section.revision == revision && section.file.contains(&instruction.start)
        });
        if !known {
            let Some(image) = &self.executable else {
                return Ok(false);
            };
            self.object_section = read_section(document, image, revision, instruction.start)?;
        }
        Ok(self
            .object_section
            .as_ref()
            .is_some_and(|section| section.links(instruction, target)))
    }
}

fn read_section<S: ByteSource>(
    document: &mut Document<S>,
    image: &Executable,
    revision: DocumentRevision,
    offset: u64,
) -> Result<Option<ObjectSection>, Error> {
    let sections = image.elf_sections();
    let base = image.slice.offset.get();
    let bytes_of = |offset: u64, size: u64| {
        let start = base.checked_add(offset)?;
        Some(start..start.checked_add(size)?)
    };
    let Some((section, file)) = sections
        .iter()
        .filter(|section| !matches!(section.kind, 0 | SHT_NOBITS))
        .filter_map(|section| Some((section, bytes_of(section.offset, section.size)?)))
        .find(|(_, file)| file.contains(&offset))
    else {
        return Ok(None);
    };
    let mut relocated = Some(Vec::new());
    // A longer section table is cut, and a relocation table can be missing.
    if sections.len() >= MAX_FORMAT_ENTRIES {
        relocated = None;
    }
    let tables = sections.iter().filter(|table| {
        usize::try_from(table.info) == Ok(section.index)
            && (matches!(table.kind, SHT_REL | SHT_RELA) || PACKED_TABLES.contains(&table.kind))
    });
    let (width, endian) = (usize::from(image.bitness / 8), image.endian);
    for table in tables {
        let Some(sites) = &mut relocated else {
            break;
        };
        let entry = width * if table.kind == SHT_RELA { 3 } else { 2 };
        let count = table.size / entry as u64;
        let range = bytes_of(table.offset, table.size).filter(|range| range.end <= document.len());
        let Some(range) = range.filter(|_| {
            !PACKED_TABLES.contains(&table.kind)
                && table.flags & SHF_COMPRESSED == 0
                && table.size.is_multiple_of(entry as u64)
                && sites.len() as u64 + count <= MAX_ENTRIES
        }) else {
            relocated = None;
            break;
        };
        let mut buffer = vec![0; CHUNK];
        let mut at = range.start;
        while at < range.end {
            let length = (range.end - at).min(CHUNK as u64) as usize;
            let read = document.read_at(FileOffset::new(at), &mut buffer[..length])?;
            if read != length {
                return Ok(None);
            }
            sites.extend(buffer[..length].chunks_exact(entry).filter_map(|entry| {
                // The first field is the offset in the section.
                file.start.checked_add(word(entry, 0, width, endian))
            }));
            at += length as u64;
        }
    }
    if let Some(sites) = &mut relocated {
        sites.sort_unstable();
    }
    Ok(Some(ObjectSection {
        revision,
        file,
        relocated,
    }))
}

#[cfg(test)]
#[path = "object_links_tests.rs"]
mod tests;
