//! Relocation metadata and patch extents, never relocation application.

use std::collections::BTreeMap;

use super::Layout;
use super::sections::{
    self, SHF_COMPRESSED, SHF_TLS, SHT_DYNSYM, SHT_NOBITS, SHT_REL, SHT_RELA, SHT_RELR, SHT_SYMTAB,
    SHT_SYMTAB_SHNDX, Section,
};
use crate::ByteSource;
use crate::formats::{
    Endian, Executable, FileRange, FormatError, MAX_FORMAT_RECORDS, Reader, StructureKind,
    StructureRecord, StructureStatus, u16_at, u32_at, u64_at,
};

#[derive(Clone, Copy)]
struct Type {
    name: &'static str,
    width: u64,
    addend: Addend,
    aligned: bool,
}

#[derive(Clone, Copy)]
enum Addend {
    Scalar,
    Prel31,
    Unused,
    Zero,
}

enum TargetError {
    Metadata(&'static str),
    Read(FormatError),
}

impl From<&'static str> for TargetError {
    fn from(message: &'static str) -> Self {
        Self::Metadata(message)
    }
}

impl From<FormatError> for TargetError {
    fn from(error: FormatError) -> Self {
        Self::Read(error)
    }
}

impl std::fmt::Display for TargetError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Metadata(message) => f.write_str(message),
            Self::Read(error) => error.fmt(f),
        }
    }
}

struct Tables<'a> {
    layout: &'a Layout,
    sections: &'a [Section],
    limit: usize,
    extended: BTreeMap<usize, Option<Section>>,
    tls: Vec<(u64, u64)>,
}

impl<'a> Tables<'a> {
    fn new(layout: &'a Layout, sections: &'a [Section], limit: usize) -> Self {
        let mut extended = BTreeMap::new();
        let mut tls = Vec::new();
        for section in sections {
            if section.kind == SHT_SYMTAB_SHNDX {
                extended
                    .entry(section.link as usize)
                    .and_modify(|value| *value = None)
                    .or_insert(Some(*section));
            }
            if section.flags & (SHF_TLS | 2) == (SHF_TLS | 2) && section.size != 0 {
                tls.push((
                    section.address,
                    section.address.saturating_add(section.size),
                ));
            }
        }
        tls.sort_unstable();
        let mut merged: Vec<(u64, u64)> = Vec::new();
        for (start, end) in tls {
            if let Some(last) = merged.last_mut().filter(|last| start <= last.1) {
                last.1 = last.1.max(end);
            } else {
                merged.push((start, end));
            }
        }
        Self {
            layout,
            sections,
            limit,
            extended,
            tls: merged,
        }
    }

    fn intersects_tls(&self, start: u64, end: u64) -> bool {
        let index = self.tls.partition_point(|range| range.1 <= start);
        self.tls.get(index).is_some_and(|range| range.0 < end)
    }
}

pub(super) fn inspect<S: ByteSource>(
    reader: &mut Reader<'_, S>,
    image: &mut Executable,
    layout: &Layout,
    sections: &[Section],
    limit: usize,
) -> Result<(), FormatError> {
    let tables = Tables::new(layout, sections, limit);
    let mut work = 0;
    for section in sections {
        if !matches!(section.kind, SHT_REL | SHT_RELA | SHT_RELR) || section.size == 0 {
            continue;
        }
        if !sections::room(reader, image, 1)? {
            break;
        }
        let result = if section.flags & SHF_COMPRESSED != 0 {
            Err(FormatError::Unsupported("compressed ELF relocation table"))
        } else if section.kind == SHT_RELR {
            relr(reader, image, &tables, section, &mut work)
        } else {
            ordinary(reader, image, &tables, section, &mut work)
        };
        match result {
            Ok(()) => {}
            Err(error @ FormatError::Document(_)) => return Err(error),
            Err(error) => {
                sections::push(
                    reader,
                    image,
                    StructureRecord {
                        name: format!("Relocation[{}]", section.index),
                        kind: StructureKind::Relocation,
                        record: reader
                            .range(section.header, layout.sections.minimum_stride as u64)?,
                        target: None,
                        status: StructureStatus::Unsupported,
                        detail: format!("relocation table unavailable or incomplete: {error}"),
                    },
                )?;
            }
        }
    }
    Ok(())
}

