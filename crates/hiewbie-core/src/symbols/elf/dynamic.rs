//! Static loader metadata from PT_DYNAMIC and file-backed PT_LOAD ranges.

use std::cell::Cell;
use std::collections::BTreeMap;

use super::{Entry, SHN_ABS, SHN_COMMON, binding_name, read_entry, type_name, visibility_name};
use crate::ByteSource;
use crate::formats::elf::dynamic::{
    DT_GNU_HASH, DT_HASH, DT_JMPREL, DT_NEEDED, DT_REL, DT_RELA, DT_RELR, DT_STRSZ, DT_STRTAB,
    DT_SYMENT, DT_SYMTAB, DT_VERDEF, DT_VERNEED, DT_VERSYM, DynamicTable, DynamicTag, name,
};
use crate::formats::{Executable, FileRange, FormatError, Machine, VirtualAddress};
use crate::symbols::{
    MAX_SYMBOLS, Reader, Symbol, SymbolDependency, SymbolKind, SymbolTable, SymbolTarget, u16_at,
    u32_at, u64_at,
};

mod hash;
mod libraries;
pub(super) use libraries::library_rows;
mod relocations;
pub(crate) use relocations::{ElfBranchPointers, ElfReferenceLoad, ElfReferenceMetadata};
mod versions;

const MAX_MAPPING_CHECKS: usize = 2 * 1024 * 1024;

struct Loader<'a> {
    image: &'a Executable,
    table: &'a DynamicTable,
    tags: BTreeMap<u64, DynamicTag>,
    compressed: &'a [(u64, u64)],
    mapping_checks: Cell<usize>,
}

impl Loader<'_> {
    fn charge_mappings(&self, spans: usize) -> Result<(), FormatError> {
        self.mapping_checks.set(
            spans
                .checked_mul(self.image.regions.len())
                .and_then(|checks| checks.checked_add(self.mapping_checks.get()))
                .filter(|&count| count <= MAX_MAPPING_CHECKS)
                .ok_or(FormatError::Limit {
                    resource: "ELF dynamic load mapping comparisons",
                    limit: MAX_MAPPING_CHECKS,
                })?,
        );
        Ok(())
    }

    fn mapped<S: ByteSource>(
        &self,
        reader: &Reader<'_, S>,
        address: u64,
        length: u64,
    ) -> Result<u64, FormatError> {
        self.charge_mappings(1)?;
        let at = reader.va(self.image, VirtualAddress::new(address), length)?;
        let first = self.compressed.partition_point(|&(_, end)| end <= at);
        if self
            .compressed
            .get(first)
            .is_some_and(|&(start, _)| start < at + length.max(1))
        {
            return Err(reader.invalid("ELF dynamic bytes overlap a compressed section", at));
        }
        Ok(at)
    }

    fn table_at<S: ByteSource>(
        &self,
        reader: &Reader<'_, S>,
        address: u64,
        length: u64,
    ) -> Result<u64, FormatError> {
        let end = address
            .checked_add(length)
            .ok_or_else(|| reader.invalid("ELF dynamic table address overflows", 0))?;
        for kind in [
            DT_HASH,
            DT_GNU_HASH,
            DT_STRTAB,
            DT_SYMTAB,
            DT_RELA,
            DT_REL,
            DT_RELR,
            DT_JMPREL,
            DT_VERSYM,
            DT_VERDEF,
            DT_VERNEED,
        ] {
            if let Some(next) = self.get(kind)
                && address < next
                && next < end
            {
                return Err(reader.invalid("ELF dynamic table crosses another tag's address", 0));
            }
        }
        if address < self.table.address && self.table.address < end {
            return Err(reader.invalid("ELF dynamic table crosses PT_DYNAMIC", 0));
        }
        self.mapped(reader, address, length)
    }

    fn read<const N: usize, S: ByteSource>(
        &self,
        reader: &mut Reader<'_, S>,
        address: u64,
    ) -> Result<[u8; N], FormatError> {
        let at = self.mapped(reader, address, N as u64)?;
        reader.read(at)
    }

    fn get(&self, kind: u64) -> Option<u64> {
        self.tags.get(&kind).map(|tag| tag.value)
    }

    fn required<S: ByteSource>(
        &self,
        reader: &Reader<'_, S>,
        kind: u64,
        message: &'static str,
    ) -> Result<u64, FormatError> {
        self.get(kind)
            .ok_or_else(|| reader.invalid(message, self.table.offset))
    }
}

