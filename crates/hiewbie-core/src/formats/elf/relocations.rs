//! Relocation metadata and patch extents, never relocation application.

use std::cell::RefCell;
use std::collections::BTreeMap;
use std::fmt::Write as _;

use super::Layout;
use super::metadata::{Contents, Metadata};
use super::sections::{
    self, SHF_COMPRESSED, SHF_TLS, SHT_DYNSYM, SHT_NOBITS, SHT_REL, SHT_RELA, SHT_RELR, SHT_SYMTAB,
    SHT_SYMTAB_SHNDX, Section,
};
use crate::ByteSource;
use crate::formats::compressed::LogicalLocation;
use crate::formats::{
    Endian, Executable, FileRange, FormatError, MAX_FORMAT_RECORDS, PointerRelocation, Reader,
    RelocatedValue, StructureKind, StructureRecord, StructureStatus, VirtualAddress, u16_at,
    u32_at, u64_at,
};

#[derive(Clone, Copy)]
struct Type {
    name: &'static str,
    width: u64,
    addend: Addend,
    alignment: u64,
}

#[derive(Clone, Copy)]
enum Addend {
    Scalar,
    Prel31,
    Arm(ArmInstruction),
    Aarch64(Aarch64Instruction),
    Unused,
    Zero,
}

#[derive(Clone, Copy)]
enum ArmInstruction {
    Call,
    Jump,
    ThumbCall,
    ThumbJump,
}

impl ArmInstruction {
    fn addend(self, bytes: &[u8], endian: Endian) -> Option<i64> {
        match self {
            Self::Call | Self::Jump => {
                let word = integer(bytes, endian) as u32;
                let condition = word >> 28;
                let branch = word & 0x0e00_0000 == 0x0a00_0000 && condition != 0xf;
                let link = word & 0x0100_0000 != 0;
                let blx = word & 0xfe00_0000 == 0xfa00_0000;
                let expected = match self {
                    Self::Call => blx || (branch && link && condition == 0xe),
                    Self::Jump => branch && (!link || condition != 0xe),
                    Self::ThumbCall | Self::ThumbJump => unreachable!(),
                };
                expected.then(|| signed(u64::from(word & 0x00ff_ffff), 24) * 4)
            }
            Self::ThumbCall | Self::ThumbJump => {
                let first = halfword(bytes, 0, endian)?;
                let second = halfword(bytes, 2, endian)?;
                if first & 0xf800 != 0xf000 {
                    return None;
                }
                let form = second & 0xd000;
                let expected = match self {
                    Self::ThumbCall => matches!(form, 0xc000 | 0xd000),
                    Self::ThumbJump => form == 0x9000,
                    Self::Call | Self::Jump => unreachable!(),
                };
                if !expected {
                    return None;
                }
                let s = u32::from(first >> 10 & 1);
                let j1 = u32::from(second >> 13 & 1);
                let j2 = u32::from(second >> 11 & 1);
                let i1 = u32::from(j1 == s);
                let i2 = u32::from(j2 == s);
                let high = u32::from(first & 0x03ff);
                if form == 0xc000 {
                    if second & 1 != 0 {
                        return None;
                    }
                    let low = u32::from(second >> 1 & 0x03ff);
                    let field = (s << 24) | (i1 << 23) | (i2 << 22) | (high << 12) | (low << 2);
                    Some(signed(u64::from(field), 25))
                } else {
                    let low = u32::from(second & 0x07ff);
                    let field = (s << 24) | (i1 << 23) | (i2 << 22) | (high << 12) | (low << 1);
                    Some(signed(u64::from(field), 25))
                }
            }
        }
    }
}

fn halfword(bytes: &[u8], at: usize, endian: Endian) -> Option<u16> {
    let bytes: [u8; 2] = bytes.get(at..at + 2)?.try_into().ok()?;
    Some(match endian {
        Endian::Little => u16::from_le_bytes(bytes),
        Endian::Big => u16::from_be_bytes(bytes),
    })
}

#[derive(Clone, Copy)]
enum Aarch64Instruction {
    LoadLiteral,
    Adr,
    Adrp,
    AddLow12,
    LoadStoreLow12 { width: u8 },
    GotLoad32Low12,
    GotLoad64Low12,
    TestBranch,
    ConditionalBranch,
    Jump,
    Call,
}

