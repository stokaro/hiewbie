//! Independently implemented from Apple's published Mach-O layout definitions.
//! Nlist definitions are not a substitute for dyld's export and binding metadata.

use super::{
    MAX_SYMBOLS, MachOSymbolRow, Reader, Symbol, SymbolKind, SymbolTable, SymbolTarget, row,
    u16_at, u32_at, u64_at,
};
use crate::formats::{
    Executable, FormatError, Machine, PointerRelocation, RelocatedValue, VirtualAddress,
};
use crate::{ByteSource, FileOffset, MAX_READ_BYTES};

const LC_SEGMENT: u32 = 0x1;
const LC_SYMTAB: u32 = 0x2;
const LC_DYSYMTAB: u32 = 0xb;
const LC_LOAD_DYLIB: u32 = 0xc;
const LC_LOAD_WEAK_DYLIB: u32 = 0x8000_0018;
const LC_SEGMENT_64: u32 = 0x19;
const LC_REEXPORT_DYLIB: u32 = 0x8000_001f;
const LC_LAZY_LOAD_DYLIB: u32 = 0x20;
const LC_LOAD_UPWARD_DYLIB: u32 = 0x8000_0023;

const N_STAB: u8 = 0xe0;
const N_PEXT: u8 = 0x10;
const N_TYPE: u8 = 0x0e;
const N_EXT: u8 = 0x01;
const N_UNDF: u8 = 0x0;
const N_ABS: u8 = 0x2;
const N_INDR: u8 = 0xa;
const N_PBUD: u8 = 0xc;
const N_SECT: u8 = 0xe;

mod code_symbols;
mod dyld;
mod load_commands;
pub(crate) mod objc;

pub(crate) use code_symbols::{MachCodeSymbol, MachCodeSymbols};
pub(crate) use dyld::MachReferenceLoad;
use load_commands::LoadCommands;

use dyld::Segment;

#[derive(Debug)]
struct Symtab {
    offset: u64,
    count: u64,
    strings: u64,
    strings_size: u64,
}

#[derive(Debug)]
struct Section {
    address: u64,
    size: u64,
    file: u64,
    kind: u8,
    indirect_start: u32,
    stub_size: u32,
}

impl Section {
    fn zero_fill(&self) -> bool {
        matches!(self.kind, 0x1 | 0xc | 0x12)
    }

    fn thread_local(&self) -> bool {
        matches!(self.kind, 0x11..=0x15)
    }
}

#[derive(Debug, Default)]
struct Metadata {
    symtab: Option<Symtab>,
    sections: Vec<Section>,
    libraries: Vec<String>,
    segments: Vec<Segment>,
    indirect: Option<(u64, u64)>,
    two_level: bool,
    file_type: u32,
}

pub(super) fn parse<S: ByteSource>(
    reader: &mut Reader<'_, S>,
    image: &Executable,
) -> Result<SymbolTable, FormatError> {
    let mut result = SymbolTable::new(image);
    let metadata = load_commands(reader, image)?;
    dyld::parse(reader, image, &metadata, &mut result)?;
    if let Some(symtab) = &metadata.symtab {
        let text = reader.text_bytes;
        let entries = result.entries.len();
        let notes = result.notes.len();
        if let Err(error) = nlist(reader, image, &metadata, symtab, &mut result) {
            if entries == 0 {
                return Err(error);
            }
            result.entries.truncate(entries);
            result.notes.truncate(notes);
            reader.text_bytes = text;
            reader.note(&mut result, &format!("Mach-O LC_SYMTAB: {error}"))?;
        }
    } else {
        reader.note(
            &mut result,
            "No Mach-O LC_SYMTAB is present; nlist records are unavailable.",
        )?;
    }
    Ok(result)
}

