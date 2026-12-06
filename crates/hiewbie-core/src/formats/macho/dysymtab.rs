//! Semantic rows for the legacy `LC_DYSYMTAB` module tables.

use std::collections::BTreeMap;

use super::commands::Symtab;
use crate::ByteSource;
use crate::formats::{
    Endian, Executable, FileRange, FormatError, MAX_FORMAT_RECORDS, Reader, StructureKind,
    StructureRecord, StructureStatus, VirtualAddress, u32_at, u64_at,
};

#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
enum Kind {
    Toc,
    Modules,
    References,
    ExternalRelocations,
}

impl Kind {
    fn label(self) -> &'static str {
        match self {
            Self::Toc => "TableOfContents",
            Self::Modules => "Modules",
            Self::References => "ExternalReferences",
            Self::ExternalRelocations => "ExternalRelocations",
        }
    }
}

#[derive(Clone, Copy, Debug)]
struct Table {
    offset: u64,
    count: usize,
    width: u64,
}

impl Table {
    fn len(self) -> u64 {
        self.count as u64 * self.width
    }

    fn end(self) -> u64 {
        self.offset + self.len()
    }
}

pub(super) struct Descriptor {
    command_record: usize,
    local_symbols: (usize, usize),
    external_symbols: (usize, usize),
    undefined_symbols: (usize, usize),
    tables: BTreeMap<Kind, Table>,
}

impl Descriptor {
    pub(super) fn new(command_record: usize, bytes: &[u8; 80], endian: Endian) -> Self {
        let pair = |at| {
            (
                u32_at(bytes, at, endian) as usize,
                u32_at(bytes, at + 4, endian) as usize,
            )
        };
        Self {
            command_record,
            local_symbols: pair(8),
            external_symbols: pair(16),
            undefined_symbols: pair(24),
            tables: BTreeMap::new(),
        }
    }

    pub(super) fn table(&mut self, label: &str, offset: u64, count: usize, width: u64) {
        let kind = match label {
            "TableOfContents" => Some(Kind::Toc),
            "Modules" => Some(Kind::Modules),
            "ExternalReferences" => Some(Kind::References),
            "ExternalRelocations" => Some(Kind::ExternalRelocations),
            _ => None,
        };
        if let Some(kind) = kind {
            self.tables.insert(
                kind,
                Table {
                    offset,
                    count,
                    width,
                },
            );
        }
    }
}

pub(super) fn inspect<S: ByteSource>(
    reader: &mut Reader<'_, S>,
    image: &mut Executable,
    descriptor: Descriptor,
    symbols: Option<&Symtab>,
) -> Result<(), FormatError> {
    let symbols = symbols.filter(|symbols| symbols.unavailable.is_none());
    if symbols.is_none() {
        append_command(
            image,
            descriptor.command_record,
            " LC_SYMTAB metadata is unavailable; semantic entries retain their stored fields and diagnose unresolved symbol or name links.",
        );
    }

    if let Some(symbols) = symbols {
        for (name, (first, count)) in [
            ("local", descriptor.local_symbols),
            ("external", descriptor.external_symbols),
            ("undefined", descriptor.undefined_symbols),
        ] {
            if !fits(first, count, symbols.count) {
                append_command(
                    image,
                    descriptor.command_record,
                    &format!(
                        " {name} symbol range exceeds LC_SYMTAB; raw fields remain available."
                    ),
                );
            }
        }
    }

    let blocked = overlapping_tables(&descriptor, symbols, image.bitness);
    for (kind, reason) in &blocked {
        mark_table(image, *kind, reason);
        append_command(
            image,
            descriptor.command_record,
            &format!(
                " Dysymtab.{} semantic decoding unavailable: {reason}.",
                kind.label()
            ),
        );
    }

    if let Some(table) = descriptor.tables.get(&Kind::Modules).copied()
        && !blocked.contains_key(&Kind::Modules)
    {
        inspect_modules(reader, image, &descriptor, symbols, table)?;
    }
    if let Some(table) = descriptor.tables.get(&Kind::Toc).copied()
        && !blocked.contains_key(&Kind::Toc)
    {
        inspect_toc(reader, image, &descriptor, symbols, table)?;
    }
    if let Some(table) = descriptor.tables.get(&Kind::References).copied()
        && !blocked.contains_key(&Kind::References)
    {
        inspect_references(reader, image, &descriptor, symbols, table)?;
    }
    Ok(())
}