impl Aarch64Instruction {
    fn addend(self, word: u32) -> Option<i64> {
        let (field, bits, scale) = match self {
            Self::LoadLiteral
                if word & 0x3b00_0000 == 0x1800_0000 && word & 0xc400_0000 != 0xc400_0000 =>
            {
                ((word >> 5) & 0x7ffff, 19, 4)
            }
            Self::Adr if word & 0x9f00_0000 == 0x1000_0000 => (adr_field(word), 21, 1),
            // AAELF64 uses the unscaled field of ADRP as the REL addend.
            Self::Adrp if word & 0x9f00_0000 == 0x9000_0000 => (adr_field(word), 21, 1),
            Self::AddLow12 if word & 0x7fc0_0000 == 0x1100_0000 => ((word >> 10) & 0xfff, 12, 1),
            Self::LoadStoreLow12 { width } if unsigned_memory_width(word) == Some(width) => {
                ((word >> 10) & 0xfff, 12, i64::from(width))
            }
            Self::GotLoad32Low12 if word & 0xffc0_0000 == 0xb940_0000 => {
                ((word >> 10) & 0xfff, 12, 4)
            }
            Self::GotLoad64Low12 if word & 0xffc0_0000 == 0xf940_0000 => {
                ((word >> 10) & 0xfff, 12, 8)
            }
            Self::TestBranch if word & 0x7e00_0000 == 0x3600_0000 => ((word >> 5) & 0x3fff, 14, 4),
            Self::ConditionalBranch
                if word & 0xff00_0000 == 0x5400_0000 || word & 0x7e00_0000 == 0x3400_0000 =>
            {
                ((word >> 5) & 0x7ffff, 19, 4)
            }
            Self::Jump if word & 0xfc00_0000 == 0x1400_0000 => (word & 0x03ff_ffff, 26, 4),
            Self::Call if word & 0xfc00_0000 == 0x9400_0000 => (word & 0x03ff_ffff, 26, 4),
            _ => return None,
        };
        Some(signed(u64::from(field), bits) * scale)
    }
}

fn adr_field(word: u32) -> u32 {
    (((word >> 5) & 0x7ffff) << 2) | ((word >> 29) & 3)
}

fn unsigned_memory_width(word: u32) -> Option<u8> {
    if word & 0x3b00_0000 != 0x3900_0000 {
        return None;
    }
    let size = word >> 30;
    let vector = word & 0x0400_0000 != 0;
    let opcode = (word >> 22) & 3;
    match (vector, size, opcode) {
        (_, _, 0 | 1) | (false, 0..=2, 2) | (false, 0 | 1, 3) => Some(1 << size),
        (true, 0, 2 | 3) => Some(16),
        // The size=3, opc=2 integer form is PRFM. The other fields here are reserved.
        _ => None,
    }
}

impl Type {
    fn stored_detail(
        self,
        bytes: &[u8],
        endian: Endian,
        instruction_endian: Endian,
        explicit: bool,
    ) -> Result<String, &'static str> {
        // ELF fixes the entry and data byte order. A64 code is always little-endian.
        let stored_order = if matches!(self.addend, Addend::Arm(_) | Addend::Aarch64(_)) {
            instruction_endian
        } else {
            endian
        };
        let raw = integer(bytes, stored_order);
        let addend = match self.addend {
            Addend::Arm(instruction) => {
                let addend = instruction
                    .addend(bytes, instruction_endian)
                    .ok_or("affected place does not encode the expected Arm instruction")?;
                if explicit {
                    return Ok(format!("; stored instruction=0x{raw:08X}"));
                }
                format!("implicit addend={addend}")
            }
            Addend::Aarch64(instruction) => {
                let word = raw as u32;
                let addend = instruction
                    .addend(word)
                    .ok_or("affected place does not encode the expected AArch64 instruction")?;
                if explicit {
                    return Ok(format!("; stored instruction=0x{word:08X}"));
                }
                format!("implicit addend={addend}")
            }
            Addend::Scalar => format!(
                "implicit addend={} (signed field interpretation)",
                signed(raw, (self.width * 8) as u8)
            ),
            Addend::Prel31 => format!("implicit addend={}", signed(raw & 0x7fff_ffff, 31)),
            Addend::Unused => "addend is unused by this relocation".into(),
            Addend::Zero => "implicit addend=0 (stored resolver value is not the addend)".into(),
        };
        Ok(format!("; stored raw=0x{raw:X}; {addend}"))
    }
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
    metadata: RefCell<Metadata>,
    names: Option<Contents>,
    legacy: RefCell<BTreeMap<usize, bool>>,
}