fn finish_relocation_references(
    image: &Executable,
    result: SymbolTable,
) -> (Vec<PointerRelocation>, bool) {
    let mut sources = result.dyld_reference_sources.unwrap_or_default();
    let imports: std::collections::BTreeSet<_> = result
        .entries
        .iter()
        .filter_map(|entry| {
            if let SymbolTarget::ImportSlot(slot) = entry.target {
                image.va_to_file(slot).ok()
            } else {
                None
            }
        })
        .collect();
    sources.pointers.retain(|entry| {
        let overlaps_bind = entry.source.end().ok().is_some_and(|end| {
            let from = FileOffset::new(
                entry
                    .source
                    .offset
                    .get()
                    .saturating_sub(u64::from(image.bitness / 8) - 1),
            );
            imports.range(from..end).next().is_some()
        });
        sources.incomplete |= overlaps_bind;
        !overlaps_bind
            && (!sources.stored_bindings_incomplete
                || matches!(
                    entry.value,
                    RelocatedValue::Preferred(_)
                        | RelocatedValue::AuthenticatedPreferred(_)
                        | RelocatedValue::RuntimeDependent
                ))
    });
    (sources.pointers, sources.incomplete)
}

fn nlist<S: ByteSource>(
    reader: &mut Reader<'_, S>,
    image: &Executable,
    metadata: &Metadata,
    symtab: &Symtab,
    result: &mut SymbolTable,
) -> Result<(), FormatError> {
    let width = if image.bitness == 64 { 16 } else { 12 };
    reader.table(symtab.offset, symtab.count, width)?;
    reader.range(symtab.strings, symtab.strings_size)?;
    let strings_end = symtab.strings + symtab.strings_size;
    reader.note(
        result,
        "Mach-O LC_SYMTAB external definitions and unresolved names describe nlist, independently of dyld loader records.",
    )?;

    for index in 0..symtab.count {
        let at = symtab.offset + index * width;
        let mut bytes = [0; 16];
        if image.bitness == 64 {
            bytes = reader.read::<16>(at)?;
        } else {
            bytes[..12].copy_from_slice(&reader.read::<12>(at)?);
        }
        let name_index = u64::from(u32_at(&bytes, 0, image.endian));
        let flags = bytes[4];
        let section = bytes[5];
        let description = u16_at(&bytes, 6, image.endian);
        let value = if image.bitness == 64 {
            u64_at(&bytes, 8, image.endian)
        } else {
            u64::from(u32_at(&bytes, 8, image.endian))
        };
        // Every stored entry keeps a SymTbl row, STABS and unnamed entries included.
        let stored_row = result.macho_rows.len();
        if stored_row >= MAX_SYMBOLS {
            return Err(FormatError::Limit {
                resource: "Mach-O nlist rows",
                limit: MAX_SYMBOLS,
            });
        }
        let (name, name_problem) = if name_index == 0 {
            (String::new(), None)
        } else {
            match row(string(reader, symtab, name_index, strings_end, at))? {
                Ok(name) => (name, None),
                // HIEW 8.63 writes the string index in place of the name.
                Err(error) => (format!("nstrx_{name_index:07X}"), Some(error)),
            }
        };
        result.macho_rows.push(MachOSymbolRow {
            index,
            kind: flags,
            section,
            description,
            value,
            name: name.clone(),
            record: reader.range(at, width)?,
            symbol: None,
        });
        if flags & N_STAB != 0 {
            reader.note(
                result,
                "Mach-O STABS debugging records are omitted from the symbol view.",
            )?;
            continue;
        }
        if name.is_empty() {
            reader.note(
                result,
                "Unnamed Mach-O nlist entries are omitted from the symbol view.",
            )?;
            continue;
        }
        let symbol_type = flags & N_TYPE;
        if matches!(symbol_type, N_UNDF | N_ABS | N_INDR | N_PBUD) && section != 0 {
            reader.note(
                result,
                "Some Mach-O symbols without a section have a section ordinal.",
            )?;
        }
        let external = flags & N_EXT != 0;
        let private = flags & N_PEXT != 0;
        let definition = if external && !private {
            SymbolKind::Export
        } else {
            SymbolKind::Defined
        };
        let mut symbol = Symbol {
            name,
            label: false,
            kind: SymbolKind::Defined,
            library: None,
            ordinal: None,
            target: SymbolTarget::Unavailable,
            record: reader.range(at, width)?,
            size: None,
            detail: String::new(),
        };

        match symbol_type {
            N_UNDF if external && value != 0 => {
                // For common symbols the descriptor's high byte is alignment,
                // not a dependency ordinal, and n_value is a size, not an address.
                symbol.size = Some(value);
                let alignment = (description >> 8) & 0xf;
                symbol.detail = format!("common allocation, {value} bytes");
                if alignment != 0 {
                    symbol
                        .detail
                        .push_str(&format!(", alignment 2^{alignment}"));
                }
            }
            N_UNDF | N_PBUD => {
                symbol.detail = if symbol_type == N_PBUD {
                    "prebound undefined name; runtime target unavailable".into()
                } else {
                    "undefined name; runtime target unavailable".into()
                };
                if external {
                    symbol.kind = SymbolKind::Import;
                    let library = import_library(reader, metadata, description, at, &mut symbol);
                    note_problem(&mut symbol, row(library)?);
                }
            }
            N_SECT => {
                symbol.kind = definition;
                let target = section
                    .checked_sub(1)
                    .and_then(|ordinal| metadata.sections.get(usize::from(ordinal)))
                    .ok_or_else(|| {
                        reader.invalid("Mach-O symbol section ordinal is invalid", at + 5)
                    })
                    .and_then(|info| {
                        section_target(
                            reader,
                            image,
                            metadata,
                            info,
                            section,
                            value,
                            description,
                            at,
                            &mut symbol,
                        )
                    });
                note_problem(&mut symbol, row(target)?);
            }
            N_ABS => {
                symbol.kind = definition;
                symbol.detail = format!("absolute value 0x{value:X}; no file address");
            }
            N_INDR => {
                symbol.kind = definition;
                symbol.detail = match row(string(reader, symtab, value, strings_end, at + 8))? {
                    Ok(alias) => {
                        format!("indirect alias to {alias}; target resolution unavailable")
                    }
                    Err(error) => format!("indirect alias; its name is unavailable: {error}"),
                };
            }
            _ => {
                symbol.detail =
                    format!("unsupported nlist type 0x{symbol_type:X}; no interpreted target");
                reader.note(
                    result,
                    "Some Mach-O nlist symbol types are not interpreted.",
                )?;
            }
        }
        if private {
            symbol.detail.push_str("; private external");
        }
        if symbol.kind == SymbolKind::Import {
            if description & 0x40 != 0 {
                symbol.detail.push_str("; weak reference");
            }
            if description & 0x80 != 0 {
                symbol.detail.push_str("; reference to weak definition");
            }
        } else if matches!(symbol_type, N_SECT | N_ABS | N_INDR) && description & 0x80 != 0 {
            symbol.detail.push_str("; weak definition");
        }
        if let Some(error) = name_problem {
            symbol
                .detail
                .push_str(&format!("; name unavailable: {error}"));
            reader.note(
                result,
                "Mach-O symbols whose name cannot be read are shown by their string index.",
            )?;
        }
        result.macho_rows[stored_row].symbol = Some(result.entries.len());
        reader.push(result, symbol)?;
    }
    Ok(())
}