fn overlapping_tables(
    descriptor: &Descriptor,
    symbols: Option<&Symtab>,
    bitness: u8,
) -> BTreeMap<Kind, String> {
    let mut blocked = BTreeMap::new();
    let tables: Vec<_> = descriptor
        .tables
        .iter()
        .map(|(&kind, &table)| (kind, table))
        .collect();
    for (position, (left_kind, left)) in tables.iter().copied().enumerate() {
        for (right_kind, right) in tables[position + 1..].iter().copied() {
            if overlaps(left.offset, left.end(), right.offset, right.end()) {
                blocked.insert(
                    left_kind,
                    format!("overlaps Dysymtab.{}", right_kind.label()),
                );
                blocked.insert(
                    right_kind,
                    format!("overlaps Dysymtab.{}", left_kind.label()),
                );
            }
        }
        if let Some(symbols) = symbols {
            let nlist_width = if bitness == 64 { 16 } else { 12 };
            let nlist_end = symbols.offset + symbols.count as u64 * nlist_width;
            let strings_end = symbols.strings + symbols.strings_size;
            if overlaps(left.offset, left.end(), symbols.offset, nlist_end)
                || overlaps(left.offset, left.end(), symbols.strings, strings_end)
            {
                blocked.insert(left_kind, "overlaps LC_SYMTAB storage".into());
            }
        }
    }
    blocked
}

fn overlaps(left_start: u64, left_end: u64, right_start: u64, right_end: u64) -> bool {
    left_start < right_end && right_start < left_end
}

