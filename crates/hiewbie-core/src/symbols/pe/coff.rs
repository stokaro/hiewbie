//! The symbol table of a COFF object file or of a PE image. A record has 18
//! bytes, or 20 in a `/bigobj` file, where a section number has 32 bits.

use std::ops::Range;

use super::{LE, Reader, Symbol, SymbolKind, SymbolTable, SymbolTarget, u16_at, u32_at};
use crate::file_text;
use crate::formats::{Executable, FormatError, VirtualAddress, coff_symbol_section};
use crate::symbols::CoffAuxiliary;
use crate::{ByteSource, FileOffset};

const RAW_AUXILIARY: &str = "Raw auxiliary record";

pub(super) struct Layout {
    pub(super) offset: u64,
    pub(super) count: u64,
    /// The end of the section table.
    pub(super) headers: u64,
    pub(super) section_count: u32,
    /// The bytes of a record.
    pub(super) record: u64,
}

/// The fields of a symbol record behind its name.
struct Fields {
    value: u32,
    section: i32,
    kind: u16,
    class: u8,
    auxiliaries: u8,
}

impl Fields {
    fn read(record: &[u8]) -> Self {
        let rest = &record[if record.len() == 20 { 16 } else { 14 }..];
        Self {
            value: u32_at(record, 8, LE),
            section: coff_symbol_section(record),
            kind: u16_at(rest, 0, LE),
            class: rest[2],
            auxiliaries: rest[3],
        }
    }
}

pub(super) fn parse<S: ByteSource>(
    reader: &mut Reader<'_, S>,
    image: &Executable,
    output: &mut SymbolTable,
    layout: Layout,
) -> Result<(), FormatError> {
    let size_of_record = layout.record;
    if layout.offset < layout.headers {
        return Err(reader.invalid("COFF symbol table overlaps image headers", layout.offset));
    }
    reader.table(layout.offset, layout.count, size_of_record)?;
    let strings = layout.offset + layout.count * size_of_record;
    let size = u64::from(u32_at(&reader.read::<4>(strings)?, 0, LE));
    let object = image.coff_object().is_some();
    // Some tools write 0 for the empty table of an object.
    if size < 4 && !(object && size == 0) {
        return Err(reader.invalid("COFF string table is shorter than its size word", strings));
    }
    reader.range(strings, size)?;
    let mut auxiliaries = Vec::new();
    let mut first_defect = None;
    let mut index = 0;
    while index < layout.count {
        let at = layout.offset + index * size_of_record;
        let bytes = reader.bytes(at, size_of_record as usize)?;
        let fields = Fields::read(&bytes);
        let declared_aux = u64::from(fields.auxiliaries);
        let available_aux = declared_aux.min(layout.count - index - 1);
        let incomplete = available_aux < declared_aux;
        let record = reader.range(at, size_of_record)?;
        if incomplete {
            reader.note(
                output,
                &format!(
                    "COFF symbol {index} at FO {:X} declares {declared_aux} auxiliary records beyond the symbol table. {available_aux} stored.",
                    record.offset.get(),
                ),
            )?;
        }
        let (name, mut defect) = match symbol_name(reader, at, &bytes, strings, size) {
            Ok(name) => (name, None),
            Err(error @ FormatError::Invalid { .. }) => {
                (format!("<COFF symbol {index}>"), Some(error))
            }
            Err(error) => return Err(error),
        };
        let label = defect.is_some();
        let value = u64::from(fields.value);
        let section = fields.section;
        if section < -2 || i64::from(section) > i64::from(layout.section_count) {
            defect.get_or_insert_with(|| {
                reader.invalid("COFF symbol section ordinal is invalid", at + 12)
            });
        }
        let storage = fields.class;
        let type_word = fields.kind;
        let mut entry = Symbol {
            name,
            label,
            kind: SymbolKind::Defined,
            library: None,
            ordinal: None,
            target: SymbolTarget::Unavailable,
            record,
            size: None,
            detail: format!(
                "COFF symbol {index}; class {storage}; type 0x{type_word:04X}; {declared_aux} auxiliary records"
            ),
        };
        if incomplete {
            entry.detail.push_str(&format!(
                ". Incomplete auxiliary group ({available_aux} stored)"
            ));
        }
        match (section, &defect) {
            (_, Some(error)) => entry.detail.push_str(&format!("; {error}")),
            (0, None) if object && value == 0 && matches!(storage, 2 | 105) => {
                entry.kind = SymbolKind::Import;
                entry.detail.push_str("; defined in another file");
            }
            (0, None) => {
                entry.detail.push_str("; undefined or common allocation");
                if storage == 2 && value != 0 {
                    entry.size = Some(value);
                }
            }
            (-1, None) => entry
                .detail
                .push_str(&format!("; absolute value 0x{value:X}; no image target")),
            (-2, None) => entry.detail.push_str("; debug-only symbol"),
            (_, None) => {
                entry
                    .detail
                    .push_str(&format!("; section {section} + 0x{value:X}"));
                let code_or_data = matches!(storage, 2 | 3 | 6);
                let target = if object {
                    object_target(image, section, value)
                } else {
                    image_target(reader, image, section, value, layout.offset..strings + size)
                };
                match target.filter(|_| code_or_data) {
                    Some(target) => entry.target = target,
                    None if object && section as usize > image.pe_sections().len() => {
                        entry.detail.push_str("; the section is not listed");
                    }
                    None if object => entry.detail.push_str("; no bytes in the file"),
                    None => entry.detail.push_str("; no checked file-backed definition"),
                }
            }
        }
        if available_aux != 0 {
            let at = at + size_of_record;
            let data = reader.bytes(at, (available_aux * size_of_record) as usize)?;
            let mut rows = Vec::with_capacity(available_aux as usize);
            let records = data.chunks_exact(size_of_record as usize);
            for (position, bytes) in records.enumerate() {
                let detail = if incomplete || defect.is_some() {
                    RAW_AUXILIARY.into()
                } else {
                    auxiliary_detail(image, &entry.name, &fields, &data, position, bytes)
                };
                reader.retain_text(detail.len())?;
                rows.push(CoffAuxiliary {
                    record: reader.range(at + position as u64 * size_of_record, size_of_record)?,
                    detail,
                });
            }
            auxiliaries.push((output.entries.len(), rows));
        }
        reader.push(output, entry)?;
        if let Some(error) = defect {
            first_defect.get_or_insert(error);
        }
        index += 1 + available_aux;
    }
    if let Some(error) = first_defect {
        reader.note(
            output,
            &format!("COFF symbols: {error}; affected rows retain raw records"),
        )?;
    }
    // Publish only after all fallible reads, so a failed COFF family can roll back its symbols.
    output.coff_auxiliaries.extend(auxiliaries);
    Ok(())
}

