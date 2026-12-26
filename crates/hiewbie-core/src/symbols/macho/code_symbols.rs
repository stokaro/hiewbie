//! The symbols that Decode and Hex show for the bytes of a Mach-O file.

use super::{Metadata, N_SECT, N_STAB, N_TYPE, Section, Symtab, load_commands};
use crate::formats::{Executable, FormatError};
use crate::symbols::{MAX_SYMBOL_NAME_BYTES, MAX_SYMBOLS, Reader, cut_name, u32_at, u64_at};
use crate::{ByteSource, Document, Error, FileOffset, file_text};

/// The place of one name.
#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
struct Entry {
    offset: FileOffset,
    /// The order in the file: the first symbol of an address wins.
    order: u32,
    string: u32,
    import: bool,
}

/// The first symbol of each byte that has one. The names stay in the file,
/// because a large program has hundreds of thousands of them and a screen
/// shows a few.
#[derive(Clone, Debug, Default)]
pub(crate) struct MachCodeSymbols {
    entries: Vec<Entry>,
    /// The string table in the file.
    strings: u64,
    strings_size: u64,
}

/// The name of a byte.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct MachCodeSymbol {
    pub name: String,
    /// The byte is the first one of a stub or a pointer that the loader binds
    /// to this symbol of another file.
    pub import: bool,
}

impl MachCodeSymbols {
    pub(in crate::symbols) fn read<S: ByteSource>(
        reader: &mut Reader<'_, S>,
        image: &Executable,
    ) -> Result<Self, FormatError> {
        let metadata = load_commands(reader, image)?;
        let Some(symtab) = &metadata.symtab else {
            return Ok(Self::default());
        };
        let mut found = Self {
            entries: Vec::new(),
            strings: reader
                .range(symtab.strings, symtab.strings_size)?
                .offset
                .get(),
            strings_size: symtab.strings_size,
        };
        let names = found.read_table(reader, image, &metadata, symtab)?;
        // A damaged table of imports leaves the symbols of the file.
        let imports = found.entries.len();
        if found
            .read_imports(reader, image, &metadata, &names)
            .is_err()
        {
            found.entries.truncate(imports);
        }
        found.entries.sort_unstable();
        found.entries.dedup_by_key(|entry| entry.offset);
        Ok(found)
    }

    /// Read the symbols that have a place in the file. Returns the string
    /// index of every record, for the table of imports.
    fn read_table<S: ByteSource>(
        &mut self,
        reader: &mut Reader<'_, S>,
        image: &Executable,
        metadata: &Metadata,
        symtab: &Symtab,
    ) -> Result<Vec<u32>, FormatError> {
        let width = if image.bitness == 64 { 16 } else { 12 };
        reader.table(symtab.offset, symtab.count, width)?;
        let count = symtab.count.min(MAX_SYMBOLS as u64);
        let mut names = Vec::new();
        let mut bytes = vec![0; 1024 * width as usize];
        let mut index = 0;
        while index < count {
            let rows = (count - index).min(1024);
            let part = &mut bytes[..(rows * width) as usize];
            reader.read_into(symtab.offset + index * width, part)?;
            for record in part.chunks_exact(width as usize) {
                let string = u32_at(record, 0, image.endian);
                let order = names.len() as u32;
                names.push(string);
                let (flags, section) = (record[4], record[5]);
                if flags & N_STAB != 0 || flags & N_TYPE != N_SECT || string == 0 {
                    continue;
                }
                let value = if image.bitness == 64 {
                    u64_at(record, 8, image.endian)
                } else {
                    u64::from(u32_at(record, 8, image.endian))
                };
                let place = usize::from(section)
                    .checked_sub(1)
                    .and_then(|ordinal| metadata.sections.get(ordinal))
                    .and_then(|section| file_place(section, value));
                if let Some(at) = place
                    && let Ok(range) = reader.range(at, 1)
                {
                    self.entries.push(Entry {
                        offset: range.offset,
                        order,
                        string,
                        import: false,
                    });
                }
            }
            index += rows;
        }
        Ok(names)
    }

