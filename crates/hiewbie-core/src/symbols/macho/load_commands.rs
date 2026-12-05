use super::{
    LC_DYSYMTAB, LC_LAZY_LOAD_DYLIB, LC_LOAD_DYLIB, LC_LOAD_UPWARD_DYLIB, LC_LOAD_WEAK_DYLIB,
    LC_REEXPORT_DYLIB, LC_SEGMENT, LC_SEGMENT_64, LC_SYMTAB, Metadata, Reader, Section, Segment,
    Symtab,
};
use crate::ByteSource;
use crate::formats::{Executable, FormatError, MAX_FORMAT_ENTRIES, u32_at, u64_at};
use crate::symbols::MAX_SYMBOL_NAME_BYTES;

#[derive(Clone, Copy, Debug)]
enum Record {
    Header,
    Command,
    Symtab,
    Dysymtab,
    Segment,
    Section,
    Dylib,
    LibraryName,
}

#[derive(Clone, Copy, Debug)]
struct Read {
    at: u64,
    width: usize,
    record: Record,
}

#[derive(Debug)]
struct Sections {
    owner: Segment,
    left: u32,
}

#[derive(Debug)]
pub(super) struct LoadCommands {
    pending: Option<Read>,
    bytes: [u8; 80],
    filled: usize,
    commands_left: u32,
    commands_end: u64,
    command_start: u64,
    command_end: u64,
    sections: Option<Sections>,
    library: Vec<u8>,
    library_start: u64,
    metadata: Metadata,
}

impl Default for LoadCommands {
    fn default() -> Self {
        Self {
            pending: Some(Read {
                at: 0,
                width: 28,
                record: Record::Header,
            }),
            bytes: [0; 80],
            filled: 0,
            commands_left: 0,
            commands_end: 0,
            command_start: 0,
            command_end: 0,
            sections: None,
            library: Vec::new(),
            library_start: 0,
            metadata: Metadata::default(),
        }
    }
}

impl LoadCommands {
    pub(super) fn step<S: ByteSource>(
        &mut self,
        reader: &mut Reader<'_, S>,
        image: &Executable,
        budget: &mut usize,
    ) -> Result<Option<Metadata>, FormatError> {
        for _ in 0..128 {
            let Some(read) = self.pending else {
                return Ok(Some(std::mem::take(&mut self.metadata)));
            };
            let count = (*budget).min(read.width - self.filled);
            if count == 0 {
                break;
            }
            let end = self.filled + count;
            reader.read_into(
                read.at + self.filled as u64,
                &mut self.bytes[self.filled..end],
            )?;
            self.filled = end;
            *budget -= count;
            if end == read.width {
                self.filled = 0;
                self.pending = self.accept(reader, image, read)?;
            }
        }
        Ok(None)
    }