fn consume<S: ByteSource>(
    reader: &Reader<'_, S>,
    image: &mut Executable,
    work: &mut usize,
) -> Result<bool, FormatError> {
    if *work == MAX_FORMAT_RECORDS {
        sections::note(
            reader,
            image,
            "ELF relocation work limit reached (4096 encoded words/decoded targets); remaining entries are omitted.",
        )?;
        return Ok(false);
    }
    *work += 1;
    Ok(true)
}

fn table<S: ByteSource>(
    reader: &Reader<'_, S>,
    section: &Section,
    minimum: u64,
) -> Result<u64, FormatError> {
    if section.entry_size < minimum || !section.size.is_multiple_of(section.entry_size) {
        return Err(reader.invalid("invalid ELF relocation entry size", section.header));
    }
    reader.range(section.offset, section.size)?;
    Ok(section.size / section.entry_size)
}

fn ordinary<S: ByteSource>(
    reader: &mut Reader<'_, S>,
    image: &mut Executable,
    tables: &Tables<'_>,
    section: &Section,
    work: &mut usize,
) -> Result<(), FormatError> {
    let Tables {
        layout,
        sections,
        limit,
        ..
    } = tables;
    let limit = *limit;
    if !matches!(layout.file_type, 1..=3) {
        return Err(FormatError::Unsupported(
            "relocations for this ELF file type",
        ));
    }
    let scalar = u64::from(layout.bitness / 8);
    let explicit = section.kind == SHT_RELA;
    let size = scalar * if explicit { 3 } else { 2 };
    let count = table(reader, section, size)?;
    let symbols = sections
        .get(section.link as usize)
        .filter(|symbols| matches!(symbols.kind, SHT_SYMTAB | SHT_DYNSYM))
        .ok_or_else(|| {
            reader.invalid(
                "ELF relocation link must identify a symbol table",
                section.header,
            )
        })?;
    if layout.file_type == 1 && (section.info == 0 || section.info as usize >= sections.len()) {
        return Err(reader.invalid(
            "ELF relocatable relocation requires a target section",
            section.header,
        ));
    }
    if section.info as usize >= sections.len() {
        return Err(reader.invalid(
            "ELF relocation target section is out of range",
            section.header,
        ));
    }
    for index in 0..count {
        if !sections::room(reader, image, 2)? || !consume(reader, image, work)? {
            break;
        }
        let at = section.offset + index * section.entry_size;
        let mut bytes = [0; 24];
        reader.read_into_with_limit(at, &mut bytes[..size as usize], limit)?;
        let offset = sections::word(&bytes, 0, layout.bitness, layout.endian);
        let info = sections::word(&bytes, scalar as usize, layout.bitness, layout.endian);
        let (symbol, kind) = if layout.bitness == 64 {
            (info >> 32, info as u32)
        } else {
            (info >> 8, (info & 0xff) as u32)
        };
        let raw_addend = explicit
            .then(|| sections::word(&bytes, (scalar * 2) as usize, layout.bitness, layout.endian));
        let label = format!("Relocation[{}:{index}]", section.index);
        let record = reader.range(at, size)?;
        let description = relocation_type(layout.raw_machine, layout.bitness, kind);
        let supported_info = matches!(
            (layout.raw_machine, layout.bitness),
            (3 | 40, 32) | (62, 32 | 64) | (183, 64)
        );
        let mut detail = format!(
            "{}; r_offset=0x{offset:X}; r_info=0x{info:X}",
            if explicit { "RELA" } else { "REL" }
        );
        if supported_info {
            detail.push_str(&format!("; type={kind}; symbol={symbol}"));
        } else {
            detail.push_str("; machine-specific r_info layout not interpreted");
        }
        if let Some(addend) = raw_addend {
            detail.push_str(&format!(
                "; explicit addend={}",
                signed(addend, layout.bitness)
            ));
        }
        let mut status = StructureStatus::Interpreted;
        let mut target = None;
        if let Some(ty) = description {
            detail.push_str(&format!("; {}", ty.name));
            if ty.width == 0 {
                detail.push_str("; NONE has no affected bytes");
            } else {
                match affected(reader, image, tables, section, offset, ty.width, ty.aligned) {
                    Ok(span) => {
                        target = Some(span);
                        detail.push_str(&format!("; affected width={}", ty.width));
                        if (section.info != 0
                            && sections[section.info as usize].flags & SHF_TLS != 0)
                            || (layout.file_type != 1
                                && tables.intersects_tls(offset, offset.saturating_add(ty.width)))
                        {
                            detail.push_str(
                                "; stored TLS initialization template, not a runtime TLS address",
                            );
                        }
                        if !explicit {
                            let file = span.offset.get() - reader.slice.offset.get();
                            let mut stored = [0; 8];
                            reader.read_into_with_limit(
                                file,
                                &mut stored[..ty.width as usize],
                                limit,
                            )?;
                            let raw = integer(&stored[..ty.width as usize], layout.endian);
                            let addend = match ty.addend {
                                Addend::Scalar => format!(
                                    "implicit addend={} (signed field interpretation)",
                                    signed(raw, (ty.width * 8) as u8)
                                ),
                                Addend::Prel31 => {
                                    format!("implicit addend={}", signed(raw & 0x7fff_ffff, 31))
                                }
                                Addend::Unused => "addend is unused by this relocation".into(),
                                Addend::Zero => {
                                    "implicit addend=0 (stored resolver value is not the addend)"
                                        .into()
                                }
                            };
                            detail.push_str(&format!("; stored raw=0x{raw:X}; {addend}"));
                        }
                    }
                    Err(TargetError::Read(error @ FormatError::Document(_))) => return Err(error),
                    Err(reason) => {
                        status = StructureStatus::Unsupported;
                        detail.push_str("; ");
                        detail.push_str(&reason.to_string());
                        if !explicit {
                            detail.push_str("; implicit addend unavailable");
                        }
                    }
                }
            }
        } else {
            status = StructureStatus::Unsupported;
            detail.push_str(
                "; unknown or unsupported machine/type/class; affected width not inferred",
            );
            if !explicit {
                detail.push_str("; implicit addend unavailable");
            }
        }
        if section.entry_size > size {
            detail.push_str("; extended entry stride, trailing bytes uninterpreted");
        }
        if explicit && layout.raw_machine == 183 && kind == 1026 {
            detail.push_str("; JUMP_SLOT explicit-addend use is platform-defined");
        }
        if layout.file_type == 1 {
            detail.push_str("; section-relative target");
        } else {
            detail.push_str("; link-time VA target; no runtime load bias applied");
        }
        sections::push(
            reader,
            image,
            StructureRecord {
                name: label.clone(),
                kind: StructureKind::Relocation,
                record,
                target,
                status,
                detail,
            },
        )?;
        for (name, value, relative) in [("Offset", offset, 0), ("Info", info, scalar)] {
            sections::field(
                reader,
                image,
                format!("{label}.{name}"),
                value,
                at + relative,
                scalar,
            )?;
        }
        if let Some(value) = raw_addend {
            sections::field(
                reader,
                image,
                format!("{label}.Addend"),
                value,
                at + scalar * 2,
                scalar,
            )?;
        }
        // These machine families use the gABI r_info packing. Unknown psABIs
        // retain r_info intact instead of inventing a symbol index interpretation.
        if supported_info {
            symbol_record(reader, image, tables, symbols, symbol, record, label)?;
        }
    }
    Ok(())
}

