//! Classic 18-byte COFF symbol records embedded in a PE image.

use super::{LE, Reader, Symbol, SymbolKind, SymbolTable, SymbolTarget, u16_at, u32_at};
use crate::ByteSource;
use crate::formats::{Executable, FormatError, VirtualAddress};

const RECORD_SIZE: u64 = 18;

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
    let mut index = 0;
    while index < layout.count {
        let at = layout.offset + index * RECORD_SIZE;
        let fields = reader.read::<18>(at)?;
        let aux = u64::from(fields[17]);
        if aux >= layout.count - index {
            return Err(
                reader.invalid("PE COFF auxiliary records exceed the symbol table", at + 17)
            );
        }
        let name = if fields[..4] == [0; 4] {
            let offset = u64::from(u32_at(&fields, 4, LE));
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
        let value = u64::from(u32_at(&fields, 8, LE));
        let section = u16_at(&fields, 12, LE) as i16;
        let storage = fields[16];
        let type_word = u16_at(&fields, 14, LE);
        let record = reader.range(at, RECORD_SIZE)?;
        let mut entry = Symbol {
            name,
            kind: SymbolKind::Defined,
            library: None,
            ordinal: None,
            target: SymbolTarget::Unavailable,
            record,
            size: None,
            detail: format!(
                "COFF symbol {index}; class {storage}; type 0x{type_word:04X}; {aux} auxiliary records"
            ),
        };
        match section {
            0 => {
                entry.detail.push_str("; undefined or common allocation");
                if storage == 2 && value != 0 {
                    entry.size = Some(value);
                }
            }
            -1 => entry
                .detail
                .push_str(&format!("; absolute value 0x{value:X}; no image target")),
            -2 => entry.detail.push_str("; debug-only symbol"),
            _ if section < 0 || section as u16 > layout.section_count => {
                return Err(reader.invalid("PE COFF symbol section ordinal is invalid", at + 12));
            }
            _ => {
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
        reader.push(output, entry)?;
        index += 1 + aux;
    }
    Ok(())
}