#[derive(Clone, Copy)]
struct Strings {
    at: u64,
    len: u64,
}

impl Strings {
    fn get<S: ByteSource>(
        self,
        reader: &mut Reader<'_, S>,
        index: u64,
        record: u64,
    ) -> Result<String, FormatError> {
        Ok(String::from_utf8_lossy(&self.raw(reader, index, record)?).into_owned())
    }

    fn raw<S: ByteSource>(
        self,
        reader: &mut Reader<'_, S>,
        index: u64,
        record: u64,
    ) -> Result<Vec<u8>, FormatError> {
        if index >= self.len {
            return Err(reader.invalid("ELF dynamic string index is out of range", record));
        }
        reader.c_string_bytes(self.at + index, self.at + self.len)
    }
}

fn recover<S: ByteSource, T>(
    reader: &mut Reader<'_, S>,
    result: &mut SymbolTable,
    label: &str,
    parsed: Result<T, FormatError>,
) -> Result<Option<T>, FormatError> {
    match parsed {
        Ok(value) => Ok(Some(value)),
        Err(error @ FormatError::Document(_)) => Err(error),
        Err(error) => {
            reader.note(result, &format!("{label} unavailable: {error}"))?;
            Ok(None)
        }
    }
}

pub(super) fn libraries<S: ByteSource>(
    reader: &mut Reader<'_, S>,
    image: &Executable,
    table: &DynamicTable,
    compressed: &[(u64, u64)],
) -> Result<Vec<String>, FormatError> {
    if !table.tags.iter().any(|tag| tag.kind == DT_NEEDED) {
        return Ok(Vec::new());
    }
    let loader = mapped_loader(reader, image, table, compressed)?;
    let strings = read_strings(&loader, reader)?;
    let found = read_dependencies(&loader, reader, strings)?;
    Ok(found.into_iter().map(|library| library.name).collect())
}

pub(super) fn branch_pointers<S: ByteSource>(
    reader: &mut Reader<'_, S>,
    image: &Executable,
    table: &DynamicTable,
    compressed: &[(u64, u64)],
) -> Result<ElfBranchPointers, FormatError> {
    let loader = relocation_loader(reader, image, table, compressed)?;
    relocations::branch_pointers(&loader, reader)
}

fn relocation_loader<'a, S: ByteSource>(
    reader: &mut Reader<'_, S>,
    image: &'a Executable,
    table: &'a DynamicTable,
    compressed: &'a [(u64, u64)],
) -> Result<Loader<'a>, FormatError> {
    // Older Android packed forms can contain loader writes outside the
    // standard DT_REL, DT_RELA, DT_JMPREL, and DT_RELR tables.
    if table.tags.iter().any(|tag| {
        matches!(tag.kind, 0x6000_000f..=0x6000_0012 | 0x6fff_e000..=0x6fff_e003 | 0x6fff_e005)
    }) {
        return Err(FormatError::Unsupported("Android ELF packed relocation format"));
    }
    const ELFOSABI_ARM_FDPIC: u8 = 65;
    if image.machine == Machine::Arm && reader.read::<1>(7)?[0] == ELFOSABI_ARM_FDPIC {
        return Err(FormatError::Unsupported(
            "ARM FDPIC pointer relocation requires runtime segment state",
        ));
    }
    mapped_loader(reader, image, table, compressed)
}