/// Keep a symbol whose place cannot be read, without a target.
fn note_problem(symbol: &mut Symbol, outcome: Result<(), FormatError>) {
    if let Err(error) = outcome {
        symbol.target = SymbolTarget::Unavailable;
        if !symbol.detail.is_empty() {
            symbol.detail.push_str("; ");
        }
        symbol.detail.push_str(&format!("no target: {error}"));
    }
}

fn string<S: ByteSource>(
    reader: &mut Reader<'_, S>,
    symtab: &Symtab,
    index: u64,
    end: u64,
    field: u64,
) -> Result<String, FormatError> {
    if index >= symtab.strings_size {
        return Err(reader.invalid(
            "Mach-O symbol string index is outside its string table",
            field,
        ));
    }
    reader.c_string(symtab.strings + index, end)
}

fn load_commands<S: ByteSource>(
    reader: &mut Reader<'_, S>,
    image: &Executable,
) -> Result<Metadata, FormatError> {
    let mut load = LoadCommands::default();
    loop {
        let mut budget = MAX_READ_BYTES;
        if let Some(metadata) = load.step(reader, image, &mut budget)? {
            return Ok(metadata);
        }
    }
}

fn import_library<S: ByteSource>(
    reader: &Reader<'_, S>,
    metadata: &Metadata,
    description: u16,
    at: u64,
    symbol: &mut Symbol,
) -> Result<(), FormatError> {
    if !metadata.two_level {
        symbol.detail.push_str("; flat namespace");
        return Ok(());
    }
    let ordinal = u64::from(description >> 8);
    symbol.ordinal = Some(ordinal);
    symbol.library = Some(match ordinal {
        0 => "<self>".to_owned(),
        0xff => "<main executable>".to_owned(),
        // 0xfe was a real library ordinal before dynamic lookup was added.
        0xfe if metadata.libraries.len() < 0xfe => "<dynamic lookup>".to_owned(),
        _ => metadata
            .libraries
            .get((ordinal - 1) as usize)
            .ok_or_else(|| {
                reader.invalid(
                    "Mach-O symbol library ordinal is outside the dylib list",
                    at + 6,
                )
            })?
            .clone(),
    });
    symbol.detail.push_str("; two-level library ordinal");
    Ok(())
}

