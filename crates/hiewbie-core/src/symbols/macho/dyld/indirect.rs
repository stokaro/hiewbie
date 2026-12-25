use super::{read_part, row};
use crate::file_text;
use crate::formats::{Executable, FormatError, VirtualAddress};
use crate::symbols::macho::{Metadata, N_EXT, N_PBUD, N_STAB, N_TYPE, N_UNDF, import_library};
use crate::symbols::{
    MAX_SYMBOL_NAME_BYTES, Reader, SymbolKind, SymbolTable, SymbolTarget, u16_at, u32_at,
};
use crate::{ByteSource, MAX_READ_BYTES};

pub(super) fn parse<S: ByteSource>(
    reader: &mut Reader<'_, S>,
    image: &Executable,
    metadata: &Metadata,
    offset: u64,
    count: u64,
    output: &mut SymbolTable,
) -> Result<(), FormatError> {
    let Some(mut load) = IndirectLoad::new(reader, image, metadata, offset, count, output)? else {
        return Ok(());
    };
    loop {
        let mut budget = MAX_READ_BYTES;
        if load.step(reader, image, metadata, output, &mut budget)? {
            return Ok(());
        }
    }
}

fn selected(kind: u8, size: u64, include_stubs: bool) -> bool {
    size != 0 && (matches!(kind, 6 | 7 | 0x10 | 0x14) || (include_stubs && kind == 8))
}

#[derive(Clone, Copy, Debug)]
struct Slot {
    file: u64,
    address: VirtualAddress,
    width: u64,
    record: u64,
    stub: bool,
}

impl Slot {
    fn subject(self) -> &'static str {
        if self.stub { "stub" } else { "pointer slot" }
    }
}

#[derive(Debug)]
struct SectionRows {
    left: u64,
    slot: Slot,
}

#[derive(Debug)]
enum Record {
    Index,
    Nlist {
        index: u32,
        at: u64,
    },
    Name {
        index: u32,
        field: u64,
        flags: u8,
        description: u16,
        start: u64,
        bytes: Vec<u8>,
    },
}

#[derive(Debug)]
pub(super) struct IndirectLoad {
    offset: u64,
    count: u64,
    width: u64,
    nlist_width: u64,
    include_stubs: bool,
    section: usize,
    rows: Option<SectionRows>,
    record: Record,
    bytes: [u8; 8],
    filled: usize,
}

impl IndirectLoad {
    pub(super) fn new<S: ByteSource>(
        reader: &Reader<'_, S>,
        image: &Executable,
        metadata: &Metadata,
        offset: u64,
        count: u64,
        output: &SymbolTable,
    ) -> Result<Option<Self>, FormatError> {
        let include_stubs = output.dyld_reference_sources.is_none();
        if count == 0
            && !metadata
                .sections
                .iter()
                .any(|entry| selected(entry.kind, entry.size, include_stubs))
        {
            return Ok(None);
        }
        let nlist_width = if image.bitness == 64 { 16 } else { 12 };
        let symtab = metadata
            .symtab
            .as_ref()
            .ok_or_else(|| reader.invalid("Mach-O indirect symbols lack LC_SYMTAB", offset))?;
        reader.table(offset, count, 4)?;
        reader.table(symtab.offset, symtab.count, nlist_width)?;
        reader.range(symtab.strings, symtab.strings_size)?;
        Ok(Some(Self {
            offset,
            count,
            width: u64::from(image.bitness / 8),
            nlist_width,
            include_stubs,
            section: 0,
            rows: None,
            record: Record::Index,
            bytes: [0; 8],
            filled: 0,
        }))
    }