    fn accept<S: ByteSource>(
        &mut self,
        reader: &mut Reader<'_, S>,
        image: &Executable,
        read: Read,
    ) -> Result<Option<Read>, FormatError> {
        let wide = image.bitness == 64;
        let endian = image.endian;
        let word = |at| u32_at(&self.bytes, at, endian);
        match read.record {
            Record::Header => {
                let header_size = if wide { 32 } else { 28 };
                let magic = if wide { 0xfeed_facf } else { 0xfeed_face };
                if word(0) != magic {
                    return Err(
                        reader.invalid("Mach-O symbol metadata does not match the image header", 0)
                    );
                }
                let count = word(16);
                if count as usize > MAX_FORMAT_ENTRIES {
                    return Err(FormatError::Limit {
                        resource: "Mach-O symbol load commands",
                        limit: MAX_FORMAT_ENTRIES,
                    });
                }
                let commands_size = u64::from(word(20));
                reader.range(header_size, commands_size)?;
                self.metadata.two_level = word(24) & 0x80 != 0;
                self.metadata.file_type = word(12);
                self.commands_end = header_size + commands_size;
                self.commands_left = count;
                self.command_end = header_size;
            }
            Record::Command => {
                let kind = word(0);
                let size = u64::from(word(4));
                let alignment = if wide { 8 } else { 4 };
                if size < 8 || size % alignment != 0 || size > self.commands_end - read.at {
                    return Err(reader.invalid(
                        "Mach-O symbol load command has invalid size or alignment",
                        read.at,
                    ));
                }
                self.command_start = read.at;
                self.command_end = read.at + size;
                let (record, width) = match kind {
                    LC_SYMTAB => {
                        if size != 24 || self.metadata.symtab.is_some() {
                            return Err(reader.invalid(
                                "Mach-O LC_SYMTAB is duplicated or has the wrong size",
                                read.at,
                            ));
                        }
                        (Record::Symtab, 24)
                    }
                    LC_DYSYMTAB => {
                        if size != 80 {
                            return Err(
                                reader.invalid("Mach-O LC_DYSYMTAB has the wrong size", read.at)
                            );
                        }
                        if self.metadata.indirect.is_some() {
                            return Err(reader.invalid("duplicate Mach-O LC_DYSYMTAB", read.at));
                        }
                        (Record::Dysymtab, 80)
                    }
                    LC_SEGMENT | LC_SEGMENT_64 => {
                        if (kind == LC_SEGMENT_64) != wide {
                            return Err(reader
                                .invalid("Mach-O segment and symbol widths disagree", read.at));
                        }
                        let width = if wide { 72 } else { 56 };
                        if size < width {
                            return Err(reader.invalid(
                                "Mach-O segment command is too short for symbol sections",
                                read.at,
                            ));
                        }
                        (Record::Segment, width)
                    }
                    LC_LOAD_DYLIB | LC_LOAD_WEAK_DYLIB | LC_REEXPORT_DYLIB | LC_LAZY_LOAD_DYLIB
                    | LC_LOAD_UPWARD_DYLIB => {
                        if size < 24 {
                            return Err(
                                reader.invalid("Mach-O dylib command is too short", read.at)
                            );
                        }
                        (Record::Dylib, 24)
                    }
                    _ => return self.next_command(reader),
                };
                return Ok(Some(Read {
                    at: read.at + 8,
                    width: width as usize - 8,
                    record,
                }));
            }
            Record::Symtab => {
                self.metadata.symtab = Some(Symtab {
                    offset: u64::from(word(0)),
                    count: u64::from(word(4)),
                    strings: u64::from(word(8)),
                    strings_size: u64::from(word(12)),
                });
            }
            Record::Dysymtab => {
                self.metadata.indirect = Some((u64::from(word(48)), u64::from(word(52))));
            }
            Record::Segment => return self.segment(reader, image, read),
            Record::Section => return self.section(reader, image, read),
            Record::Dylib => {
                let name_offset = u64::from(word(0));
                if name_offset < 24 || name_offset >= self.command_end - self.command_start {
                    return Err(
                        reader.invalid("Mach-O dylib name is outside its load command", read.at)
                    );
                }
                self.library_start = self.command_start + name_offset;
                self.library.clear();
                return self.name_chunk(reader, self.library_start).map(Some);
            }
            Record::LibraryName => {
                let chunk = &self.bytes[..read.width];
                if let Some(nul) = chunk.iter().position(|byte| *byte == 0) {
                    self.library.extend_from_slice(&chunk[..nul]);
                    if self.library.is_empty() {
                        return Err(
                            reader.invalid("Mach-O dylib name is empty", self.library_start)
                        );
                    }
                    let name = String::from_utf8_lossy(&self.library).into_owned();
                    reader.retain_text(name.len())?;
                    self.metadata.libraries.push(name);
                } else {
                    self.library.extend_from_slice(chunk);
                    return self
                        .name_chunk(reader, read.at + read.width as u64)
                        .map(Some);
                }
            }
        }
        self.next_command(reader)
    }

    fn next_command<S: ByteSource>(
        &mut self,
        reader: &Reader<'_, S>,
    ) -> Result<Option<Read>, FormatError> {
        let at = self.command_end;
        if self.commands_left == 0 {
            if at != self.commands_end {
                return Err(reader.invalid(
                    "Mach-O command count does not consume the symbol load-command table",
                    at,
                ));
            }
            return Ok(None);
        }
        if self.commands_end - at < 8 {
            return Err(reader.invalid("Mach-O symbol load-command header is truncated", at));
        }
        self.commands_left -= 1;
        Ok(Some(Read {
            at,
            width: 8,
            record: Record::Command,
        }))
    }

    fn name_chunk<S: ByteSource>(
        &self,
        reader: &Reader<'_, S>,
        at: u64,
    ) -> Result<Read, FormatError> {
        if self.library.len() > MAX_SYMBOL_NAME_BYTES {
            return Err(FormatError::Limit {
                resource: "symbol name bytes",
                limit: MAX_SYMBOL_NAME_BYTES,
            });
        }
        if at == self.command_end {
            return Err(reader.invalid("unterminated symbol name", self.library_start));
        }
        let width = (self.command_end - at)
            .min(64)
            .min((MAX_SYMBOL_NAME_BYTES + 1 - self.library.len()) as u64)
            as usize;
        Ok(Read {
            at,
            width,
            record: Record::LibraryName,
        })
    }