fn affected<S: ByteSource>(
    reader: &mut Reader<'_, S>,
    image: &Executable,
    tables: &Tables<'_>,
    relocation: &Section,
    address: u64,
    width: u64,
    aligned: bool,
) -> Result<FileRange, TargetError> {
    let Tables {
        layout,
        sections,
        limit,
        ..
    } = tables;
    if aligned && !address.is_multiple_of(width) {
        return Err("dynamic relocation target is misaligned for this psABI".into());
    }
    let section = (relocation.info != 0).then(|| &sections[relocation.info as usize]);
    if let Some(section) = section {
        if section.flags & SHF_COMPRESSED != 0 {
            return Err(
                "relocation offsets address uncompressed data; no direct file target".into(),
            );
        }
        if section.kind == SHT_NOBITS {
            return Err("NOBITS target has no stored bytes".into());
        }
        if sections::is_legacy_compressed(reader, layout, sections, section, *limit)? {
            return Err(
                "GNU compressed target requires decompression; no direct file target".into(),
            );
        }
    }
    if layout.file_type == 1 {
        let section = section.ok_or("relocatable target section is absent")?;
        if section.kind == 0 {
            return Err("null target section has no bytes".into());
        }
        if address > section.size || width > section.size - address {
            return Err("affected span exceeds the target section".into());
        }
        reader
            .range(section.offset, section.size)
            .map_err(|_| "target section exceeds the file")?;
        return reader
            .range(section.offset + address, width)
            .map_err(|_| TargetError::Metadata("affected span exceeds the file"));
    }
    let span = mapped_span(reader, image, address, width)?;
    if let Some(section) = section {
        let relative = address
            .checked_sub(section.address)
            .ok_or("relocation VA precedes its target section")?;
        if relative > section.size || width > section.size - relative {
            return Err("affected VA span exceeds its target section".into());
        }
        let expected = section
            .offset
            .checked_add(relative)
            .ok_or("section file span overflows")?;
        if reader.range(expected, width).ok() != Some(span) {
            return Err("section and load mapping disagree on affected bytes".into());
        }
    }
    Ok(span)
}