/// Where a symbol of an object file is, by the offset in its section.
fn object_target(image: &Executable, section: i32, value: u64) -> Option<SymbolTarget> {
    let bytes = image.coff_section_bytes(section as usize - 1)?;
    (value < bytes.len).then(|| SymbolTarget::File(FileOffset::new(bytes.offset.get() + value)))
}

/// The address of a symbol of an image, if the file stores its bytes outside
/// the symbol table itself.
fn image_target<S: ByteSource>(
    reader: &Reader<'_, S>,
    image: &Executable,
    section: i32,
    value: u64,
    symbols: Range<u64>,
) -> Option<SymbolTarget> {
    let owner = image
        .regions
        .get(image.pe_section_region_index(section as usize - 1)?)?;
    let address = VirtualAddress::new(owner.address.get().checked_add(value)?);
    let target = reader.va(image, address, 1).ok()?;
    (value < owner.memory_size.min(owner.file.len)
        && image.slice.offset.get().checked_add(target) == Some(owner.file.offset.get() + value)
        && !symbols.contains(&target))
    .then_some(SymbolTarget::Virtual(address))
}

fn symbol_name<S: ByteSource>(
    reader: &mut Reader<'_, S>,
    at: u64,
    fields: &[u8],
    strings: u64,
    size: u64,
) -> Result<String, FormatError> {
    let name = if fields[..4] == [0; 4] {
        let offset = u64::from(u32_at(fields, 4, LE));
        if offset < 4 || offset >= size {
            return Err(reader.invalid("COFF long name is outside its string table", at + 4));
        }
        reader.c_string(strings + offset, strings + size)?
    } else {
        let end = fields[..8].iter().position(|byte| *byte == 0).unwrap_or(8);
        file_text(&fields[..end])
    };
    if name.is_empty() {
        return Err(reader.invalid("empty COFF symbol name", at));
    }
    Ok(name)
}

fn auxiliary_detail(
    image: &Executable,
    name: &str,
    owner: &Fields,
    group: &[u8],
    position: usize,
    bytes: &[u8],
) -> String {
    let class = owner.class;
    if class == 103 && name == ".file" {
        if position == 0 {
            let name = group.split(|&byte| byte == 0).next().unwrap_or_default();
            return format!("File name: {}", file_text(name));
        }
        return "File name continuation".into();
    }
    if position != 0 {
        return RAW_AUXILIARY.into();
    }
    let section = owner.section;
    let symbol_type = owner.kind;
    let value = owner.value;
    let dword = |at| u32_at(bytes, at, LE);
    let word = |at| u16_at(bytes, at, LE);
    match class {
        2 if section > 0 && symbol_type == 0x20 => format!(
            "Function definition: tag index {}, size {}, line-table FO 0x{:X}, next function index {}",
            dword(0),
            dword(4),
            dword(8),
            dword(12)
        ),
        101 if matches!(name, ".bf" | ".ef") => {
            let mut detail = format!("{name}: line {}", word(4));
            if name == ".bf" {
                detail.push_str(&format!(", next function-begin index {}", dword(12)));
            }
            detail
        }
        2 | 105
            if section == 0
                && value == 0
                && (class == 105 || ((1..=4).contains(&dword(4)) && bytes[8..18] == [0; 10])) =>
        {
            format!(
                "Weak external: fallback symbol index {}, search flags 0x{:X}",
                dword(0),
                dword(4)
            )
        }
        3 if section > 0
            && symbol_type == 0
            && value == 0
            && image
                .pe_sections()
                .get(section as usize - 1)
                .is_some_and(|owner| owner.name == name) =>
        {
            // The number has two more bytes in the longer record.
            let high = if bytes.len() == 20 { word(16) } else { 0 };
            format!(
                "Section definition: length {}, relocations {}, lines {}, checksum 0x{:X}, associated section {}, selection {}",
                dword(0),
                word(4),
                word(6),
                dword(8),
                u32::from(high) << 16 | u32::from(word(12)),
                bytes[14]
            )
        }
        _ => RAW_AUXILIARY.into(),
    }
}