fn inspect_modules<S: ByteSource>(
    reader: &mut Reader<'_, S>,
    image: &mut Executable,
    descriptor: &Descriptor,
    symbols: Option<&Symtab>,
    table: Table,
) -> Result<(), FormatError> {
    for index in 0..table.count {
        if image.records.len() >= MAX_FORMAT_RECORDS {
            note_limit(
                image,
                descriptor.command_record,
                Kind::Modules,
                index,
                table.count,
            );
            break;
        }
        let at = table.offset + index as u64 * table.width;
        let mut bytes = [0; 56];
        reader.read_into(at, &mut bytes[..table.width as usize])?;
        let e = image.endian;
        let module_name = u32_at(&bytes, 0, e);
        let (display, name_link) = match symbols {
            Some(symbols) => match string(reader, symbols, module_name, at) {
                Ok((display, target)) => (display, Link::interpreted(Some(target))),
                Err(error @ FormatError::Document(_)) => return Err(error),
                Err(error) => (
                    "<invalid module name>".into(),
                    Link::unavailable(error.to_string()),
                ),
            },
            None => (
                "<module name unavailable>".into(),
                Link::unavailable("LC_SYMTAB string metadata is unavailable"),
            ),
        };
        let module_record = reader.range(at, table.width)?;
        let iextdefsym = u32_at(&bytes, 4, e) as usize;
        let nextdefsym = u32_at(&bytes, 8, e) as usize;
        let irefsym = u32_at(&bytes, 12, e) as usize;
        let nrefsym = u32_at(&bytes, 16, e) as usize;
        let ilocalsym = u32_at(&bytes, 20, e) as usize;
        let nlocalsym = u32_at(&bytes, 24, e) as usize;
        let iextrel = u32_at(&bytes, 28, e) as usize;
        let nextrel = u32_at(&bytes, 32, e) as usize;
        let init_term = u32_at(&bytes, 36, e);
        let init_term_count = u32_at(&bytes, 40, e);
        let (objc_size, objc_address) = if image.bitness == 64 {
            (u64::from(u32_at(&bytes, 44, e)), u64_at(&bytes, 48, e))
        } else {
            (
                u64::from(u32_at(&bytes, 48, e)),
                u64::from(u32_at(&bytes, 44, e)),
            )
        };
        if !push(
            reader,
            image,
            descriptor.command_record,
            StructureRecord {
                name: format!("Dysymtab.Module[{index}] {display}"),
                kind: StructureKind::DataDirectory,
                record: module_record,
                target: name_link.target,
                status: name_link.status,
                detail: name_link.describe(format!(
                    "module name string index={module_name}; external definitions={iextdefsym}+{nextdefsym}; references={irefsym}+{nrefsym}; local symbols={ilocalsym}+{nlocalsym}; external relocations={iextrel}+{nextrel}; init={}+{}; term={}+{}; Objective-C module info VA=0x{objc_address:X}+0x{objc_size:X}",
                    init_term & 0xffff,
                    init_term_count & 0xffff,
                    init_term >> 16,
                    init_term_count >> 16,
                )),
            },
        )? {
            break;
        }

        let nlist_width = if image.bitness == 64 { 16 } else { 12 };
        let extdefs = match symbols {
            Some(symbols) => checked_link(indexed_span(
                reader,
                symbols.offset,
                symbols.count,
                nlist_width,
                iextdefsym,
                nextdefsym,
                at + 4,
                "Mach-O module external-definition range is out of bounds",
            ))?,
            None => Link::unavailable("LC_SYMTAB nlist metadata is unavailable"),
        };
        let locals = match symbols {
            Some(symbols) => checked_link(indexed_span(
                reader,
                symbols.offset,
                symbols.count,
                nlist_width,
                ilocalsym,
                nlocalsym,
                at + 20,
                "Mach-O module local-symbol range is out of bounds",
            ))?,
            None => Link::unavailable("LC_SYMTAB nlist metadata is unavailable"),
        };
        let references = checked_link(table_span(
            reader,
            descriptor.tables.get(&Kind::References).copied(),
            irefsym,
            nrefsym,
            at + 12,
            "Mach-O module external-reference range is out of bounds",
        ))?;
        let relocations = checked_link(table_span(
            reader,
            descriptor.tables.get(&Kind::ExternalRelocations).copied(),
            iextrel,
            nextrel,
            at + 28,
            "Mach-O module external-relocation range is out of bounds",
        ))?;
        for (suffix, relative, link, detail) in [
            (
                "ExternalDefinitions",
                4,
                extdefs,
                format!("nlist records {iextdefsym}+{nextdefsym}"),
            ),
            (
                "References",
                12,
                references,
                format!("external-reference records {irefsym}+{nrefsym}"),
            ),
            (
                "LocalSymbols",
                20,
                locals,
                format!("nlist records {ilocalsym}+{nlocalsym}"),
            ),
            (
                "ExternalRelocations",
                28,
                relocations,
                format!("external relocation records {iextrel}+{nextrel}"),
            ),
        ] {
            if !push(
                reader,
                image,
                descriptor.command_record,
                StructureRecord {
                    name: format!("Dysymtab.Module[{index}].{suffix}"),
                    kind: StructureKind::DataDirectory,
                    record: reader.range(at + relative, 8)?,
                    target: link.target,
                    status: link.status,
                    detail: link.describe(detail),
                },
            )? {
                return Ok(());
            }
        }
        if !push(
            reader,
            image,
            descriptor.command_record,
            StructureRecord {
                name: format!("Dysymtab.Module[{index}].InitTerm"),
                kind: StructureKind::DataDirectory,
                record: reader.range(at + 36, 8)?,
                target: None,
                status: StructureStatus::Interpreted,
                detail: format!(
                    "initializer entries {}+{}; terminator entries {}+{}",
                    init_term & 0xffff,
                    init_term_count & 0xffff,
                    init_term >> 16,
                    init_term_count >> 16,
                ),
            },
        )? {
            return Ok(());
        }
        let objc_target = mapped_span(image, objc_address, objc_size);
        let objc_status = if objc_size == 0 || objc_target.is_some() {
            StructureStatus::Interpreted
        } else {
            StructureStatus::Unsupported
        };
        if !push(
            reader,
            image,
            descriptor.command_record,
            StructureRecord {
                name: format!("Dysymtab.Module[{index}].ObjcModuleInfo"),
                kind: StructureKind::DataDirectory,
                record: reader.range(at + 44, if image.bitness == 64 { 12 } else { 8 })?,
                target: objc_target,
                status: objc_status,
                detail: if objc_size == 0 {
                    "no Objective-C module metadata".into()
                } else if objc_target.is_some() {
                    format!("Objective-C module metadata VA=0x{objc_address:X}+0x{objc_size:X}")
                } else {
                    format!(
                        "Objective-C module metadata VA=0x{objc_address:X}+0x{objc_size:X} is not uniquely file-backed"
                    )
                },
            },
        )? {
            return Ok(());
        }
    }
    Ok(())
}