fn mapped_loader<'a, S: ByteSource>(
    reader: &Reader<'_, S>,
    image: &'a Executable,
    table: &'a DynamicTable,
    compressed: &'a [(u64, u64)],
) -> Result<Loader<'a>, FormatError> {
    let mut loader = Loader {
        image,
        table,
        tags: BTreeMap::new(),
        compressed,
        mapping_checks: Cell::new(0),
    };
    if loader.mapped(reader, table.address, table.length)? != table.offset {
        return Err(reader.invalid(
            "ELF PT_DYNAMIC load mapping disagrees with its file offset",
            table.offset,
        ));
    }
    for &tag in &table.tags {
        if tag.kind != DT_NEEDED
            && name(tag.kind) != "unknown"
            && loader.tags.insert(tag.kind, tag).is_some()
        {
            return Err(reader.invalid("duplicate ELF dynamic tag", tag.offset));
        }
    }
    Ok(loader)
}

/// Return whether the loader inventory should replace section-backed DYNSYM.
pub(super) fn parse<S: ByteSource>(
    reader: &mut Reader<'_, S>,
    image: &Executable,
    result: &mut SymbolTable,
    table: &DynamicTable,
    compressed: &[(u64, u64)],
) -> Result<(bool, u64), FormatError> {
    let mut loader = Loader {
        image,
        table,
        tags: BTreeMap::new(),
        compressed,
        mapping_checks: Cell::new(0),
    };
    let at = loader.mapped(reader, table.address, table.length);
    let Some(at) = recover(reader, result, "ELF PT_DYNAMIC load mapping", at)? else {
        return Ok((false, 0));
    };
    if at != table.offset {
        reader.note(
            result,
            "ELF PT_DYNAMIC file bytes disagree with its PT_LOAD mapping.",
        )?;
        return Ok((false, 0));
    }
    for &tag in &table.tags {
        if tag.kind == DT_NEEDED || name(tag.kind) == "unknown" {
            continue;
        }
        if loader.tags.insert(tag.kind, tag).is_some() {
            reader.note(
                result,
                &format!(
                    "Duplicate ELF {} tag; loader inventory unavailable.",
                    name(tag.kind)
                ),
            )?;
            return Ok((false, 0));
        }
    }
    if table.tags.is_empty() {
        reader.note(result, "ELF PT_DYNAMIC contains only DT_NULL; no dynamic symbols or dependencies are declared.")?;
        return Ok((false, 0));
    }
    let strings = read_strings(&loader, reader);
    let Some(strings) = recover(reader, result, "ELF dynamic string table", strings)? else {
        return Ok((false, 0));
    };

    let dependencies = read_dependencies(&loader, reader, strings);
    if let Some(dependencies) = recover(reader, result, "ELF DT_NEEDED list", dependencies)? {
        result.dependencies = dependencies;
    }

    let Some(extent) = symbol_count(&loader, reader, result)? else {
        return Ok((false, 0));
    };
    let relocations = relocations::read(&loader, reader);
    let relocations = recover(reader, result, "ELF dynamic relocations", relocations)?;
    let mut count = extent.count;
    if !extent.complete
        && let Some(index) = relocations
            .as_ref()
            .and_then(|rows| rows.iter().map(|row| row.symbol).max())
    {
        if index >= MAX_SYMBOLS {
            reader.note(
                result,
                "ELF relocation symbol index exceeds the supported symbol extent.",
            )?;
            return Ok((false, 0));
        }
        count = count.max(index + 1);
    }
    let at = symbol_table_at(&loader, reader, count);
    let Some(at) = recover(reader, result, "ELF dynamic symbol table", at)? else {
        return Ok((false, 0));
    };

    let versions = versions::read(&loader, reader, strings, count);
    let versions = recover(reader, result, "ELF symbol versions", versions)?;
    let slots = if let Some(rows) = relocations {
        let checked = relocations::slots(&loader, reader, rows, count);
        recover(reader, result, "ELF dynamic relocation slots", checked)?
    } else {
        None
    };
    let mut incomplete_versions = false;
    let mut uncertain_slots = false;
    let is_64 = image.bitness == 64;
    let width = if is_64 { 24 } else { 16 };
    let start = result.entries.len();
    let text_before_entries = reader.text_bytes;
    let mut bad_gnu_hash = false;
    let powerpc = super::powerpc::Functions::new(loader.image);
    for index in 0..count {
        let at = at + (index * width) as u64;
        let entry = read_entry(reader, at, is_64, image.endian)
            .and_then(|entry| named_entry(reader, entry, strings, index, at));
        let entry = match entry {
            Ok(entry) => entry,
            Err(error @ FormatError::Document(_)) => return Err(error),
            Err(error) => {
                result.entries.truncate(start);
                reader.text_bytes = text_before_entries;
                recover::<_, ()>(reader, result, "ELF dynamic symbol record", Err(error))?;
                return Ok((false, 0));
            }
        };
        bad_gnu_hash |= extent.gnu.as_ref().is_some_and(|gnu| {
            !gnu.matches(
                index,
                entry.as_ref().map_or(&[], |(_, name)| name.as_slice()),
            )
        });
        let Some((entry, symbol_name)) = entry else {
            continue;
        };
        let symbol_name = String::from_utf8_lossy(&symbol_name).into_owned();
        let external = matches!(entry.binding, 1 | 2 | 10);
        let kind = if entry.section == 0 && external {
            SymbolKind::Import
        } else if entry.section != 0 && external && matches!(entry.other & 3, 0 | 3) {
            SymbolKind::Export
        } else {
            SymbolKind::Defined
        };
        let (target, explanation) = if kind == SymbolKind::Import {
            match slots.as_ref().and_then(|slots| slots.get(&index)) {
                Some(slot) => {
                    use relocations::SlotTarget;
                    let (target, status) = match slot.target {
                        SlotTarget::Checked(address) => (
                            SymbolTarget::ImportSlot(VirtualAddress::new(address)),
                            "external code address unresolved",
                        ),
                        SlotTarget::Unbacked => (
                            SymbolTarget::Unavailable,
                            "no checked file-backed import slot",
                        ),
                        SlotTarget::Multiple => {
                            uncertain_slots = true;
                            (
                                SymbolTarget::Unavailable,
                                "multiple relocation slots; no unique target",
                            )
                        }
                        SlotTarget::Shared => {
                            uncertain_slots = true;
                            (
                                SymbolTarget::Unavailable,
                                "slot claimed by multiple symbols; no unique target",
                            )
                        }
                    };
                    (
                        target,
                        format!(
                            "{} pointer slot; relocation record FO {:016X}+{:X}; {status}",
                            slot.kind,
                            slot.record.offset.get(),
                            slot.record.len
                        ),
                    )
                }
                None => (
                    SymbolTarget::Unavailable,
                    "undefined; no checked file-backed import slot".to_owned(),
                ),
            }
        } else {
            let (target, reason) = definition(&loader, reader, entry);
            (target, reason.to_owned())
        };
        let mut detail = format!(
            "ELF PT_DYNAMIC index {index}; {}; {}; {}; value 0x{:X}; section {}; {explanation}",
            binding_name(entry.binding),
            type_name(entry.kind),
            visibility_name(powerpc.plain(entry).other),
            entry.value,
            entry.section,
        );
        if entry.section != 0 {
            detail += &powerpc.note(entry, target.file_offset(loader.image).ok());
        }
        if let Some(versions) = &versions {
            incomplete_versions |= versions.annotate(index, &mut detail);
        }
        let record = reader.range(at, width as u64)?;
        reader.push(
            result,
            Symbol {
                name: symbol_name,
                kind,
                library: None,
                ordinal: None,
                target,
                record,
                size: Some(entry.size),
                detail,
            },
        )?;
    }
    if bad_gnu_hash {
        if !extent.sysv {
            result.entries.truncate(start);
            reader.text_bytes = text_before_entries;
            reader.note(result, "ELF DT_GNU_HASH chains disagree with the symbol names; loader inventory unavailable.")?;
            return Ok((false, 0));
        }
        reader.note(
            result,
            "ELF DT_GNU_HASH chains disagree with the symbol names; extent comes from DT_HASH.",
        )?;
    }
    if incomplete_versions {
        reader.note(
            result,
            "One or more ELF version indices have no validated definition or requirement.",
        )?;
    }
    if uncertain_slots {
        reader.note(result, "Some ELF imports have conflicting slot claims; their symbol rows retain relocation provenance without a slot target.")?;
    }
    if result.entries.len() == start {
        reader.note(
            result,
            "The validated ELF dynamic symbol extent contains no named entries.",
        )?;
    }
    reader.note(result, "ELF loader metadata describes declared dependencies, static definitions, and file-backed slots; runtime bias, interposition, and IFUNC results are unresolved.")?;
    Ok((extent.complete, count as u64))
}