impl<'a> Tables<'a> {
    fn new(
        layout: &'a Layout,
        sections: &'a [Section],
        limit: usize,
        metadata: Metadata,
        names: Option<Contents>,
    ) -> Self {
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
            metadata: RefCell::new(metadata),
            names,
            legacy: RefCell::new(BTreeMap::new()),
        }
    }

    fn is_legacy<S: ByteSource>(
        &self,
        reader: &mut Reader<'_, S>,
        section: &Section,
    ) -> Result<bool, FormatError> {
        if section.flags & SHF_COMPRESSED != 0 || section.name == 0 {
            return Ok(false);
        }
        if let Some(&legacy) = self.legacy.borrow().get(&section.index) {
            return Ok(legacy);
        }
        let legacy = if let Some(names) = &self.names {
            names.string(section.name, 256)?.starts_with(b".zdebug")
        } else {
            sections::is_legacy_compressed(reader, self.layout, self.sections, section, self.limit)?
        };
        self.legacy.borrow_mut().insert(section.index, legacy);
        Ok(legacy)
    }

    fn contents<S: ByteSource>(
        &self,
        reader: &mut Reader<'_, S>,
        section: &Section,
    ) -> Result<Contents, FormatError> {
        let legacy = match self.is_legacy(reader, section) {
            Ok(legacy) => legacy,
            Err(error @ FormatError::Document(_)) => return Err(error),
            Err(_) => false,
        };
        let canceled = reader.canceled;
        self.metadata.borrow_mut().contents(
            self.layout,
            section,
            legacy,
            reader.slice,
            canceled,
            |at, bytes| reader.read_into_with_limit(at, bytes, self.limit),
        )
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
    metadata: Metadata,
    decoded_names: Option<Contents>,
) -> Result<(), FormatError> {
    let tables = Tables::new(layout, sections, limit, metadata, decoded_names);
    let mut work = 0;
    for section in sections {
        if !matches!(section.kind, SHT_REL | SHT_RELA | SHT_RELR) || section.size == 0 {
            continue;
        }
        if !sections::room(reader, image, 1)? {
            image.pointer_relocations_incomplete = true;
            break;
        }
        let committed = image.pointer_relocations.len();
        let result = if section.kind == SHT_RELR {
            relr(reader, image, &tables, section, &mut work)
        } else {
            ordinary(reader, image, &tables, section, &mut work)
        };
        match result {
            Ok(()) => {}
            Err(error @ FormatError::Document(_)) => return Err(error),
            Err(error) => {
                image.pointer_relocations.truncate(committed);
                image.pointer_relocations_incomplete = true;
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
        image.pointer_relocations_incomplete = true;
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
    reader: &mut Reader<'_, S>,
    tables: &Tables<'_>,
    section: &Section,
    minimum: u64,
) -> Result<(Contents, u64), FormatError> {
    let contents = tables.contents(reader, section)?;
    if section.entry_size < minimum || !contents.len().is_multiple_of(section.entry_size) {
        return Err(reader.invalid("invalid ELF relocation entry size", section.header));
    }
    let count = contents.len() / section.entry_size;
    Ok((contents, count))
}

fn push_relocation<S: ByteSource>(
    reader: &Reader<'_, S>,
    image: &mut Executable,
    mut record: StructureRecord,
    source: Option<LogicalLocation>,
    target: Option<LogicalLocation>,
) -> Result<(), FormatError> {
    if let Some(location) = source {
        let _ = write!(
            record.detail,
            "; decoded record in section[{}] L+{:X}+{:X}",
            location.section,
            location.offset.get(),
            location.len
        );
    }
    if let Some(location) = target {
        let _ = write!(
            record.detail,
            "; decoded target in section[{}] L+{:X}+{:X}",
            location.section,
            location.offset.get(),
            location.len
        );
    }
    let row = image.records.len();
    if sections::push(reader, image, record)? {
        if let Some(location) = source {
            image.logical_records.insert(row, location);
        }
        if let Some(location) = target {
            image.logical_targets.insert(row, location);
        }
    }
    Ok(())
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
    let (contents, count) = table(reader, tables, section, size)?;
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
            image.pointer_relocations_incomplete = true;
            break;
        }
        let relative = index * section.entry_size;
        let mut bytes = [0; 24];
        contents.read(relative, &mut bytes[..size as usize], |at, bytes| {
            reader.read_into_with_limit(at, bytes, limit)
        })?;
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
        let (record, logical_record) = contents.record(relative, size, reader.slice)?;
        let at = record.offset.get() - reader.slice.offset.get();
        let description = relocation_type(layout.raw_machine, layout.bitness, kind)
            .or_else(|| instruction_relocation(layout.raw_machine, layout.bitness, kind));
        let supported_info = matches!(
            (layout.raw_machine, layout.bitness),
            (3 | 40, 32) | (62 | 183, 32 | 64)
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
        let mut logical_target = None;
        if let Some(ty) = description {
            detail.push_str(&format!("; {}", ty.name));
            if ty.width == 0 {
                detail.push_str("; NONE has no affected bytes");
            } else {
                let affected_span =
                    logical_affected(reader, tables, section, offset, ty.width, ty.alignment)
                        .and_then(|logical| match logical {
                            Some((contents, location)) => Ok((None, Some((contents, location)))),
                            None => affected(
                                reader,
                                image,
                                tables,
                                section,
                                offset,
                                ty.width,
                                ty.alignment,
                            )
                            .map(|span| (Some(span), None)),
                        });
                match affected_span {
                    Ok((raw, logical)) => {
                        target = raw;
                        logical_target = logical.as_ref().map(|(_, location)| *location);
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
                        if !explicit || matches!(ty.addend, Addend::Arm(_) | Addend::Aarch64(_)) {
                            let mut stored = [0; 8];
                            let bytes = &mut stored[..ty.width as usize];
                            if let Some((data, location)) = logical {
                                data.read(location.offset.get(), bytes, |at, bytes| {
                                    reader.read_into_with_limit(at, bytes, limit)
                                })?;
                            } else if let Some(span) = raw {
                                reader.read_into_with_limit(
                                    span.offset.get() - reader.slice.offset.get(),
                                    bytes,
                                    limit,
                                )?;
                            }
                            let instruction_endian = if layout.raw_machine == 183
                                || (layout.raw_machine == 40
                                    && layout.bitness == 32
                                    && matches!(layout.file_type, 2 | 3)
                                    && layout.flags & super::EF_ARM_BE8 != 0)
                            {
                                Endian::Little
                            } else {
                                layout.endian
                            };
                            match ty.stored_detail(
                                bytes,
                                layout.endian,
                                instruction_endian,
                                explicit,
                            ) {
                                Ok(value) => detail.push_str(&value),
                                Err(reason) => {
                                    target = None;
                                    logical_target = None;
                                    status = StructureStatus::Unsupported;
                                    detail.push_str("; ");
                                    detail.push_str(reason);
                                    if !explicit {
                                        detail.push_str("; implicit addend unavailable");
                                    }
                                }
                            }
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
        if explicit
            && matches!(
                (layout.raw_machine, layout.bitness, kind),
                (183, 32, 182) | (183, 64, 1026)
            )
        {
            detail.push_str("; JUMP_SLOT explicit-addend use is platform-defined");
        }
        if layout.file_type == 1 {
            detail.push_str("; section-relative target");
        } else {
            detail.push_str("; link-time VA target; no runtime load bias applied");
        }
        push_relocation(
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
            logical_record,
            logical_target,
        )?;
        if matches!(layout.file_type, 2 | 3)
            && symbol == 0
            && super::dynamic::is_relative_pointer(image.machine, layout.bitness, kind)
            && logical_record.is_none()
            && let Some(source) = target
            && !tables.intersects_tls(offset, offset.saturating_add(source.len))
        {
            image.pointer_relocations.push(PointerRelocation {
                source,
                record,
                value: raw_addend.map_or(RelocatedValue::Stored, |address| {
                    RelocatedValue::Preferred(VirtualAddress::new(address))
                }),
            });
        }
        if logical_record.is_none() {
            for (name, value, relative) in [("Offset", offset, 0), ("Info", info, scalar)] {
                reader.field(
                    image,
                    format!("{label}.{name}"),
                    value,
                    at + relative,
                    scalar,
                )?;
            }
            if let Some(value) = raw_addend {
                reader.field(
                    image,
                    format!("{label}.Addend"),
                    value,
                    at + scalar * 2,
                    scalar,
                )?;
            }
        }
        // These machine families use the gABI r_info packing. Unknown psABIs
        // retain r_info intact instead of inventing a symbol index interpretation.
        if supported_info {
            symbol_record(
                reader,
                image,
                tables,
                symbols,
                symbol,
                (record, logical_record),
                label,
            )?;
        }
    }
    Ok(())
}

fn logical_affected<S: ByteSource>(
    reader: &mut Reader<'_, S>,
    tables: &Tables<'_>,
    relocation: &Section,
    offset: u64,
    width: u64,
    alignment: u64,
) -> Result<Option<(Contents, LogicalLocation)>, TargetError> {
    if tables.layout.file_type != 1 || relocation.info == 0 {
        return Ok(None);
    }
    let section = &tables.sections[relocation.info as usize];
    if section.flags & SHF_COMPRESSED == 0 && !tables.is_legacy(reader, section)? {
        return Ok(None);
    }
    if !offset.is_multiple_of(alignment) {
        return Err("decoded relocation target is misaligned for this psABI".into());
    }
    let contents = tables.contents(reader, section)?;
    let (_, location) = contents.record(offset, width, reader.slice)?;
    Ok(location.map(|location| (contents, location)))
}

fn affected<S: ByteSource>(
    reader: &mut Reader<'_, S>,
    image: &Executable,
    tables: &Tables<'_>,
    relocation: &Section,
    address: u64,
    width: u64,
    alignment: u64,
) -> Result<FileRange, TargetError> {
    let Tables {
        layout, sections, ..
    } = tables;
    if !address.is_multiple_of(alignment) {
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
        if tables.is_legacy(reader, section)? {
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
    (record, logical_record): (FileRange, Option<LogicalLocation>),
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
    let mut logical_target = None;
    let result = (|| {
        let contents = tables.contents(reader, symbols)?;
        if symbols.entry_size < size
            || !contents.len().is_multiple_of(symbols.entry_size)
            || index >= contents.len() / symbols.entry_size
        {
            return Err(reader.invalid(
                "ELF relocation symbol index or stride is invalid",
                symbols.header,
            ));
        }
        let at = index * symbols.entry_size;
        let (target, logical) = contents.record(at, size, reader.slice)?;
        backing = logical.is_none().then_some(target);
        logical_target = logical;
        let mut bytes = [0; 24];
        contents.read(at, &mut bytes[..size as usize], |offset, bytes| {
            reader.read_into_with_limit(offset, bytes, limit)
        })?;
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
        if names.kind != sections::SHT_STRTAB {
            return Err(reader.invalid(
                "ELF relocation symbol name requires a string table",
                names.header,
            ));
        }
        let name = match tables.contents(reader, names)? {
            Contents::Stored { .. } => sections::string(reader, names, name_index, limit)?,
            contents => String::from_utf8_lossy(contents.string(name_index, 256)?).into_owned(),
        };
        let section = symbol_section(
            reader,
            tables,
            symbols,
            contents.len() / symbols.entry_size,
            index,
            raw_section,
        )?;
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
        Ok(format!(
            "symbol #{index} {name:?}; table section={}; binding={}; type={}; value=0x{value:X}; size={length}; section={}; {semantics}{backing}; target is the symbol record, not its runtime definition",
            symbols.index,
            info >> 4,
            info & 15,
            section.map_or_else(|| format!("0x{raw_section:X}"), |index| index.to_string())
        ))
    })();
    let (target, status, detail) = match result {
        Ok(detail) => (backing, StructureStatus::Interpreted, detail),
        Err(error @ FormatError::Document(_)) => return Err(error),
        Err(error) => (
            backing,
            StructureStatus::Unsupported,
            format!(
                "symbol #{index}; metadata interpretation unavailable: {error}; a checked target follows the symbol entry"
            ),
        ),
    };
    push_relocation(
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
        logical_record,
        logical_target,
    )?;
    Ok(())
}

fn symbol_section<S: ByteSource>(
    reader: &mut Reader<'_, S>,
    tables: &Tables<'_>,
    symbols: &Section,
    symbol_count: u64,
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
        let contents = tables.contents(reader, table)?;
        if table.entry_size != 4 || contents.len() != symbol_count * 4 || table.info != 0 {
            return Err(reader.invalid("invalid ELF symbol section index table", table.header));
        }
        let mut bytes = [0; 4];
        contents.read(index * 4, &mut bytes, |at, bytes| {
            reader.read_into_with_limit(at, bytes, *limit)
        })?;
        u32_at(&bytes, 0, layout.endian)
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
    let (contents, count) = table(reader, tables, section, width)?;
    if section.link != 0 || section.info != 0 {
        return Err(reader.invalid("RELR has no symbol or target-section link", section.header));
    }
    let mut next = None;
    for index in 0..count {
        if !sections::room(reader, image, 1)? || !consume(reader, image, work)? {
            image.pointer_relocations_incomplete = true;
            break;
        }
        let relative = index * width;
        let mut bytes = [0; 8];
        contents.read(relative, &mut bytes[..width as usize], |at, bytes| {
            reader.read_into_with_limit(at, bytes, limit)
        })?;
        let value = sections::word(&bytes, 0, layout.bitness, layout.endian);
        let (record, logical_record) = contents.record(relative, width, reader.slice)?;
        let at = record.offset.get() - reader.slice.offset.get();
        if value & 1 == 0 {
            relr_record(
                reader,
                image,
                tables,
                section,
                (index, 0),
                (record, logical_record),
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
                image.pointer_relocations_incomplete = true;
                push_relocation(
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
                    logical_record,
                    None,
                )?;
                continue;
            };
            for bit in 1..layout.bitness {
                if value & (1_u64 << bit) == 0 {
                    continue;
                }
                if !sections::room(reader, image, 1)? || !consume(reader, image, work)? {
                    image.pointer_relocations_incomplete = true;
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
                    (record, logical_record),
                    (value, address),
                )?;
            }
            if value == 1 {
                push_relocation(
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
                    logical_record,
                    None,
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
    (record, logical_record): (FileRange, Option<LogicalLocation>),
    (raw, address): (u64, u64),
) -> Result<(), FormatError> {
    let layout = tables.layout;
    let width = u64::from(layout.bitness / 8);
    let mut detail = format!(
        "RELR encoded word=0x{raw:X}; bit={bit}; link-time VA=0x{address:X}; affected width={width}; no runtime load bias applied"
    );
    // RELR only requires an even direct address, not pointer-sized alignment.
    let (target, status) = match affected(reader, image, tables, section, address, width, 1) {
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
    push_relocation(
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
        logical_record,
        None,
    )?;
    if logical_record.is_none()
        && let Some(source) = target
        && !tables.intersects_tls(address, address.saturating_add(width))
    {
        image.pointer_relocations.push(PointerRelocation {
            source,
            record,
            value: RelocatedValue::Stored,
        });
    }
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

pub(crate) fn relocation_width(machine: u16, bits: u8, kind: u32) -> Option<u64> {
    match (machine, bits, kind) {
        // IRELATIVE writes one address produced by a runtime resolver.
        (3, 32, 42) | (62, 32 | 64, 37) | (40, 32, 160) | (183, 64, 1032) => {
            Some(u64::from(bits / 8))
        }
        _ => relocation_type(machine, bits, kind).map(|encoding| encoding.width),
    }
}

// Instruction relocations describe a place in the section inventory. Keep
// these types separate from the dynamic pointer write-width catalog.
fn instruction_relocation(machine: u16, bits: u8, kind: u32) -> Option<Type> {
    match (machine, bits) {
        (40, 32) => arm_instruction_relocation(kind),
        (183, 32 | 64) => aarch64_instruction_relocation(bits, kind),
        _ => None,
    }
}

fn arm_instruction_relocation(kind: u32) -> Option<Type> {
    use ArmInstruction::{Call, Jump, ThumbCall, ThumbJump};
    let (name, instruction, alignment) = match kind {
        10 => ("R_ARM_THM_CALL", ThumbCall, 2),
        28 => ("R_ARM_CALL", Call, 4),
        29 => ("R_ARM_JUMP24", Jump, 4),
        30 => ("R_ARM_THM_JUMP24", ThumbJump, 2),
        _ => return None,
    };
    Some(Type {
        name,
        width: 4,
        addend: Addend::Arm(instruction),
        alignment,
    })
}

fn aarch64_instruction_relocation(bits: u8, kind: u32) -> Option<Type> {
    use Aarch64Instruction::{
        AddLow12, Adr, Adrp, Call, ConditionalBranch, GotLoad32Low12, GotLoad64Low12, Jump,
        LoadLiteral, LoadStoreLow12, TestBranch,
    };
    let (name, instruction) = match (bits, kind) {
        (32, 9) => ("R_AARCH64_P32_LD_PREL_LO19", LoadLiteral),
        (32, 10) => ("R_AARCH64_P32_ADR_PREL_LO21", Adr),
        (32, 11) => ("R_AARCH64_P32_ADR_PREL_PG_HI21", Adrp),
        (32, 12) => ("R_AARCH64_P32_ADD_ABS_LO12_NC", AddLow12),
        (32, 13) => (
            "R_AARCH64_P32_LDST8_ABS_LO12_NC",
            LoadStoreLow12 { width: 1 },
        ),
        (32, 14) => (
            "R_AARCH64_P32_LDST16_ABS_LO12_NC",
            LoadStoreLow12 { width: 2 },
        ),
        (32, 15) => (
            "R_AARCH64_P32_LDST32_ABS_LO12_NC",
            LoadStoreLow12 { width: 4 },
        ),
        (32, 16) => (
            "R_AARCH64_P32_LDST64_ABS_LO12_NC",
            LoadStoreLow12 { width: 8 },
        ),
        (32, 17) => (
            "R_AARCH64_P32_LDST128_ABS_LO12_NC",
            LoadStoreLow12 { width: 16 },
        ),
        (32, 18) => ("R_AARCH64_P32_TSTBR14", TestBranch),
        (32, 19) => ("R_AARCH64_P32_CONDBR19", ConditionalBranch),
        (32, 20) => ("R_AARCH64_P32_JUMP26", Jump),
        (32, 21) => ("R_AARCH64_P32_CALL26", Call),
        (32, 26) => ("R_AARCH64_P32_ADR_GOT_PAGE", Adrp),
        (32, 27) => ("R_AARCH64_P32_LD32_GOT_LO12_NC", GotLoad32Low12),
        (64, 273) => ("R_AARCH64_LD_PREL_LO19", LoadLiteral),
        (64, 274) => ("R_AARCH64_ADR_PREL_LO21", Adr),
        (64, 275) => ("R_AARCH64_ADR_PREL_PG_HI21", Adrp),
        (64, 276) => ("R_AARCH64_ADR_PREL_PG_HI21_NC", Adrp),
        (64, 277) => ("R_AARCH64_ADD_ABS_LO12_NC", AddLow12),
        (64, 278) => ("R_AARCH64_LDST8_ABS_LO12_NC", LoadStoreLow12 { width: 1 }),
        (64, 279) => ("R_AARCH64_TSTBR14", TestBranch),
        (64, 280) => ("R_AARCH64_CONDBR19", ConditionalBranch),
        (64, 282) => ("R_AARCH64_JUMP26", Jump),
        (64, 283) => ("R_AARCH64_CALL26", Call),
        (64, 284) => ("R_AARCH64_LDST16_ABS_LO12_NC", LoadStoreLow12 { width: 2 }),
        (64, 285) => ("R_AARCH64_LDST32_ABS_LO12_NC", LoadStoreLow12 { width: 4 }),
        (64, 286) => ("R_AARCH64_LDST64_ABS_LO12_NC", LoadStoreLow12 { width: 8 }),
        (64, 299) => (
            "R_AARCH64_LDST128_ABS_LO12_NC",
            LoadStoreLow12 { width: 16 },
        ),
        (64, 311) => ("R_AARCH64_ADR_GOT_PAGE", Adrp),
        (64, 312) => ("R_AARCH64_LD64_GOT_LO12_NC", GotLoad64Low12),
        _ => return None,
    };
    Some(Type {
        name,
        width: 4,
        addend: Addend::Aarch64(instruction),
        alignment: 4,
    })
}

fn relocation_type(machine: u16, bits: u8, kind: u32) -> Option<Type> {
    use Addend::{Prel31, Scalar, Unused, Zero};
    let pointer = u64::from(bits / 8);
    let (name, width, addend, alignment) = match (machine, bits, kind) {
        (3, 32, 0) => ("R_386_NONE", 0, Unused, 1),
        (3, 32, 1) => ("R_386_32", 4, Scalar, 1),
        (3, 32, 2) => ("R_386_PC32", 4, Scalar, 1),
        (3, 32, 6) => ("R_386_GLOB_DAT", 4, Unused, 1),
        (3, 32, 7) => ("R_386_JMP_SLOT", 4, Unused, 1),
        (3, 32, 8) => ("R_386_RELATIVE", 4, Scalar, 1),
        (3, 32, 20) => ("R_386_16", 2, Scalar, 1),
        (3, 32, 21) => ("R_386_PC16", 2, Scalar, 1),
        (3, 32, 22) => ("R_386_8", 1, Scalar, 1),
        (3, 32, 23) => ("R_386_PC8", 1, Scalar, 1),
        (62, _, 0) => ("R_X86_64_NONE", 0, Unused, 1),
        (62, _, 1) => ("R_X86_64_64", 8, Scalar, 1),
        (62, _, 2) => ("R_X86_64_PC32", 4, Scalar, 1),
        (62, 64, 4) => ("R_X86_64_PLT32", 4, Scalar, 1),
        (62, _, 6) => ("R_X86_64_GLOB_DAT", pointer, Unused, 1),
        (62, _, 7) => ("R_X86_64_JUMP_SLOT", pointer, Unused, 1),
        (62, _, 8) => ("R_X86_64_RELATIVE", pointer, Scalar, 1),
        (62, 64, 9) => ("R_X86_64_GOTPCREL", 4, Scalar, 1),
        (62, _, 10) => ("R_X86_64_32", 4, Scalar, 1),
        (62, _, 11) => ("R_X86_64_32S", 4, Scalar, 1),
        (62, _, 12) => ("R_X86_64_16", 2, Scalar, 1),
        (62, _, 13) => ("R_X86_64_PC16", 2, Scalar, 1),
        (62, _, 14) => ("R_X86_64_8", 1, Scalar, 1),
        (62, _, 15) => ("R_X86_64_PC8", 1, Scalar, 1),
        (62, 64, 24) => ("R_X86_64_PC64", 8, Scalar, 1),
        (62, 64, 41) => ("R_X86_64_GOTPCRELX", 4, Scalar, 1),
        (62, 64, 42) => ("R_X86_64_REX_GOTPCRELX", 4, Scalar, 1),
        (40, 32, 0) => ("R_ARM_NONE", 0, Unused, 1),
        (40, 32, 2) => ("R_ARM_ABS32", 4, Scalar, 1),
        (40, 32, 3) => ("R_ARM_REL32", 4, Scalar, 1),
        (40, 32, 5) => ("R_ARM_ABS16", 2, Scalar, 1),
        (40, 32, 8) => ("R_ARM_ABS8", 1, Scalar, 1),
        (40, 32, 21) => ("R_ARM_GLOB_DAT", 4, Scalar, 4),
        (40, 32, 22) => ("R_ARM_JUMP_SLOT", 4, Zero, 4),
        (40, 32, 23) => ("R_ARM_RELATIVE", 4, Scalar, 4),
        (40, 32, 42) => ("R_ARM_PREL31", 4, Prel31, 1),
        (183, 32, 181) => ("R_AARCH64_P32_GLOB_DAT", 4, Scalar, 4),
        (183, 32, 182) => ("R_AARCH64_P32_JUMP_SLOT", 4, Zero, 4),
        (183, 64, 0 | 256) => ("R_AARCH64_NONE", 0, Unused, 1),
        (183, 64, 257) => ("R_AARCH64_ABS64", 8, Scalar, 1),
        (183, 64, 258) => ("R_AARCH64_ABS32", 4, Scalar, 1),
        (183, 64, 259) => ("R_AARCH64_ABS16", 2, Scalar, 1),
        (183, 64, 260) => ("R_AARCH64_PREL64", 8, Scalar, 1),
        (183, 64, 261) => ("R_AARCH64_PREL32", 4, Scalar, 1),
        (183, 64, 262) => ("R_AARCH64_PREL16", 2, Scalar, 1),
        (183, 64, 1025) => ("R_AARCH64_GLOB_DAT", 8, Scalar, 8),
        (183, 64, 1026) => ("R_AARCH64_JUMP_SLOT", 8, Zero, 8),
        (183, 64, 1027) => ("R_AARCH64_RELATIVE", 8, Scalar, 8),
        _ => return None,
    };
    Some(Type {
        name,
        width,
        addend,
        alignment,
    })
}