fn mapped_span<S: ByteSource>(
    reader: &Reader<'_, S>,
    image: &Executable,
    address: u64,
    width: u64,
) -> Result<FileRange, &'static str> {
    let end = address
        .checked_add(width)
        .ok_or("relocation address span overflows")?;
    if image.bitness == 32 && end > 1_u64 << 32 {
        return Err("relocation address span exceeds ELF32");
    }
    let mut found = None;
    for region in &image.regions {
        let start = region.address.get();
        let memory_end = start
            .checked_add(region.memory_size)
            .ok_or("load mapping overflows")?;
        if start >= end || address >= memory_end {
            continue;
        }
        if found.is_some() {
            return Err("affected span intersects overlapping mappings");
        }
        let delta = address
            .checked_sub(start)
            .ok_or("affected span crosses a mapping boundary")?;
        if width > region.memory_size - delta
            || delta > region.file.len
            || width > region.file.len - delta
        {
            return Err("affected span crosses a mapping or zero-fill boundary");
        }
        let file = region
            .file
            .offset
            .get()
            .checked_add(delta)
            .ok_or("affected file span overflows")?;
        let relative = file
            .checked_sub(reader.slice.offset.get())
            .ok_or("affected span precedes selected image")?;
        found = Some(
            reader
                .range(relative, width)
                .map_err(|_| "affected span exceeds selected image")?,
        );
    }
    found.ok_or("affected address has no file-backed mapping")
}

fn symbol_record<S: ByteSource>(
    reader: &mut Reader<'_, S>,
    image: &mut Executable,
    tables: &Tables<'_>,
    symbols: &Section,
    index: u64,
    record: FileRange,
    label: String,
) -> Result<(), FormatError> {
    let Tables {
        layout,
        sections,
        limit,
        ..
    } = tables;
    let limit = *limit;
    let size = if layout.bitness == 64 { 24 } else { 16 };
    let mut backing = None;
    let result = (|| {
        if symbols.flags & SHF_COMPRESSED != 0 {
            return Err(FormatError::Unsupported("compressed ELF symbol table"));
        }
        if symbols.entry_size < size
            || !symbols.size.is_multiple_of(symbols.entry_size)
            || index >= symbols.size / symbols.entry_size
        {
            return Err(reader.invalid(
                "ELF relocation symbol index or stride is invalid",
                symbols.header,
            ));
        }
        reader.range(symbols.offset, symbols.size)?;
        let at = symbols.offset + index * symbols.entry_size;
        let target = reader.range(at, size)?;
        backing = Some(target);
        let mut bytes = [0; 24];
        reader.read_into_with_limit(at, &mut bytes[..size as usize], limit)?;
        let (value, length, info, raw_section) = if layout.bitness == 64 {
            (
                u64_at(&bytes, 8, layout.endian),
                u64_at(&bytes, 16, layout.endian),
                bytes[4],
                u16_at(&bytes, 6, layout.endian),
            )
        } else {
            (
                u64::from(u32_at(&bytes, 4, layout.endian)),
                u64::from(u32_at(&bytes, 8, layout.endian)),
                bytes[12],
                u16_at(&bytes, 14, layout.endian),
            )
        };
        let name_index = u32_at(&bytes, 0, layout.endian);
        let names = sections.get(symbols.link as usize).ok_or_else(|| {
            reader.invalid(
                "ELF symbol string link is outside the section table",
                symbols.header,
            )
        })?;
        let name = sections::string(reader, names, name_index, limit)?;
        let section = symbol_section(reader, tables, symbols, index, raw_section)?;
        let semantics = if info & 15 == 6 {
            "TLS offset; no process-independent definition"
        } else if raw_section != 0xffff {
            match raw_section {
                0 => "undefined, no in-file definition",
                0xfff1 => "ABS constant, not a file definition",
                0xfff2 => "COMMON allocation/alignment, not stored bytes",
                0xff00..=0xffff => "reserved section index",
                _ => "section-backed symbol metadata",
            }
        } else {
            "extended section index"
        };
        let backing = section
            .and_then(|at| sections.get(at))
            .map_or("", |section| {
                if section.kind == SHT_NOBITS {
                    "; NOBITS definition has no stored bytes"
                } else if section.flags & SHF_COMPRESSED != 0 {
                    "; compressed definition has no direct file bytes"
                } else {
                    ""
                }
            });
        Ok((
            target,
            format!(
                "symbol #{index} {name:?}; table section={}; binding={}; type={}; value=0x{value:X}; size={length}; section={}; {semantics}{backing}; target is the symbol record, not its runtime definition",
                symbols.index,
                info >> 4,
                info & 15,
                section.map_or_else(|| format!("0x{raw_section:X}"), |index| index.to_string())
            ),
        ))
    })();
    let (target, status, detail) = match result {
        Ok((target, detail)) => (Some(target), StructureStatus::Interpreted, detail),
        Err(error @ FormatError::Document(_)) => return Err(error),
        Err(error) => (
            backing,
            StructureStatus::Unsupported,
            format!(
                "symbol #{index}; metadata interpretation unavailable: {error}; any target is the raw symbol record"
            ),
        ),
    };
    sections::push(
        reader,
        image,
        StructureRecord {
            name: format!("{label}.Symbol"),
            kind: StructureKind::Relocation,
            record,
            target,
            status,
            detail,
        },
    )?;
    Ok(())
}