fn inspect_toc<S: ByteSource>(
    reader: &mut Reader<'_, S>,
    image: &mut Executable,
    descriptor: &Descriptor,
    symbols: Option<&Symtab>,
    table: Table,
) -> Result<(), FormatError> {
    let modules = descriptor.tables.get(&Kind::Modules).copied();
    let nlist_width = if image.bitness == 64 { 16 } else { 12 };
    for index in 0..table.count {
        if image.records.len() >= MAX_FORMAT_RECORDS {
            note_limit(
                image,
                descriptor.command_record,
                Kind::Toc,
                index,
                table.count,
            );
            break;
        }
        let at = table.offset + index as u64 * table.width;
        let bytes = reader.read::<8>(at)?;
        let symbol = u32_at(&bytes, 0, image.endian) as usize;
        let module = u32_at(&bytes, 4, image.endian) as usize;
        let symbol_link = match symbols {
            Some(symbols) => checked_link(indexed_span(
                reader,
                symbols.offset,
                symbols.count,
                nlist_width,
                symbol,
                1,
                at,
                "Mach-O table-of-contents symbol index is out of bounds",
            ))?,
            None => Link::unavailable("LC_SYMTAB nlist metadata is unavailable"),
        };
        let module_link = checked_link(table_span(
            reader,
            modules,
            module,
            1,
            at + 4,
            "Mach-O table-of-contents module index is out of bounds",
        ))?;
        let record = reader.range(at, 8)?;
        for (suffix, field, link, detail) in [
            (
                "Symbol",
                reader.range(at, 4)?,
                symbol_link,
                format!("external definition nlist[{symbol}]"),
            ),
            (
                "Module",
                reader.range(at + 4, 4)?,
                module_link,
                format!("module[{module}]"),
            ),
        ] {
            if !push(
                reader,
                image,
                descriptor.command_record,
                StructureRecord {
                    name: format!("Dysymtab.Toc[{index}].{suffix}"),
                    kind: StructureKind::DataDirectory,
                    record: field,
                    target: link.target,
                    status: link.status,
                    detail: link.describe(format!(
                        "{detail}; TOC record at file 0x{:X}",
                        record.offset.get()
                    )),
                },
            )? {
                return Ok(());
            }
        }
    }
    Ok(())
}

fn inspect_references<S: ByteSource>(
    reader: &mut Reader<'_, S>,
    image: &mut Executable,
    descriptor: &Descriptor,
    symbols: Option<&Symtab>,
    table: Table,
) -> Result<(), FormatError> {
    let nlist_width = if image.bitness == 64 { 16 } else { 12 };
    for index in 0..table.count {
        if image.records.len() >= MAX_FORMAT_RECORDS {
            note_limit(
                image,
                descriptor.command_record,
                Kind::References,
                index,
                table.count,
            );
            break;
        }
        let at = table.offset + index as u64 * table.width;
        let bytes = reader.read::<4>(at)?;
        let word = u32_at(&bytes, 0, image.endian);
        let (symbol, flags) = match image.endian {
            Endian::Little => (word & 0x00ff_ffff, word >> 24),
            Endian::Big => (word >> 8, word & 0xff),
        };
        let link = match symbols {
            Some(symbols) => checked_link(indexed_span(
                reader,
                symbols.offset,
                symbols.count,
                nlist_width,
                symbol as usize,
                1,
                at,
                "Mach-O external-reference symbol index is out of bounds",
            ))?,
            None => Link::unavailable("LC_SYMTAB nlist metadata is unavailable"),
        };
        if !push(
            reader,
            image,
            descriptor.command_record,
            StructureRecord {
                name: format!("Dysymtab.ExternalReference[{index}].Symbol"),
                kind: StructureKind::DataDirectory,
                record: reader.range(at, 4)?,
                target: link.target,
                status: link.status,
                detail: link.describe(format!("nlist[{symbol}]; reference flags=0x{flags:02X}")),
            },
        )? {
            return Ok(());
        }
    }
    Ok(())
}

struct Link {
    target: Option<FileRange>,
    status: StructureStatus,
    diagnostic: Option<String>,
}

impl Link {
    fn interpreted(target: Option<FileRange>) -> Self {
        Self {
            target,
            status: StructureStatus::Interpreted,
            diagnostic: None,
        }
    }

    fn unavailable(reason: impl Into<String>) -> Self {
        Self {
            target: None,
            status: StructureStatus::Unsupported,
            diagnostic: Some(reason.into()),
        }
    }

    fn describe(&self, mut detail: String) -> String {
        if let Some(diagnostic) = &self.diagnostic {
            detail.push_str(&format!(". Destination unavailable: {diagnostic}"));
        }
        detail
    }
}