#[allow(clippy::too_many_arguments)]
fn section_target<S: ByteSource>(
    reader: &Reader<'_, S>,
    image: &Executable,
    metadata: &Metadata,
    section: &Section,
    ordinal: u8,
    value: u64,
    description: u16,
    at: u64,
    symbol: &mut Symbol,
) -> Result<(), FormatError> {
    // Apple ld emits the synthetic executable-header symbol as an
    // external definition in section 1, whose bytes start after the header.
    if metadata.file_type == 2
        && ordinal == 1
        && description & 0x10 != 0
        && symbol.name == "__mh_execute_header"
        && reader
            .va(
                image,
                VirtualAddress::new(value),
                if image.bitness == 64 { 32 } else { 28 },
            )
            .ok()
            == Some(0)
    {
        symbol.target = SymbolTarget::Virtual(VirtualAddress::new(value));
        symbol.detail = "linker-defined Mach-O executable header".into();
        return Ok(());
    }
    let delta = value
        .checked_sub(section.address)
        .filter(|delta| *delta <= section.size)
        .ok_or_else(|| {
            reader.invalid(
                "Mach-O symbol value is outside its declared section",
                at + 8,
            )
        })?;
    symbol.detail = format!("section {ordinal}");
    if section.thread_local() {
        symbol
            .detail
            .push_str("; thread-local storage, no process address");
    } else if section.zero_fill() {
        symbol.detail.push_str("; zero-fill storage, no file bytes");
    } else if delta == section.size {
        symbol
            .detail
            .push_str("; end-of-section label, no target byte");
    } else if section.kind > 0x16 {
        symbol
            .detail
            .push_str("; unsupported section type, no interpreted target");
    } else if metadata.file_type == 1 && description & 0x100 != 0 {
        symbol
            .detail
            .push_str("; symbol resolver, runtime result unavailable");
    } else {
        // Section validation already proves this addition remains in its segment.
        let file = section.file + delta;
        let thumb =
            matches!(image.machine, Machine::Arm | Machine::Thumb) && description & 0x8 != 0;
        if thumb && value & 1 != 0 {
            symbol
                .detail
                .push_str("; unaligned Thumb definition, no interpreted target");
        } else if metadata.file_type == 1 {
            // MH_OBJECT values are section coordinates in the linker's input.
            let offset = reader.range(file, 1)?.offset;
            symbol.target = if thumb {
                symbol.detail.push_str("; relocatable Thumb definition");
                SymbolTarget::ThumbFile(offset)
            } else {
                symbol.detail.push_str("; relocatable file bytes");
                SymbolTarget::File(offset)
            };
        } else if reader.va(image, VirtualAddress::new(value), 1).ok() == Some(file) {
            symbol.target = if thumb {
                symbol.detail.push_str("; Thumb definition");
                SymbolTarget::Thumb(VirtualAddress::new(value))
            } else {
                SymbolTarget::Virtual(VirtualAddress::new(value))
            };
        } else {
            symbol
                .detail
                .push_str("; no unambiguous file-backed image address");
        }
    }
    Ok(())
}

#[cfg(test)]
#[path = "macho_tests.rs"]
mod tests;