fn symbol_section<S: ByteSource>(
    reader: &mut Reader<'_, S>,
    tables: &Tables<'_>,
    symbols: &Section,
    index: u64,
    raw: u16,
) -> Result<Option<usize>, FormatError> {
    let Tables {
        layout,
        sections,
        limit,
        ..
    } = tables;
    let table = match tables.extended.get(&symbols.index) {
        Some(Some(table)) => Some(table),
        Some(None) => {
            return Err(reader.invalid("duplicate ELF symbol section index tables", symbols.header));
        }
        None => None,
    };
    let extended = if let Some(table) = table {
        if table.flags & SHF_COMPRESSED != 0
            || table.entry_size != 4
            || table.size != symbols.size / symbols.entry_size * 4
            || table.info != 0
        {
            return Err(reader.invalid("invalid ELF symbol section index table", table.header));
        }
        reader.range(table.offset, table.size)?;
        u32_at(
            &sections::read::<4, _>(reader, table.offset + index * 4, *limit)?,
            0,
            layout.endian,
        )
    } else {
        0
    };
    match raw {
        0xffff if extended >= 0xff00 && (extended as usize) < sections.len() => {
            Ok(Some(extended as usize))
        }
        0xffff => Err(reader.invalid(
            "missing or invalid extended ELF symbol section index",
            symbols.header,
        )),
        _ if extended != 0 => Err(reader.invalid(
            "ELF non-extended symbol has an extended index value",
            symbols.header,
        )),
        1..0xff00 if (raw as usize) < sections.len() => Ok(Some(raw as usize)),
        1..0xff00 => {
            Err(reader.invalid("ELF symbol section index is out of range", symbols.header))
        }
        _ => Ok(None),
    }
}

