use super::row;
use crate::ByteSource;
use crate::formats::{Executable, FormatError, VirtualAddress};
use crate::symbols::macho::{
    Metadata, N_EXT, N_PBUD, N_STAB, N_TYPE, N_UNDF, import_library, string,
};
use crate::symbols::{Reader, SymbolKind, SymbolTable, SymbolTarget, u16_at, u32_at};

pub(super) fn parse<S: ByteSource>(
    reader: &mut Reader<'_, S>,
    image: &Executable,
    metadata: &Metadata,
    offset: u64,
    count: u64,
    output: &mut SymbolTable,
) -> Result<(), FormatError> {
    let include_stubs = output.dyld_reference_sources.is_none();
    let mut sections = metadata
        .sections
        .iter()
        .filter(|section| {
            (matches!(section.kind, 6 | 7 | 0x10 | 0x14) || (include_stubs && section.kind == 8))
                && section.size != 0
        })
        .peekable();
    if count == 0 && sections.peek().is_none() {
        return Ok(());
    }
    let nlist_width = if image.bitness == 64 { 16 } else { 12 };
    let symtab = metadata
        .symtab
        .as_ref()
        .ok_or_else(|| reader.invalid("Mach-O indirect symbols lack LC_SYMTAB", offset))?;
    reader.table(offset, count, 4)?;
    reader.table(symtab.offset, symtab.count, nlist_width)?;
    reader.range(symtab.strings, symtab.strings_size)?;
    let strings_end = symtab.strings + symtab.strings_size;
    for section in sections {
        let stub = section.kind == 8;
        let width = if stub {
            u64::from(section.stub_size)
        } else {
            u64::from(image.bitness / 8)
        };
        let first = u64::from(section.indirect_start);
        if width == 0
            || section.size % width != 0
            || first > count
            || section.size / width > count - first
        {
            return Err(reader.invalid(
                "Mach-O indirect section has invalid stride or indices",
                section.file,
            ));
        }
        for index in 0..section.size / width {
            let at = offset + (first + index) * 4;
            let indirect = u32_at(&reader.read::<4>(at)?, 0, image.endian);
            let delta = index * width;
            let address = VirtualAddress::new(section.address + delta);
            let slot = section.file + delta;
            if reader.va(image, address, width).ok() != Some(slot) {
                return Err(reader.invalid(
                    "Mach-O indirect symbol has ambiguous or unbacked section bytes",
                    at,
                ));
            }
            let subject = if stub { "stub" } else { "pointer slot" };
            let flags = indirect & 0xc000_0000;
            if flags != 0 {
                if indirect & 0x3fff_ffff != 0 {
                    return Err(
                        reader.invalid("Mach-O indirect special index contains reserved bits", at)
                    );
                }
                let label = match flags {
                    0x8000_0000 => "LOCAL",
                    0x4000_0000 => "ABS",
                    _ => "LOCAL|ABS",
                };
                let mut entry = row(
                    reader,
                    SymbolKind::Defined,
                    label.to_owned(),
                    at,
                    4,
                    format!(
                        "LC_DYSYMTAB indirect symbol; {subject} 0x{:X}; local/absolute marker, no nlist lookup",
                        address.get()
                    ),
                )?;
                entry.target = SymbolTarget::File(reader.range(slot, width)?.offset);
                reader.push(output, entry)?;
                continue;
            }
            if u64::from(indirect) >= symtab.count {
                return Err(reader.invalid("Mach-O indirect nlist index is invalid", at));
            }
            let nlist_at = symtab.offset + u64::from(indirect) * nlist_width;
            let nlist = reader.read::<8>(nlist_at)?;
            let name_at = u64::from(u32_at(&nlist, 0, image.endian));
            let name = string(reader, symtab, name_at, strings_end, nlist_at)?;
            if name.is_empty() || nlist[4] & N_STAB != 0 {
                return Err(reader.invalid(
                    "Mach-O indirect index does not identify a named nlist symbol",
                    at,
                ));
            }
            let imported = nlist[4] & N_EXT != 0 && matches!(nlist[4] & N_TYPE, N_UNDF | N_PBUD);
            let kind = if imported {
                SymbolKind::Import
            } else {
                SymbolKind::Defined
            };
            let mut entry = row(
                reader,
                kind,
                name,
                at,
                4,
                format!(
                    "LC_DYSYMTAB indirect symbol; nlist {indirect}; {subject} 0x{:X}; runtime binding unavailable",
                    address.get()
                ),
            )?;
            entry.target = if !stub && imported {
                SymbolTarget::ImportSlot(address)
            } else {
                SymbolTarget::File(reader.range(slot, width)?.offset)
            };
            if imported {
                import_library(
                    reader,
                    metadata,
                    u16_at(&nlist, 6, image.endian),
                    nlist_at,
                    &mut entry,
                )?;
            }
            reader.push(output, entry)?;
        }
    }
    Ok(())
}