fn read_strings<S: ByteSource>(
    loader: &Loader<'_>,
    reader: &mut Reader<'_, S>,
) -> Result<Strings, FormatError> {
    let address = loader.required(reader, DT_STRTAB, "missing ELF DT_STRTAB")?;
    let len = loader.required(reader, DT_STRSZ, "missing ELF DT_STRSZ")?;
    if len == 0 {
        return Err(reader.invalid("empty ELF dynamic string table", loader.table.offset));
    }
    let at = loader.table_at(reader, address, len)?;
    if reader.read::<1>(at)?[0] != 0 || reader.read::<1>(at + len - 1)?[0] != 0 {
        return Err(reader.invalid("ELF dynamic string table must start and end with NUL", at));
    }
    Ok(Strings { at, len })
}

fn read_dependencies<S: ByteSource>(
    loader: &Loader<'_>,
    reader: &mut Reader<'_, S>,
    strings: Strings,
) -> Result<Vec<SymbolDependency>, FormatError> {
    let mut dependencies = Vec::new();
    for tag in loader.table.tags.iter().filter(|tag| tag.kind == DT_NEEDED) {
        let name = strings.get(reader, tag.value, tag.offset)?;
        if name.is_empty() {
            return Err(reader.invalid("empty ELF DT_NEEDED name", tag.offset));
        }
        reader.retain_text(name.len())?;
        dependencies.push(SymbolDependency {
            name,
            record: reader.range(tag.offset, u64::from(loader.image.bitness / 4))?,
        });
    }
    Ok(dependencies)
}