fn checked_link(result: Result<Option<FileRange>, FormatError>) -> Result<Link, FormatError> {
    match result {
        Ok(target) => Ok(Link::interpreted(target)),
        Err(error @ FormatError::Document(_)) => Err(error),
        Err(error) => Ok(Link::unavailable(error.to_string())),
    }
}

#[allow(clippy::too_many_arguments)]
fn indexed_span<S: ByteSource>(
    reader: &Reader<'_, S>,
    offset: u64,
    total: usize,
    width: u64,
    first: usize,
    count: usize,
    field: u64,
    message: &'static str,
) -> Result<Option<FileRange>, FormatError> {
    if !fits(first, count, total) {
        return Err(reader.invalid(message, field));
    }
    if count == 0 {
        return Ok(None);
    }
    let at = offset
        .checked_add(first as u64 * width)
        .ok_or_else(|| reader.invalid(message, field))?;
    reader.range(at, count as u64 * width).map(Some)
}

fn table_span<S: ByteSource>(
    reader: &Reader<'_, S>,
    table: Option<Table>,
    first: usize,
    count: usize,
    field: u64,
    message: &'static str,
) -> Result<Option<FileRange>, FormatError> {
    let Some(table) = table else {
        return if count == 0 {
            Ok(None)
        } else {
            Err(reader.invalid(message, field))
        };
    };
    indexed_span(
        reader,
        table.offset,
        table.count,
        table.width,
        first,
        count,
        field,
        message,
    )
}

fn fits(first: usize, count: usize, total: usize) -> bool {
    first <= total && count <= total - first
}

fn string<S: ByteSource>(
    reader: &mut Reader<'_, S>,
    symbols: &Symtab,
    index: u32,
    field: u64,
) -> Result<(String, FileRange), FormatError> {
    let index = u64::from(index);
    if index >= symbols.strings_size {
        return Err(reader.invalid("Mach-O module name index is out of bounds", field));
    }
    let available = symbols.strings_size - index;
    let size = available.min(256) as usize;
    let mut bytes = vec![0; size];
    reader.read_into(symbols.strings + index, &mut bytes)?;
    if let Some(end) = bytes.iter().position(|&byte| byte == 0) {
        let target = reader.range(symbols.strings + index, end as u64 + 1)?;
        return Ok((super::super::name(&bytes[..end]), target));
    }
    if available > 256 {
        let target = reader.range(symbols.strings + index, 256)?;
        Ok((
            format!("{} [name abbreviated]", super::super::name(&bytes)),
            target,
        ))
    } else {
        Err(reader.invalid("Mach-O module name is unterminated", field))
    }
}

fn mapped_span(image: &Executable, address: u64, len: u64) -> Option<FileRange> {
    if len == 0 {
        return None;
    }
    let first = image.unique_va_to_file(VirtualAddress::new(address)).ok()?;
    let last_address = address.checked_add(len - 1)?;
    let last = image
        .unique_va_to_file(VirtualAddress::new(last_address))
        .ok()?;
    (last.get().checked_sub(first.get()) == Some(len - 1))
        .then_some(FileRange { offset: first, len })
}

fn push<S: ByteSource>(
    reader: &Reader<'_, S>,
    image: &mut Executable,
    command_record: usize,
    record: StructureRecord,
) -> Result<bool, FormatError> {
    if image.records.len() >= MAX_FORMAT_RECORDS {
        append_command(
            image,
            command_record,
            " Semantic Dysymtab rows stopped at the structure-record limit; checked raw tables remain available.",
        );
        return Ok(false);
    }
    reader.record(image, record)?;
    Ok(true)
}

fn note_limit(
    image: &mut Executable,
    command_record: usize,
    kind: Kind,
    done: usize,
    total: usize,
) {
    append_command(
        image,
        command_record,
        &format!(
            " Dysymtab.{} decoded {done} of {total} entries before the structure-record limit; raw table remains available.",
            kind.label()
        ),
    );
}

fn mark_table(image: &mut Executable, kind: Kind, reason: &str) {
    let name = format!("Dysymtab.{}", kind.label());
    if let Some(record) = image.records.iter_mut().find(|record| record.name == name) {
        record.status = StructureStatus::Unsupported;
        record
            .detail
            .push_str(&format!(" Semantic decoding unavailable: {reason}."));
    }
}

fn append_command(image: &mut Executable, command_record: usize, detail: &str) {
    if let Some(record) = image.records.get_mut(command_record) {
        record.detail.push_str(detail);
    }
}
