//! The ELF F7 list is a display of stored entries. A missing symbol table
//! changes HIEW's labels even when the loader can resolve every dependency.

use super::{DT_NEEDED, DT_SYMTAB, DynamicTable, DynamicTag, mapped_loader, read_strings, recover};
use crate::ByteSource;
use crate::formats::elf::DynamicMetadata;
use crate::formats::elf::dynamic::{MAX_DYNAMIC_TAGS, word};
use crate::formats::elf::sections::Section;
use crate::formats::{Executable, FormatError};
use crate::symbols::elf::{SHF_COMPRESSED, relocation_compressed_spans};
use crate::symbols::{MAX_SYMBOL_NAME_BYTES, Reader, SymbolTable};

pub(in crate::symbols::elf) fn library_rows<S: ByteSource>(
    reader: &mut Reader<'_, S>,
    image: &Executable,
    result: &mut SymbolTable,
    sections: &[Section],
) -> Result<(), FormatError> {
    let path = interpreter(reader, image);
    let path = recover(reader, result, "ELF PT_INTERP", path)?.flatten();
    let rows = names(reader, image, sections, result);
    let mut rows = recover(reader, result, "ELF library names", rows)?.unwrap_or_default();
    rows.insert(0, path.unwrap_or_else(|| "[No interpreter]".to_owned()));
    let retained = reader.retain_text(rows.iter().map(String::len).sum());
    if recover(reader, result, "ELF library list", retained)?.is_some() {
        result.elf_library_rows = rows;
    }
    Ok(())
}

fn interpreter<S: ByteSource>(
    reader: &mut Reader<'_, S>,
    image: &Executable,
) -> Result<Option<String>, FormatError> {
    let Some(segment) = image.elf_programs().iter().find(|row| row.kind == 3) else {
        return Ok(None);
    };
    reader.range(segment.offset, segment.file_size)?;
    // HIEW also keeps a short path that occupies the entire segment.
    // Never scan past the declared size to find its terminator.
    let length = segment.file_size.min(MAX_SYMBOL_NAME_BYTES as u64 + 1);
    let bytes = reader.bytes(segment.offset, length as usize)?;
    let end = bytes.iter().position(|&b| b == 0).unwrap_or(bytes.len());
    if end > MAX_SYMBOL_NAME_BYTES {
        return Err(FormatError::Limit {
            resource: "ELF interpreter bytes",
            limit: MAX_SYMBOL_NAME_BYTES,
        });
    }
    Ok((end > 0).then(|| String::from_utf8_lossy(&bytes[..end]).into_owned()))
}

fn names<S: ByteSource>(
    reader: &mut Reader<'_, S>,
    image: &Executable,
    sections: &[Section],
    symbols: &SymbolTable,
) -> Result<Vec<String>, FormatError> {
    let fallback;
    let table = match &image.elf_dynamic {
        Some(DynamicMetadata::Table(table)) => table,
        Some(DynamicMetadata::Unavailable) => return Ok(Vec::new()),
        None => {
            let Some(section) = sections.iter().find(|s| s.kind == 6) else {
                return Ok(Vec::new());
            };
            fallback = section_table(reader, image, section)?;
            &fallback
        }
    };
    let needed = table.tags.iter().filter(|tag| tag.kind == DT_NEEDED);
    if needed.clone().next().is_none() {
        return Ok(Vec::new());
    }
    let indices = || {
        needed
            .clone()
            .map(|tag| format!("Idx0_{}", tag.value))
            .collect()
    };
    if !table
        .tags
        .iter()
        .any(|tag| tag.kind == DT_SYMTAB && tag.value != 0)
    {
        return Ok(indices());
    }
    if !symbols.dependencies.is_empty() {
        return Ok(symbols
            .dependencies
            .iter()
            .map(|d| d.name.clone())
            .collect());
    }

    // The strict loader discards a broken list as a unit. F7 keeps each
    // entry in order and marks only its bad string pointer.
    let compressed = relocation_compressed_spans(image);
    let Ok(loader) = mapped_loader(reader, image, table, &compressed) else {
        return Ok(indices());
    };
    let strings = match read_strings(&loader, reader) {
        Ok(strings) => strings,
        Err(error @ FormatError::Document(_)) => return Err(error),
        Err(_) => return Ok(indices()),
    };
    needed
        .map(|tag| match strings.get(reader, tag.value, tag.offset) {
            Ok(name) => Ok(name),
            Err(FormatError::Invalid { .. }) => Ok("*BADPTR*".to_owned()),
            Err(error) => Err(error),
        })
        .collect()
}

// With no PT_DYNAMIC, HIEW can still read a stored SHT_DYNAMIC. This
// fallback supplies display rows only and cannot create loader dependencies.
fn section_table<S: ByteSource>(
    reader: &mut Reader<'_, S>,
    image: &Executable,
    section: &Section,
) -> Result<DynamicTable, FormatError> {
    let width = usize::from(image.bitness / 8);
    let stride = 2 * width;
    if section.flags & SHF_COMPRESSED != 0
        || section.entry_size != stride as u64
        || !section.size.is_multiple_of(stride as u64)
    {
        return Err(reader.invalid("invalid ELF SHT_DYNAMIC geometry", section.header));
    }
    reader.range(section.offset, section.size)?;
    let length = section.size.min((MAX_DYNAMIC_TAGS * stride) as u64);
    let bytes = reader.bytes(section.offset, length as usize)?;
    let mut tags = Vec::new();
    for (index, row) in bytes.chunks_exact(stride).enumerate() {
        let kind = word(row, 0, width, image.endian);
        if kind == 0 {
            return Ok(DynamicTable {
                offset: section.offset,
                address: section.address,
                length: ((index + 1) * stride) as u64,
                tags,
            });
        }
        tags.push(DynamicTag {
            kind,
            value: word(row, width, width, image.endian),
            offset: section.offset + (index * stride) as u64,
        });
    }
    Err(reader.invalid("no DT_NULL in bounded ELF SHT_DYNAMIC", section.offset))
}