    fn read_imports<S: ByteSource>(
        &mut self,
        reader: &mut Reader<'_, S>,
        image: &Executable,
        metadata: &Metadata,
        names: &[u32],
    ) -> Result<(), FormatError> {
        let Some((offset, count)) = metadata.indirect else {
            return Ok(());
        };
        reader.table(offset, count, 4)?;
        for section in &metadata.sections {
            let Some((width, slots)) = import_slots(section, u64::from(image.bitness / 8), count)
            else {
                continue;
            };
            for slot in 0..slots {
                if self.entries.len() >= 2 * MAX_SYMBOLS {
                    return Ok(());
                }
                let record = offset + (u64::from(section.indirect_start) + slot) * 4;
                let index = u32_at(&reader.read::<4>(record)?, 0, image.endian);
                // The two high bits mark a local or an absolute symbol, which
                // has no record.
                let Some(&string) = names.get(index as usize).filter(|&&string| string != 0) else {
                    continue;
                };
                self.entries.push(Entry {
                    offset: reader.range(section.file + slot * width, width)?.offset,
                    order: u32::MAX,
                    string,
                    import: true,
                });
            }
        }
        Ok(())
    }

    /// The name of the byte at `offset`. `saved` reads the bytes on disk, for
    /// a table that was read before an edit.
    pub(crate) fn name_at<S: ByteSource>(
        &self,
        document: &mut Document<S>,
        offset: FileOffset,
        saved: bool,
    ) -> Option<MachCodeSymbol> {
        let found = self
            .entries
            .binary_search_by_key(&offset, |entry| entry.offset)
            .ok()?;
        let entry = self.entries[found];
        let left = self.strings_size.checked_sub(u64::from(entry.string))?;
        let room = left.min(MAX_SYMBOL_NAME_BYTES as u64 + 1) as usize;
        let mut name = Vec::new();
        while name.len() < room {
            let mut part = [0; 256];
            let part = &mut part[..(room - name.len()).min(256)];
            let at = FileOffset::new(self.strings + u64::from(entry.string) + name.len() as u64);
            if read(document, at, part, saved).ok()? != part.len() {
                return None;
            }
            if let Some(end) = part.iter().position(|&byte| byte == 0) {
                name.extend_from_slice(&part[..end]);
                return (!name.is_empty()).then(|| MachCodeSymbol {
                    name: file_text(&name),
                    import: entry.import,
                });
            }
            name.extend_from_slice(part);
        }
        // A string that has no end is not a name.
        (name.len() > MAX_SYMBOL_NAME_BYTES).then(|| {
            cut_name(&mut name);
            MachCodeSymbol {
                name: file_text(&name),
                import: entry.import,
            }
        })
    }
}

fn read<S: ByteSource>(
    document: &mut Document<S>,
    at: FileOffset,
    out: &mut [u8],
    saved: bool,
) -> Result<usize, Error> {
    if saved {
        document.read_source_at(at, out)
    } else {
        document.read_at(at, out)
    }
}

/// The size and the number of the stubs or pointers in a section that take
/// their symbols from the table of imports with `count` records.
fn import_slots(section: &Section, pointer: u64, count: u64) -> Option<(u64, u64)> {
    let width = match section.kind {
        // Pointers that the loader binds at once, later, or for a thread.
        0x6 | 0x7 | 0x10 | 0x14 => pointer,
        0x8 => u64::from(section.stub_size),
        _ => return None,
    };
    let slots = section.size.checked_div(width)?;
    let left = count.checked_sub(u64::from(section.indirect_start))?;
    Some((width, slots.min(left)))
}

/// The byte of the file at an address of a section.
fn file_place(section: &Section, address: u64) -> Option<u64> {
    if section.zero_fill() || section.thread_local() {
        return None;
    }
    let within = address.checked_sub(section.address)?;
    (within < section.size).then_some(section.file + within)
}