    fn segment<S: ByteSource>(
        &mut self,
        reader: &Reader<'_, S>,
        image: &Executable,
        read: Read,
    ) -> Result<Option<Read>, FormatError> {
        let endian = image.endian;
        let word = |at| u32_at(&self.bytes, at, endian);
        let (address, memory_size, file, file_size, initial_protection, count, flags, width) =
            if image.bitness == 64 {
                let wide = |at| u64_at(&self.bytes, at, endian);
                (
                    wide(16),
                    wide(24),
                    wide(32),
                    wide(40),
                    word(52),
                    word(56),
                    word(60),
                    80,
                )
            } else {
                (
                    u64::from(word(16)),
                    u64::from(word(20)),
                    u64::from(word(24)),
                    u64::from(word(28)),
                    word(36),
                    word(40),
                    word(44),
                    68,
                )
            };
        let at = self.command_start;
        if u64::from(count) > MAX_FORMAT_ENTRIES.saturating_sub(self.metadata.sections.len()) as u64
        {
            return Err(FormatError::Limit {
                resource: "Mach-O symbol sections",
                limit: MAX_FORMAT_ENTRIES,
            });
        }
        let next = read.at + read.width as u64;
        if next + u64::from(count) * width != self.command_end {
            return Err(reader.invalid(
                "Mach-O symbol section count does not match the segment command",
                at,
            ));
        }
        address
            .checked_add(memory_size)
            .ok_or_else(|| reader.invalid("Mach-O segment address overflows", at))?;
        reader.range(file, file_size)?;
        let owner = Segment {
            address,
            memory_size,
            file,
            file_size,
            initial_protection,
            backing: if flags & 1 != 0 {
                memory_size.saturating_sub(file_size)
            } else {
                0
            },
        };
        if count == 0 {
            self.metadata.segments.push(owner);
            return self.next_command(reader);
        }
        self.sections = Some(Sections { owner, left: count });
        Ok(Some(Read {
            at: next,
            width: width as usize,
            record: Record::Section,
        }))
    }

    fn section<S: ByteSource>(
        &mut self,
        reader: &Reader<'_, S>,
        image: &Executable,
        read: Read,
    ) -> Result<Option<Read>, FormatError> {
        let endian = image.endian;
        let word = |at| u32_at(&self.bytes, at, endian);
        let section = if image.bitness == 64 {
            Section {
                address: u64_at(&self.bytes, 32, endian),
                size: u64_at(&self.bytes, 40, endian),
                file: u64::from(word(48)),
                kind: word(64) as u8,
                indirect_start: word(68),
                stub_size: word(72),
            }
        } else {
            Section {
                address: u64::from(word(32)),
                size: u64::from(word(36)),
                file: u64::from(word(40)),
                kind: word(56) as u8,
                indirect_start: word(60),
                stub_size: word(64),
            }
        };
        let at = read.at;
        let mut sections = self
            .sections
            .take()
            .ok_or_else(|| reader.invalid("Mach-O section lacks its segment", at))?;
        let owner = &sections.owner;
        let section_end = section
            .address
            .checked_add(section.size)
            .ok_or_else(|| reader.invalid("Mach-O section address overflows", at))?;
        if section.address < owner.address || section_end > owner.address + owner.memory_size {
            return Err(reader.invalid("Mach-O symbol section is outside its segment memory", at));
        }
        if !section.zero_fill() && section.size != 0 {
            if self.metadata.file_type == 1 && section.file < self.commands_end {
                return Err(reader.invalid(
                    "Mach-O object section overlaps its header or load commands",
                    at,
                ));
            }
            let end = owner.file + owner.file_size;
            if section.file < owner.file || section.file > end || section.size > end - section.file
            {
                return Err(reader.invalid(
                    "Mach-O symbol section is outside its segment file bytes",
                    at,
                ));
            }
            reader.range(section.file, section.size)?;
        }
        self.metadata.sections.push(section);
        sections.left -= 1;
        if sections.left == 0 {
            self.metadata.segments.push(sections.owner);
            return self.next_command(reader);
        }
        self.sections = Some(sections);
        Ok(Some(Read {
            at: read.at + read.width as u64,
            ..read
        }))
    }
}
