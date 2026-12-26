//! What an extension learns about the open file besides its bytes.

use std::fmt::Write;

use crate::encoding::is_display_control;
use crate::formats::{Executable, FileRange};
use crate::{ByteSource, Editor, FileOffset};

/// `SHT_NULL`: an entry that describes no section.
const ELF_UNUSED: u32 = 0;
/// `SHT_NOBITS`: the section has no bytes in the file.
const ELF_NO_BYTES: u32 = 8;
/// `SHF_ALLOC`: the section has an address when the program runs.
const ELF_ALLOCATED: u64 = 2;

struct Section<'a> {
    name: &'a str,
    /// What the header says; the range can reach beyond the image.
    file: FileRange,
    address: Option<u64>,
    memory_size: u64,
}

impl<S: ByteSource> Editor<S> {
    /// The name of the open file, without its directory.
    pub fn set_file_name(&mut self, name: &str) {
        self.file_name = plain(name);
    }

    pub fn file_name(&self) -> &str {
        &self.file_name
    }

    /// The file, the view and the executable image for an extension that reads
    /// them. One line each, a word and its values, which are decimal:
    ///
    /// ```text
    /// input OFFSET                           where the input starts in the file
    /// name TEXT                              the file's name
    /// view hex|text|code
    /// decoder NAME                           as in the decoder chooser
    /// format NAME
    /// machine NAME
    /// base ADDRESS
    /// entry ADDRESS
    /// region OFFSET LEN ADDRESS MEMORY rwx NAME
    /// section OFFSET LEN ADDRESS|- MEMORY NAME
    /// ```
    ///
    /// Regions are what the loader maps and translate addresses. Sections are
    /// the named parts in the section table. A line whose value is unknown is
    /// left out.
    pub fn image_lines(&mut self, input: FileOffset) -> String {
        self.refresh_analysis();
        let mut lines = format!("input {}\n", input.get());
        let mut line = |word: &str, value: &dyn std::fmt::Display| {
            let _ = writeln!(lines, "{word} {value}");
        };
        if !self.file_name.is_empty() {
            line("name", &self.file_name);
        }
        line("view", &self.mode().to_string().to_ascii_lowercase());
        if let Some(mode) = self.decode_context().mode {
            line("decoder", &mode);
        }
        let Some(image) = self.executable() else {
            return lines;
        };
        line("format", &image.format);
        line("machine", &image.machine);
        if let Some(base) = image.image_base {
            line("base", &base.get());
        }
        if let Some(entry) = image.entry {
            line("entry", &entry.get());
        }
        for region in &image.regions {
            let flag = |set, letter| if set { letter } else { '-' };
            let _ = writeln!(
                lines,
                "region {} {} {} {} {}{}{} {}",
                region.file.offset.get(),
                region.file.len,
                region.address.get(),
                region.memory_size,
                flag(region.readable, 'r'),
                flag(region.writable, 'w'),
                flag(region.executable, 'x'),
                plain(&region.name),
            );
        }
        let end = image
            .slice
            .end()
            .map_or(self.document.len(), |end| end.get());
        for section in sections(image) {
            let address = section
                .address
                .map_or_else(|| "-".to_owned(), |address| address.to_string());
            let start = section.file.offset.get();
            let _ = writeln!(
                lines,
                "section {start} {} {address} {} {}",
                section.file.len.min(end.saturating_sub(start)),
                section.memory_size,
                plain(section.name),
            );
        }
        lines
    }
}

fn sections(image: &Executable) -> impl Iterator<Item = Section<'_>> {
    let in_slice = |offset: u64, len: u64| FileRange {
        offset: FileOffset::new(image.slice.offset.get().saturating_add(offset)),
        len,
    };
    let object = image.coff_object().is_some();
    let pe = image.pe_sections().iter().map(move |section| Section {
        name: &section.name,
        file: FileRange {
            offset: section.raw_offset,
            // `.bss` of an object file has a size, but no place in the file.
            len: if object && section.raw_offset == image.slice.offset {
                0
            } else {
                section.raw_size
            },
        },
        address: image
            .rva_to_va(section.rva)
            .ok()
            .map(|address| address.get()),
        // No linker has given a section of an object file its virtual size.
        memory_size: if object {
            section.raw_size
        } else {
            section.virtual_size
        },
    });
    let elf = image
        .elf_sections()
        .iter()
        .filter(|section| section.kind != ELF_UNUSED)
        .map(move |section| Section {
            name: &section.name,
            file: in_slice(
                section.offset,
                if section.kind == ELF_NO_BYTES {
                    0
                } else {
                    section.size
                },
            ),
            address: (section.flags & ELF_ALLOCATED != 0).then_some(section.address),
            memory_size: section.size,
        });
    let macho = image.macho_sections().iter().map(move |section| Section {
        name: &section.name,
        file: in_slice(
            u64::from(section.offset),
            // S_ZEROFILL, S_GB_ZEROFILL and S_THREAD_LOCAL_ZEROFILL.
            if matches!(section.flags & 0xff, 1 | 0xc | 0x12) {
                0
            } else {
                section.size
            },
        ),
        address: Some(section.address),
        memory_size: section.size,
    });
    pe.chain(elf).chain(macho)
}

/// A name from the file or the system as a part of one line that an extension
/// may show again.
fn plain(name: &str) -> String {
    name.chars()
        .map(|character| {
            if is_display_control(character) {
                '?'
            } else {
                character
            }
        })
        .collect()
}
