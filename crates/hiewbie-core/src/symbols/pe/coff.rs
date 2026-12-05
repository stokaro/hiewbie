//! Classic 18-byte COFF symbol records embedded in a PE image.

use super::{LE, Reader, Symbol, SymbolKind, SymbolTable, SymbolTarget, u16_at, u32_at};
use crate::ByteSource;
use crate::formats::{Executable, FormatError, VirtualAddress};
use crate::symbols::CoffAuxiliary;

const RECORD_SIZE: u64 = 18;
const RAW_AUXILIARY: &str = "Raw auxiliary record";

pub(super) struct Layout {
    pub(super) offset: u64,
    pub(super) count: u64,
    pub(super) sections: u64,
    pub(super) section_count: u16,
}

pub(super) fn parse<S: ByteSource>(
    reader: &mut Reader<'_, S>,
    image: &Executable,
    output: &mut SymbolTable,
    layout: Layout,
) -> Result<(), FormatError> {
    let section_end = layout.sections + u64::from(layout.section_count) * 40;
    if layout.offset < section_end {
        return Err(reader.invalid("PE COFF symbol table overlaps image headers", layout.offset));
    }
    reader.table(layout.offset, layout.count, RECORD_SIZE)?;
    let strings = layout.offset + layout.count * RECORD_SIZE;
    let size = u64::from(u32_at(&reader.read::<4>(strings)?, 0, LE));
    if size < 4 {
        return Err(reader.invalid(
            "PE COFF string table is shorter than its size word",
            strings,
        ));
    }
    reader.range(strings, size)?;
    let mut auxiliaries = Vec::new();
    let mut first_defect = None;
    let mut index = 0;
    while index < layout.count {
        let at = layout.offset + index * RECORD_SIZE;
        let fields = reader.read::<18>(at)?;
        let declared_aux = u64::from(fields[17]);
        let available_aux = declared_aux.min(layout.count - index - 1);
        let incomplete = available_aux < declared_aux;
        let record = reader.range(at, RECORD_SIZE)?;
        if incomplete {
            reader.note(
                output,
                &format!(
                    "PE COFF symbol {index} at FO {:X} declares {declared_aux} auxiliary records beyond the symbol table. {available_aux} stored.",
                    record.offset.get(),
                ),
            )?;
        }
        let (name, mut defect) = match symbol_name(reader, at, &fields, strings, size) {
            Ok(name) => (name, None),
            Err(error @ FormatError::Invalid { .. }) => {
                (format!("<COFF symbol {index}>"), Some(error))
            }
            Err(error) => return Err(error),
        };
        let value = u64::from(u32_at(&fields, 8, LE));
        let section = u16_at(&fields, 12, LE) as i16;
        if section < -2 || i32::from(section) > i32::from(layout.section_count) {
            defect.get_or_insert_with(|| {
                reader.invalid("PE COFF symbol section ordinal is invalid", at + 12)
            });
        }
        let storage = fields[16];
        let type_word = u16_at(&fields, 14, LE);
        let mut entry = Symbol {
            name,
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
                let owner = image
                    .pe_section_region_index(section as usize - 1)
                    .and_then(|index| image.regions.get(index));
                if let Some(owner) = owner
                    && value < owner.memory_size.min(owner.file.len)
                    && matches!(storage, 2 | 3 | 6)
                    && let Some(address) = owner
                        .address
                        .get()
                        .checked_add(value)
                        .map(VirtualAddress::new)
                    && let Ok(target) = reader.va(image, address, 1)
                    && image.slice.offset.get().checked_add(target)
                        == Some(owner.file.offset.get() + value)
                    && !(layout.offset..strings + size).contains(&target)
                {
                    entry.target = SymbolTarget::Virtual(address);
                } else {
                    entry.detail.push_str("; no checked file-backed definition");
                }
            }
        }
        if available_aux != 0 {
            let at = at + RECORD_SIZE;
            let data = reader.bytes(at, (available_aux * RECORD_SIZE) as usize)?;
            let mut rows = Vec::with_capacity(available_aux as usize);
            let (records, _) = data.as_chunks::<{ RECORD_SIZE as usize }>();
            for (position, bytes) in records.iter().enumerate() {
                let detail = if incomplete || defect.is_some() {
                    RAW_AUXILIARY.into()
                } else {
                    auxiliary_detail(image, &entry.name, &fields, &data, position, bytes)
                };
                reader.retain_text(detail.len())?;
                rows.push(CoffAuxiliary {
                    record: reader.range(at + position as u64 * RECORD_SIZE, RECORD_SIZE)?,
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
            &format!("PE COFF symbols: {error}; affected rows retain raw records"),
        )?;
    }
    // Publish only after all fallible reads, so a failed COFF family can roll back its symbols.
    output.coff_auxiliaries.extend(auxiliaries);
    Ok(())
}

fn symbol_name<S: ByteSource>(
    reader: &mut Reader<'_, S>,
    at: u64,
    fields: &[u8; 18],
    strings: u64,
    size: u64,
) -> Result<String, FormatError> {
    let name = if fields[..4] == [0; 4] {
        let offset = u64::from(u32_at(fields, 4, LE));
        if offset < 4 || offset >= size {
            return Err(reader.invalid("PE COFF long name is outside its string table", at + 4));
        }
        reader.c_string(strings + offset, strings + size)?
    } else {
        let end = fields[..8].iter().position(|byte| *byte == 0).unwrap_or(8);
        String::from_utf8_lossy(&fields[..end]).into_owned()
    };
    if name.is_empty() {
        return Err(reader.invalid("empty PE COFF symbol name", at));
    }
    Ok(name)
}

fn auxiliary_detail(
    image: &Executable,
    name: &str,
    owner: &[u8; 18],
    group: &[u8],
    position: usize,
    bytes: &[u8],
) -> String {
    let class = owner[16];
    if class == 103 && name == ".file" {
        if position == 0 {
            let name = group.split(|&byte| byte == 0).next().unwrap_or_default();
            return format!("File name: {}", String::from_utf8_lossy(name));
        }
        return "File name continuation".into();
    }
    if position != 0 {
        return RAW_AUXILIARY.into();
    }
    let section = u16_at(owner, 12, LE) as i16;
    let symbol_type = u16_at(owner, 14, LE);
    let value = u32_at(owner, 8, LE);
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
                && (class == 105 || ((1..=4).contains(&dword(4)) && bytes[8..] == [0; 10])) =>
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
            format!(
                "Section definition: length {}, relocations {}, lines {}, checksum 0x{:X}, associated section {}, selection {}",
                dword(0),
                word(4),
                word(6),
                dword(8),
                word(12),
                bytes[14]
            )
        }
        _ => RAW_AUXILIARY.into(),
    }
}