struct SymbolExtent {
    count: usize,
    complete: bool,
    sysv: bool,
    gnu: Option<hash::GnuExtent>,
}

fn symbol_count<S: ByteSource>(
    loader: &Loader<'_>,
    reader: &mut Reader<'_, S>,
    result: &mut SymbolTable,
) -> Result<Option<SymbolExtent>, FormatError> {
    let sysv = if let Some(at) = loader.get(DT_HASH) {
        let extent = hash::sysv(loader, reader, at);
        recover(reader, result, "ELF DT_HASH", extent)?
    } else {
        None
    };
    let gnu = if let Some(at) = loader.get(DT_GNU_HASH) {
        let extent = hash::gnu(loader, reader, at);
        recover(reader, result, "ELF DT_GNU_HASH", extent)?
    } else {
        None
    };
    let (count, complete) = match (sysv, gnu.as_ref()) {
        (Some(count), Some(gnu))
            if gnu.count > count || (gnu.populated() && gnu.count != count) =>
        {
            reader.note(result, "ELF System V and GNU hash symbol extents disagree; loader symbol inventory unavailable.")?;
            return Ok(None);
        }
        (Some(count), _) => (count, true),
        (None, Some(gnu)) if gnu.populated() => (gnu.count, true),
        (None, Some(gnu)) => {
            reader.note(result, "ELF GNU hash has no populated buckets; the symbol prefix and relocations give only a lower bound.")?;
            (gnu.count, false)
        }
        (None, None) => {
            reader.note(
                result,
                "No validated ELF hash establishes the dynamic symbol extent.",
            )?;
            return Ok(None);
        }
    };
    Ok(Some(SymbolExtent {
        count,
        complete,
        sysv: sysv.is_some(),
        gnu,
    }))
}

