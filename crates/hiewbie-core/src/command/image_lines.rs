//! What an extension learns about the open file besides its bytes.

use std::fmt::Write;

use crate::encoding::is_display_control;
use crate::formats::nes::{AddressDomain, CartridgeSnapshot, Mapping, MappingStatus, RecordKind};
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
    /// nes SCHEMA GENERATION REVISION MAPPER|- PROFILE
    /// nes-window cpu|ppu ADDRESS BANK|- OFFSET|- STATUS
    /// nes-source OFFSET|- LEN RAW|- MODIFIED ID
    /// nes-target cpu ADDRESS BANK|- OFFSET|- STATUS ID
    /// nes-more OMITTED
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
        if image.nes.is_some()
            && let Ok(snapshot) = self.nes_snapshot()
        {
            append_cartridge(&mut lines, &snapshot);
        }
        lines
    }
}

// Emit complete records in one bounded image import. The portable snapshot
// remains the source of truth for both the terminal and headless consumers.
fn append_cartridge(lines: &mut String, snapshot: &CartridgeSnapshot) {
    fn number(value: Option<u64>) -> String {
        value.map_or_else(|| "-".into(), |n| n.to_string())
    }
    fn mapping(value: Mapping) -> String {
        let domain = if value.domain == AddressDomain::Ppu {
            "ppu"
        } else {
            "cpu"
        };
        let status = match value.status {
            MappingStatus::Fixed => "fixed",
            MappingStatus::Selected => "selected",
            MappingStatus::Unresolved => "unresolved",
            MappingStatus::Ram => "ram",
            MappingStatus::Io => "io",
            MappingStatus::Missing => "missing",
            MappingStatus::Unqualified => "unqualified",
        };
        format!(
            "{domain} {} {} {} {status}",
            value.address,
            number(value.bank),
            number(value.file.map(FileOffset::get))
        )
    }
    let cart = &snapshot.cartridge;
    let _ = writeln!(
        lines,
        "nes {} {} {} {} {}",
        snapshot.schema,
        cart.generation,
        snapshot.context.revision,
        number(cart.mapper.map(u64::from)),
        cart.profile.label()
    );
    for window in snapshot.windows {
        let _ = writeln!(lines, "nes-window {}", mapping(window));
    }
    for (index, record) in snapshot.records.iter().enumerate() {
        // Leave room for a maximum-length identifier, its optional second
        // line and the omission count in a 128 KiB guest buffer.
        if lines.len() > 127 * 1024 {
            let _ = writeln!(lines, "nes-more {}", snapshot.records.len() - index);
            break;
        }
        let id = plain(&record.id);
        if let Some(source) = record.source {
            let _ = writeln!(
                lines,
                "nes-source {} {} {} {} {id}",
                source.logical.get(),
                source.len,
                number(source.raw.map(FileOffset::get)),
                u8::from(source.modified)
            );
        } else {
            let _ = writeln!(lines, "nes-source - 0 - 0 {id}");
        }
        if let RecordKind::Vector { target, .. } | RecordKind::Pointer { target, .. } = record.kind
        {
            let _ = writeln!(lines, "nes-target {} {id}", mapping(target));
        }
    }
}

fn sections(image: &Executable) -> impl Iterator<Item = Section<'_>> {
    let in_slice = |offset: u64, len: u64| FileRange {
        offset: FileOffset::new(image.slice.offset.get().saturating_add(offset)),
        len,
    };
    let pe = image.pe_sections().iter().map(|section| Section {
        name: &section.name,
        file: FileRange {
            offset: section.raw_offset,
            len: section.raw_size,
        },
        address: image
            .rva_to_va(section.rva)
            .ok()
            .map(|address| address.get()),
        memory_size: section.virtual_size,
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