fn relr<S: ByteSource>(
    reader: &mut Reader<'_, S>,
    image: &mut Executable,
    tables: &Tables<'_>,
    section: &Section,
    work: &mut usize,
) -> Result<(), FormatError> {
    let layout = tables.layout;
    let limit = tables.limit;
    if !matches!(layout.file_type, 2 | 3) {
        return Err(FormatError::Unsupported("RELR requires ET_EXEC or ET_DYN"));
    }
    let width = u64::from(layout.bitness / 8);
    if section.entry_size != width {
        return Err(reader.invalid(
            "RELR entry size must equal the ELF address width",
            section.header,
        ));
    }
    let count = table(reader, section, width)?;
    if section.link != 0 || section.info != 0 {
        return Err(reader.invalid("RELR has no symbol or target-section link", section.header));
    }
    let mut next = None;
    for index in 0..count {
        if !sections::room(reader, image, 1)? || !consume(reader, image, work)? {
            break;
        }
        let at = section.offset + index * width;
        let mut bytes = [0; 8];
        reader.read_into_with_limit(at, &mut bytes[..width as usize], limit)?;
        let value = sections::word(&bytes, 0, layout.bitness, layout.endian);
        let record = reader.range(at, width)?;
        if value & 1 == 0 {
            relr_record(
                reader,
                image,
                tables,
                section,
                (index, 0),
                record,
                (value, value),
            )?;
            next = value
                .checked_add(width)
                .filter(|next| layout.bitness == 64 || *next <= 1_u64 << 32);
            if next.is_none() {
                return Err(reader.invalid("RELR address continuation overflows", at));
            }
        } else {
            let Some(base) = next else {
                sections::push(
                    reader,
                    image,
                    StructureRecord {
                        name: format!("Relr[{}:{index}:0]", section.index),
                        kind: StructureKind::Relocation,
                        record,
                        target: None,
                        status: StructureStatus::Unsupported,
                        detail: format!(
                            "RELR raw word=0x{value:X}; bitmap precedes an address entry"
                        ),
                    },
                )?;
                continue;
            };
            for bit in 1..layout.bitness {
                if value & (1_u64 << bit) == 0 {
                    continue;
                }
                if !sections::room(reader, image, 1)? || !consume(reader, image, work)? {
                    return Ok(());
                }
                let address = base
                    .checked_add(u64::from(bit - 1) * width)
                    .ok_or_else(|| reader.invalid("RELR bitmap address overflows", at))?;
                relr_record(
                    reader,
                    image,
                    tables,
                    section,
                    (index, bit),
                    record,
                    (value, address),
                )?;
            }
            if value == 1 {
                sections::push(
                    reader,
                    image,
                    StructureRecord {
                        name: format!("Relr[{}:{index}:0]", section.index),
                        kind: StructureKind::Relocation,
                        record,
                        target: None,
                        status: StructureStatus::Interpreted,
                        detail: format!(
                            "RELR empty bitmap 0x1; base=0x{base:X}; no affected bytes"
                        ),
                    },
                )?;
            }
            next = base
                .checked_add(u64::from(layout.bitness - 1) * width)
                .filter(|next| layout.bitness == 64 || *next <= 1_u64 << 32);
            if next.is_none() {
                return Err(reader.invalid("RELR bitmap continuation overflows", at));
            }
        }
    }
    Ok(())
}

fn relr_record<S: ByteSource>(
    reader: &mut Reader<'_, S>,
    image: &mut Executable,
    tables: &Tables<'_>,
    section: &Section,
    (word, bit): (u64, u8),
    record: FileRange,
    (raw, address): (u64, u64),
) -> Result<(), FormatError> {
    let layout = tables.layout;
    let width = u64::from(layout.bitness / 8);
    let mut detail = format!(
        "RELR encoded word=0x{raw:X}; bit={bit}; link-time VA=0x{address:X}; affected width={width}; no runtime load bias applied"
    );
    // RELR only requires an even direct address, not pointer-sized alignment.
    let (target, status) = match affected(reader, image, tables, section, address, width, false) {
        Ok(span) => {
            let mut bytes = [0; 8];
            reader.read_into_with_limit(
                span.offset.get() - reader.slice.offset.get(),
                &mut bytes[..width as usize],
                tables.limit,
            )?;
            detail.push_str(&format!(
                "; stored implicit addend raw=0x{:X}",
                sections::word(&bytes, 0, layout.bitness, layout.endian)
            ));
            (Some(span), StructureStatus::Interpreted)
        }
        Err(TargetError::Read(error @ FormatError::Document(_))) => return Err(error),
        Err(reason) => {
            detail.push_str("; ");
            detail.push_str(&reason.to_string());
            (None, StructureStatus::Unsupported)
        }
    };
    sections::push(
        reader,
        image,
        StructureRecord {
            name: format!("Relr[{}:{word}:{bit}]", section.index),
            kind: StructureKind::Relocation,
            record,
            target,
            status,
            detail,
        },
    )?;
    Ok(())
}

fn integer(bytes: &[u8], endian: Endian) -> u64 {
    match endian {
        Endian::Little => bytes.iter().enumerate().fold(0, |value, (shift, &byte)| {
            value | (u64::from(byte) << (shift * 8))
        }),
        Endian::Big => bytes
            .iter()
            .fold(0, |value, &byte| (value << 8) | u64::from(byte)),
    }
}