fn symbol_table_at<S: ByteSource>(
    loader: &Loader<'_>,
    reader: &Reader<'_, S>,
    count: usize,
) -> Result<u64, FormatError> {
    let address = loader.required(reader, DT_SYMTAB, "missing ELF DT_SYMTAB")?;
    let width = if loader.image.bitness == 64 { 24 } else { 16 };
    if loader.get(DT_SYMENT) != Some(width) {
        return Err(reader.invalid("incorrect or missing ELF DT_SYMENT", loader.table.offset));
    }
    loader.table_at(reader, address, count as u64 * width)
}

fn named_entry<S: ByteSource>(
    reader: &mut Reader<'_, S>,
    entry: Entry,
    strings: Strings,
    index: usize,
    at: u64,
) -> Result<Option<(Entry, Vec<u8>)>, FormatError> {
    if index == 0
        && (entry.name != 0
            || entry.value != 0
            || entry.size != 0
            || entry.binding != 0
            || entry.kind != 0
            || entry.other != 0
            || entry.section != 0)
    {
        return Err(reader.invalid("ELF reserved dynamic symbol zero is not empty", at));
    }
    if entry.name == 0 {
        return Ok(None);
    }
    let name = strings.raw(reader, u64::from(entry.name), at)?;
    Ok(Some((entry, name)))
}

fn definition<S: ByteSource>(
    loader: &Loader<'_>,
    reader: &Reader<'_, S>,
    entry: Entry,
) -> (SymbolTarget, &'static str) {
    let reason = match (entry.kind, entry.section) {
        (10, _) => "GNU IFUNC resolver value; runtime result unavailable",
        (6, _) => "TLS offset; no process-independent address",
        (4, _) => "source-file symbol; no address",
        (_, 0) => "undefined; no address",
        (_, SHN_ABS) => "absolute value; no file-backed target",
        (5, _) | (_, SHN_COMMON) => "unallocated common; no file-backed target",
        (_, super::SHN_LORESERVE..) => "reserved section index; target not interpreted",
        (7.., _) => "OS/processor-specific symbol type; target not interpreted",
        _ => {
            let arm = loader.image.machine == Machine::Arm && entry.kind == 2;
            let thumb = arm && entry.value & 1 != 0;
            let state = super::mips_state(loader.image.machine, entry.kind, entry.other);
            let value = if thumb || state == Some(true) {
                entry.value & !1
            } else {
                entry.value
            };
            return if loader.mapped(reader, value, entry.size.max(1)).is_ok() {
                let address = VirtualAddress::new(entry.value);
                (
                    if let Some(odd) = state {
                        SymbolTarget::State {
                            address: VirtualAddress::new(value),
                            odd,
                        }
                    } else if thumb {
                        SymbolTarget::Thumb(address)
                    } else if arm {
                        SymbolTarget::Arm(address)
                    } else {
                        SymbolTarget::Virtual(address)
                    },
                    "unique file-backed PT_LOAD definition",
                )
            } else {
                (
                    SymbolTarget::Unavailable,
                    "definition has no checked file-backed PT_LOAD span",
                )
            };
        }
    };
    (SymbolTarget::Unavailable, reason)
}