    pub(super) fn step<S: ByteSource>(
        &mut self,
        reader: &mut Reader<'_, S>,
        image: &Executable,
        metadata: &Metadata,
        output: &mut SymbolTable,
        budget: &mut usize,
    ) -> Result<bool, FormatError> {
        let symtab = metadata
            .symtab
            .as_ref()
            .ok_or_else(|| reader.invalid("Mach-O indirect symbols lack LC_SYMTAB", self.offset))?;
        for _ in 0..128 {
            let Some(rows) = &mut self.rows else {
                let Some(section) = metadata.sections.get(self.section) else {
                    return Ok(true);
                };
                self.section += 1;
                if !selected(section.kind, section.size, self.include_stubs) {
                    continue;
                }
                let stub = section.kind == 8;
                let width = if stub {
                    u64::from(section.stub_size)
                } else {
                    self.width
                };
                let first = u64::from(section.indirect_start);
                if width == 0
                    || !section.size.is_multiple_of(width)
                    || first > self.count
                    || section.size / width > self.count - first
                {
                    return Err(reader.invalid(
                        "Mach-O indirect section has invalid stride or indices",
                        section.file,
                    ));
                }
                self.rows = Some(SectionRows {
                    left: section.size / width,
                    slot: Slot {
                        file: section.file,
                        address: VirtualAddress::new(section.address),
                        width,
                        record: self.offset + first * 4,
                        stub,
                    },
                });
                continue;
            };
            let slot = rows.slot;
            match &mut self.record {
                Record::Index => {
                    let at = slot.record;
                    if !read_part(reader, at, &mut self.bytes[..4], &mut self.filled, budget)? {
                        return Ok(false);
                    }
                    let index = u32_at(&self.bytes, 0, image.endian);
                    if reader.va(image, slot.address, slot.width).ok() != Some(slot.file) {
                        return Err(reader.invalid(
                            "Mach-O indirect symbol has ambiguous or unbacked section bytes",
                            at,
                        ));
                    }
                    if let Some(label) = local_label(reader, index, at)? {
                        emit_local(reader, output, slot, label)?;
                    } else {
                        if u64::from(index) >= symtab.count {
                            return Err(
                                reader.invalid("Mach-O indirect nlist index is invalid", at)
                            );
                        }
                        self.record = Record::Nlist {
                            index,
                            at: symtab.offset + u64::from(index) * self.nlist_width,
                        };
                        continue;
                    }
                }
                Record::Nlist { index, at } => {
                    if !read_part(reader, *at, &mut self.bytes, &mut self.filled, budget)? {
                        return Ok(false);
                    }
                    let name_index = u64::from(u32_at(&self.bytes, 0, image.endian));
                    if name_index >= symtab.strings_size {
                        return Err(reader.invalid(
                            "Mach-O symbol string index is outside its string table",
                            *at,
                        ));
                    }
                    self.record = Record::Name {
                        index: *index,
                        field: *at,
                        flags: self.bytes[4],
                        description: u16_at(&self.bytes, 6, image.endian),
                        start: symtab.strings + name_index,
                        bytes: Vec::new(),
                    };
                    continue;
                }
                Record::Name {
                    index,
                    field,
                    flags,
                    description,
                    start,
                    bytes,
                } => {
                    let end = symtab.strings + symtab.strings_size;
                    let Some(name) = name_step(reader, *start, end, bytes, budget)? else {
                        if *budget == 0 {
                            return Ok(false);
                        }
                        continue;
                    };
                    if name.is_empty() || *flags & N_STAB != 0 {
                        return Err(reader.invalid(
                            "Mach-O indirect index does not identify a named nlist symbol",
                            slot.record,
                        ));
                    }
                    let imported =
                        *flags & N_EXT != 0 && matches!(*flags & N_TYPE, N_UNDF | N_PBUD);
                    let kind = if imported {
                        SymbolKind::Import
                    } else {
                        SymbolKind::Defined
                    };
                    let mut entry = row(
                        reader,
                        kind,
                        name,
                        slot.record,
                        4,
                        format!(
                            "LC_DYSYMTAB indirect symbol; nlist {index}; {} 0x{:X}; runtime binding unavailable",
                            slot.subject(),
                            slot.address.get(),
                        ),
                    )?;
                    entry.target = if !slot.stub && imported {
                        SymbolTarget::ImportSlot(slot.address)
                    } else {
                        SymbolTarget::File(reader.range(slot.file, slot.width)?.offset)
                    };
                    if imported {
                        import_library(reader, metadata, *description, *field, &mut entry)?;
                    }
                    reader.push(output, entry)?;
                }
            }
            self.record = Record::Index;
            rows.left -= 1;
            if rows.left == 0 {
                self.rows = None;
            } else {
                rows.slot.file += slot.width;
                rows.slot.address = VirtualAddress::new(slot.address.get() + slot.width);
                rows.slot.record += 4;
            }
        }
        Ok(false)
    }
}

fn local_label<S: ByteSource>(
    reader: &Reader<'_, S>,
    index: u32,
    at: u64,
) -> Result<Option<&'static str>, FormatError> {
    let flags = index & 0xc000_0000;
    if flags != 0 && index & 0x3fff_ffff != 0 {
        return Err(reader.invalid("Mach-O indirect special index contains reserved bits", at));
    }
    Ok(match flags {
        0 => None,
        0x8000_0000 => Some("LOCAL"),
        0x4000_0000 => Some("ABS"),
        _ => Some("LOCAL|ABS"),
    })
}

fn emit_local<S: ByteSource>(
    reader: &mut Reader<'_, S>,
    output: &mut SymbolTable,
    slot: Slot,
    label: &str,
) -> Result<(), FormatError> {
    let mut entry = row(
        reader,
        SymbolKind::Defined,
        label.to_owned(),
        slot.record,
        4,
        format!(
            "LC_DYSYMTAB indirect symbol; {} 0x{:X}; local/absolute marker, no nlist lookup",
            slot.subject(),
            slot.address.get(),
        ),
    )?;
    entry.label = true;
    entry.target = SymbolTarget::File(reader.range(slot.file, slot.width)?.offset);
    reader.push(output, entry)
}

fn name_step<S: ByteSource>(
    reader: &mut Reader<'_, S>,
    start: u64,
    end: u64,
    bytes: &mut Vec<u8>,
    budget: &mut usize,
) -> Result<Option<String>, FormatError> {
    if bytes.len() > MAX_SYMBOL_NAME_BYTES {
        return Err(FormatError::Limit {
            resource: "symbol name bytes",
            limit: MAX_SYMBOL_NAME_BYTES,
        });
    }
    let at = start + bytes.len() as u64;
    if at == end {
        return Err(reader.invalid("unterminated symbol name", start));
    }
    let mut chunk = [0; 64];
    let count = (end - at)
        .min(64)
        .min((MAX_SYMBOL_NAME_BYTES + 1 - bytes.len()) as u64) as usize;
    let count = count.min(*budget);
    if count == 0 {
        return Ok(None);
    }
    reader.read_into(at, &mut chunk[..count])?;
    *budget -= count;
    if let Some(nul) = chunk[..count].iter().position(|byte| *byte == 0) {
        bytes.extend_from_slice(&chunk[..nul]);
        return Ok(Some(file_text(bytes)));
    }
    bytes.extend_from_slice(&chunk[..count]);
    Ok(None)
}