fn signed(value: u64, bits: u8) -> i64 {
    ((value << (64 - bits)) as i64) >> (64 - bits)
}

fn relocation_type(machine: u16, bits: u8, kind: u32) -> Option<Type> {
    use Addend::{Prel31, Scalar, Unused, Zero};
    let pointer = u64::from(bits / 8);
    let (name, width, addend, aligned) = match (machine, bits, kind) {
        (3, 32, 0) => ("R_386_NONE", 0, Unused, false),
        (3, 32, 1) => ("R_386_32", 4, Scalar, false),
        (3, 32, 2) => ("R_386_PC32", 4, Scalar, false),
        (3, 32, 6) => ("R_386_GLOB_DAT", 4, Unused, false),
        (3, 32, 7) => ("R_386_JMP_SLOT", 4, Unused, false),
        (3, 32, 8) => ("R_386_RELATIVE", 4, Scalar, false),
        (3, 32, 20) => ("R_386_16", 2, Scalar, false),
        (3, 32, 21) => ("R_386_PC16", 2, Scalar, false),
        (3, 32, 22) => ("R_386_8", 1, Scalar, false),
        (3, 32, 23) => ("R_386_PC8", 1, Scalar, false),
        (62, _, 0) => ("R_X86_64_NONE", 0, Unused, false),
        (62, _, 1) => ("R_X86_64_64", 8, Scalar, false),
        (62, _, 2) => ("R_X86_64_PC32", 4, Scalar, false),
        (62, _, 6) => ("R_X86_64_GLOB_DAT", pointer, Unused, false),
        (62, _, 7) => ("R_X86_64_JUMP_SLOT", pointer, Unused, false),
        (62, _, 8) => ("R_X86_64_RELATIVE", pointer, Scalar, false),
        (62, _, 10) => ("R_X86_64_32", 4, Scalar, false),
        (62, _, 11) => ("R_X86_64_32S", 4, Scalar, false),
        (62, _, 12) => ("R_X86_64_16", 2, Scalar, false),
        (62, _, 13) => ("R_X86_64_PC16", 2, Scalar, false),
        (62, _, 14) => ("R_X86_64_8", 1, Scalar, false),
        (62, _, 15) => ("R_X86_64_PC8", 1, Scalar, false),
        (62, 64, 24) => ("R_X86_64_PC64", 8, Scalar, false),
        (40, 32, 0) => ("R_ARM_NONE", 0, Unused, false),
        (40, 32, 2) => ("R_ARM_ABS32", 4, Scalar, false),
        (40, 32, 3) => ("R_ARM_REL32", 4, Scalar, false),
        (40, 32, 5) => ("R_ARM_ABS16", 2, Scalar, false),
        (40, 32, 8) => ("R_ARM_ABS8", 1, Scalar, false),
        (40, 32, 21) => ("R_ARM_GLOB_DAT", 4, Scalar, true),
        (40, 32, 22) => ("R_ARM_JUMP_SLOT", 4, Zero, true),
        (40, 32, 23) => ("R_ARM_RELATIVE", 4, Scalar, true),
        (40, 32, 42) => ("R_ARM_PREL31", 4, Prel31, false),
        (183, 64, 0 | 256) => ("R_AARCH64_NONE", 0, Unused, false),
        (183, 64, 257) => ("R_AARCH64_ABS64", 8, Scalar, false),
        (183, 64, 258) => ("R_AARCH64_ABS32", 4, Scalar, false),
        (183, 64, 259) => ("R_AARCH64_ABS16", 2, Scalar, false),
        (183, 64, 260) => ("R_AARCH64_PREL64", 8, Scalar, false),
        (183, 64, 261) => ("R_AARCH64_PREL32", 4, Scalar, false),
        (183, 64, 262) => ("R_AARCH64_PREL16", 2, Scalar, false),
        (183, 64, 1025) => ("R_AARCH64_GLOB_DAT", 8, Scalar, true),
        (183, 64, 1026) => ("R_AARCH64_JUMP_SLOT", 8, Zero, true),
        (183, 64, 1027) => ("R_AARCH64_RELATIVE", 8, Scalar, true),
        _ => return None,
    };
    Some(Type {
        name,
        width,
        addend,
        aligned,
    })
}
