//! On-demand, bounded symbol/import/export metadata over logical document bytes.
//!
//! Tables are loaded on demand, including for automatic ARM and AArch64 ELF Decode.
//! Table failures leave the existing image mappings and raw-byte editing available.

use crate::file_text;
use crate::formats::compressed::LogicalLocation;
use std::collections::BTreeMap;
use std::sync::atomic::{AtomicBool, Ordering};

use crate::formats::{
    AddressError, BinaryFormat, Endian, Executable, FileRange, FormatError, Machine,
    PointerRelocation, Rva, VirtualAddress,
};
use crate::instructions::DecodeMode;
use crate::{ByteSource, Document, Error, FileOffset, MAX_READ_BYTES};

mod elf;
pub(crate) use elf::{
    ArmMappingInventory, ElfBranchPointers, ElfMappingLoad, ElfReferenceLoad, ElfReferenceMetadata,
};
pub(crate) mod go;
mod macho;
mod msvc_name;
mod pe;

pub use msvc_name::{undecorated_name, undecorated_signature};

#[cfg(test)]
mod tests;

/// Entries of one file. A PE export table alone can hold 65,536 ordinals, and a
/// large binary with debug symbols has more.
pub const MAX_SYMBOLS: usize = 524_288;
pub const MAX_SYMBOL_READ_BYTES: usize = 128 * 1024 * 1024;
/// Microsoft tools cut decorated names at 4,095 bytes.
pub const MAX_SYMBOL_NAME_BYTES: usize = 4096;
pub const MAX_SYMBOL_TEXT_BYTES: usize = 128 * 1024 * 1024;
pub const MAX_SYMBOL_NOTES: usize = 32;

// The listing may run synchronously. Full symbol inspection has its own budget.
const CODE_SYMBOL_BYTES: usize = 2 * 1024 * 1024;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum SymbolKind {
    Defined,
    Dependency,
    Import,
    Export,
    Fixup,
}

impl SymbolKind {
    pub fn matches_view(self, filter: Option<Self>) -> bool {
        filter.is_none_or(|kind| self == kind || (kind == Self::Import && self == Self::Dependency))
    }
}

impl std::fmt::Display for SymbolKind {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(match self {
            Self::Defined => "symbol",
            Self::Dependency => "dependency",
            Self::Import => "import",
            Self::Export => "export",
            Self::Fixup => "fixup",
        })
    }
}

/// A named definition, a pointer slot, and an unresolved name are distinct.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum SymbolTarget {
    Virtual(VirtualAddress),
    /// An ARM-state function whose symbol metadata establishes its ISA.
    Arm(VirtualAddress),
    /// An ARM Thumb function pointer; the low bit is state, not a file byte.
    Thumb(VirtualAddress),
    /// A MIPS function. `odd` is bit 0 of a pointer to it: the function has
    /// MIPS16 or microMIPS instructions. The address does not include it.
    State {
        address: VirtualAddress,
        odd: bool,
    },
    /// A relocatable ARM definition at a validated file offset.
    ArmFile(FileOffset),
    /// A relocatable Thumb definition with the state bit already removed.
    ThumbFile(FileOffset),
    /// A relocatable MIPS function, as [`Self::State`].
    StateFile {
        offset: FileOffset,
        odd: bool,
    },
    File(FileOffset),
    ImportSlot(VirtualAddress),
    /// Local metadata naming an external export. Its definition remains unresolved.
    PeExportForwarder(FileRange),
    Unavailable,
}

impl SymbolTarget {
    pub(crate) fn instruction_mode(self) -> Option<DecodeMode> {
        match self {
            Self::Arm(_) | Self::ArmFile(_) => Some(DecodeMode::Arm),
            Self::Thumb(_) | Self::ThumbFile(_) => Some(DecodeMode::Thumb),
            _ => None,
        }
    }

    /// Bit 0 of a pointer to a function with instruction states.
    pub(crate) fn state(self) -> Option<bool> {
        match self {
            Self::State { odd, .. } | Self::StateFile { odd, .. } => Some(odd),
            _ => None,
        }
    }

    pub fn file_offset(self, image: &Executable) -> Result<FileOffset, AddressError> {
        let offset = match self {
            Self::Virtual(address)
            | Self::Arm(address)
            | Self::State { address, .. }
            | Self::ImportSlot(address) => image.va_to_file(address)?,
            Self::Thumb(address) => image.va_to_file(VirtualAddress::new(address.get() & !1))?,
            Self::File(offset)
            | Self::ArmFile(offset)
            | Self::ThumbFile(offset)
            | Self::StateFile { offset, .. } => offset,
            Self::PeExportForwarder(_) | Self::Unavailable => return Err(AddressError::Unmapped),
        };
        if image.slice.contains(offset) {
            Ok(offset)
        } else {
            Err(AddressError::Unmapped)
        }
    }
}

/// Interpretation only: following `record` exposes metadata, never rebuilds it.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Symbol {
    pub name: String,
    /// `name` is a text of hiewbie for a record that stores no name, as
    /// `Rebase`. The lists show it, and it does not name the target.
    pub label: bool,
    pub kind: SymbolKind,
    pub library: Option<String>,
    pub ordinal: Option<u64>,
    pub target: SymbolTarget,
    pub record: FileRange,
    pub size: Option<u64>,
    pub detail: String,
}

/// The stored bytes and interpretation of one auxiliary record owned by a COFF symbol.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct CoffAuxiliary {
    pub record: FileRange,
    pub detail: String,
}

/// A recorded dependency, in loader order, with its exact declaring bytes.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct SymbolDependency {
    pub name: String,
    pub record: FileRange,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum ArmMappingKind {
    Arm,
    Thumb,
    Aarch64,
    Data,
}

impl ArmMappingKind {
    pub(crate) fn mode(self) -> Option<DecodeMode> {
        match self {
            Self::Arm => Some(DecodeMode::Arm),
            Self::Thumb => Some(DecodeMode::Thumb),
            Self::Aarch64 => Some(DecodeMode::Aarch64),
            Self::Data => None,
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) struct ArmMapping {
    pub range: FileRange,
    pub kind: ArmMappingKind,
}

impl ArmMapping {
    pub(crate) fn applies_to(image: &Executable) -> bool {
        matches!(
            (image.format, image.machine),
            (BinaryFormat::Elf32, Machine::Arm)
                | (BinaryFormat::Elf32 | BinaryFormat::Elf64, Machine::Aarch64)
        )
    }
}

#[derive(Clone, Debug, Default, Eq, PartialEq)]
struct DyldReferenceSources {
    pointers: Vec<PointerRelocation>,
    incomplete: bool,
    stored_bindings_incomplete: bool,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum PeImportKind {
    Ordinary,
    Delay,
}

/// A checked DLL descriptor and the symbol rows it owns in this table.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PeImportDescriptor {
    pub kind: PeImportKind,
    pub name: String,
    pub record: FileRange,
    pub symbols: std::ops::Range<usize>,
    /// The hint stored before each name, in the order of `symbols`. An import
    /// by ordinal has zero.
    hints: Vec<u16>,
}

impl PeImportDescriptor {
    /// The stored hint of an entry in `symbols`.
    pub fn hint(&self, symbol: usize) -> Option<u16> {
        let index = symbol.checked_sub(self.symbols.start)?;
        self.hints.get(index).copied()
    }
}

/// One stored lookup-table or address-table value.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct PeRawImportCell {
    pub rva: Rva,
    pub record: FileRange,
    pub value: u64,
}

/// What the lookup entry of an import slot says about the function.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum PeRawImportEntry {
    Name {
        hint: u16,
        name: String,
        /// The stored hint, directly before the name.
        record: FileRange,
    },
    Ordinal(u16),
    /// The stored value gives no name. The text is the reason.
    Unnamed(String),
}

/// A row of the stored PE import tables, in directory order.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum PeRawImport {
    Descriptor {
        kind: PeImportKind,
        /// The position of the descriptor in its directory.
        index: usize,
        record: FileRange,
        /// The stored fields: five for an ordinary and eight for a delay import.
        words: Vec<u32>,
        /// The DLL name and its first stored byte.
        name: Option<(String, FileRange)>,
    },
    /// An import of the descriptor above. An absent table has no cell.
    Slot {
        index: usize,
        lookup: Option<PeRawImportCell>,
        address: Option<PeRawImportCell>,
        entry: PeRawImportEntry,
    },
    /// Why the rows of the descriptor or the directory end here.
    Problem(String),
}

/// Stored identity for a PE export address-table entry.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PeExportEntry {
    pub symbol_index: usize,
    /// The stored address, including a forwarder string's RVA or an empty entry's zero.
    pub rva: Rva,
    /// Whether the export has a name in the file, including for ordinal aliases.
    pub has_name: bool,
    /// The file refers to a name that cannot be read. `has_name` is false.
    pub unreadable_name: bool,
    /// The local forwarder string. The referenced definition remains unresolved.
    pub forwarder: Option<String>,
}

/// One stored ELF symbol table entry, in table order, for the HIEW SymTbl view.
///
/// Unlike [`Symbol`], every stored entry has a row, including the reserved null
/// entry, unnamed section symbols, and entries the symbol view leaves out.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ElfSymbolRow {
    /// Section header index of the symbol table that stores the entry.
    pub table: usize,
    /// Entry index within that table.
    pub index: u64,
    /// The resolved name, or empty when the entry has none.
    pub name: String,
    pub value: u64,
    pub size: u64,
    pub binding: u8,
    pub kind: u8,
    pub other: u8,
    /// The stored `st_shndx`, before extended indices are resolved.
    pub section: u16,
    pub record: FileRange,
    /// Index into [`SymbolTable::entries`] when the entry is also a symbol.
    pub symbol: Option<usize>,
}

/// One stored Mach-O `nlist` entry, in table order, for the HIEW SymTbl view.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct MachOSymbolRow {
    pub index: u64,
    /// The stored `n_type` byte.
    pub kind: u8,
    pub section: u8,
    pub description: u16,
    pub value: u64,
    /// The resolved name, or empty when the entry has none.
    pub name: String,
    pub record: FileRange,
    /// Index into [`SymbolTable::entries`] when the entry is also a symbol.
    pub symbol: Option<usize>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct SymbolTable {
    pub generation: u64,
    pub slice: FileRange,
    pub entries: Vec<Symbol>,
    pub dependencies: Vec<SymbolDependency>,
    logical_records: BTreeMap<usize, LogicalLocation>,
    logical_targets: BTreeMap<usize, LogicalLocation>,
    coff_auxiliaries: BTreeMap<usize, Vec<CoffAuxiliary>>,
    pe_import_descriptors: Vec<PeImportDescriptor>,
    pe_exports: Vec<PeExportEntry>,
    elf_rows: Vec<ElfSymbolRow>,
    elf_library_rows: Vec<String>,
    macho_rows: Vec<MachOSymbolRow>,
    pub(crate) arm_mappings: Vec<ArmMapping>,
    pub(crate) arm_mappings_incomplete: bool,
    dyld_reference_sources: Option<DyldReferenceSources>,
    /// Coverage limitations, including loader metadata that is not interpreted.
    pub notes: Vec<String>,
}

impl SymbolTable {
    pub fn logical_record(&self, index: usize) -> Option<LogicalLocation> {
        self.logical_records.get(&index).copied()
    }

    pub fn logical_target(&self, index: usize) -> Option<LogicalLocation> {
        self.logical_targets.get(&index).copied()
    }

    /// Auxiliary records of the given primary symbol, in COFF table order.
    pub fn coff_auxiliaries(&self, index: usize) -> &[CoffAuxiliary] {
        self.coff_auxiliaries.get(&index).map_or(&[], Vec::as_slice)
    }

    /// The notes about this file. The note that every PE table has says
    /// nothing about it.
    pub fn coverage_notes(&self) -> impl Iterator<Item = &str> {
        self.notes
            .iter()
            .map(String::as_str)
            .filter(|note| *note != pe::EXTERNAL_SYMBOLS)
    }

    pub fn coverage_note(&self) -> Option<&str> {
        self.coverage_notes().next()
    }

    /// The note that says most about a list without rows. `kind` is `None` for
    /// a list of all symbols.
    pub fn empty_list_note(&self, kind: Option<SymbolKind>) -> Option<&str> {
        let word = match kind {
            Some(SymbolKind::Import) => "import",
            Some(SymbolKind::Export) => "export",
            _ => return self.coverage_note(),
        };
        self.coverage_notes()
            .find(|note| note.contains(word))
            .or_else(|| self.coverage_note())
    }

    pub fn pe_import_descriptors(&self) -> &[PeImportDescriptor] {
        &self.pe_import_descriptors
    }

    /// The descriptor whose tables store the import at `index`.
    pub fn pe_import_descriptor(&self, index: usize) -> Option<&PeImportDescriptor> {
        let next = self
            .pe_import_descriptors
            .partition_point(|descriptor| descriptor.symbols.start <= index);
        self.pe_import_descriptors[..next]
            .iter()
            .rev()
            .find(|descriptor| !descriptor.symbols.is_empty())
            .filter(|descriptor| descriptor.symbols.contains(&index))
    }

    pub fn pe_exports(&self) -> &[PeExportEntry] {
        &self.pe_exports
    }

    /// Every stored ELF symbol table entry, in section and entry order.
    pub fn elf_rows(&self) -> &[ElfSymbolRow] {
        &self.elf_rows
    }

    /// The interpreter and HIEW's display labels for the stored DT_NEEDED
    /// entries. Unresolved labels are never dependencies or jump targets.
    pub fn elf_library_rows(&self) -> &[String] {
        &self.elf_library_rows
    }

    /// Every stored Mach-O `nlist` entry, in table order.
    pub fn macho_rows(&self) -> &[MachOSymbolRow] {
        &self.macho_rows
    }

    fn new(image: &Executable) -> Self {
        Self {
            generation: image.generation,
            slice: image.slice,
            entries: Vec::new(),
            dependencies: Vec::new(),
            logical_records: BTreeMap::new(),
            logical_targets: BTreeMap::new(),
            coff_auxiliaries: BTreeMap::new(),
            pe_import_descriptors: Vec::new(),
            pe_exports: Vec::new(),
            elf_rows: Vec::new(),
            elf_library_rows: Vec::new(),
            macho_rows: Vec::new(),
            arm_mappings: Vec::new(),
            arm_mappings_incomplete: false,
            dyld_reference_sources: None,
            notes: Vec::new(),
        }
    }
}

/// Parse only on explicit request. The image must describe the same logical bytes.
pub fn inspect<S: ByteSource>(
    document: &mut Document<S>,
    image: &Executable,
) -> Result<SymbolTable, FormatError> {
    inspect_with_cancel(document, image, None)
}

pub(crate) fn inspect_cancellable<S: ByteSource>(
    document: &mut Document<S>,
    image: &Executable,
    canceled: &AtomicBool,
) -> Result<SymbolTable, FormatError> {
    inspect_with_cancel(document, image, Some(canceled))
}

fn inspect_with_cancel<S: ByteSource>(
    document: &mut Document<S>,
    image: &Executable,
    canceled: Option<&AtomicBool>,
) -> Result<SymbolTable, FormatError> {
    inspect_with_limits(
        document,
        image,
        canceled,
        MAX_SYMBOL_READ_BYTES,
        MAX_SYMBOL_TEXT_BYTES,
    )
}

fn inspect_with_limits<S: ByteSource>(
    document: &mut Document<S>,
    image: &Executable,
    canceled: Option<&AtomicBool>,
    read_limit: usize,
    text_limit: usize,
) -> Result<SymbolTable, FormatError> {
    if image.generation == u64::MAX || image.generation != document.generation() {
        return Err(FormatError::Unsupported(
            "symbols from stale executable metadata",
        ));
    }
    let mut reader = Reader {
        document,
        slice: image.slice,
        read_bytes: 0,
        text_bytes: 0,
        windows: Some(ReadWindows::default()),
        read_limit,
        text_limit,
        canceled,
    };
    reader.range(0, image.slice.len)?;
    match image.format {
        BinaryFormat::Com => Err(FormatError::Unsupported(
            "symbol tables in headerless DOS COM files",
        )),
        BinaryFormat::Mz => Err(FormatError::Unsupported(
            "DOS MZ symbol/import/export tables",
        )),
        BinaryFormat::Ne => Err(FormatError::Unsupported("NE symbol/import/export tables")),
        BinaryFormat::Le | BinaryFormat::Lx => Err(FormatError::Unsupported(
            "linear executable symbol/import/export tables",
        )),
        BinaryFormat::Nlm | BinaryFormat::Dsk | BinaryFormat::Lan => netware_symbols(image),
        BinaryFormat::Pe32 | BinaryFormat::Pe64 => pe::parse(&mut reader, image),
        BinaryFormat::Coff32 | BinaryFormat::Coff64 => pe::parse_object(&mut reader, image),
        BinaryFormat::Elf32 | BinaryFormat::Elf64 => elf::parse(&mut reader, image),
        BinaryFormat::MachO32 | BinaryFormat::MachO64 => macho::parse(&mut reader, image),
        BinaryFormat::Te32 | BinaryFormat::Te64 | BinaryFormat::TeUnknown => {
            Err(FormatError::Unsupported("TE symbol/import/export tables"))
        }
    }
}

/// A short, one-time inventory for Decode's optional names in ELF and COFF.
/// Large or compressed tables remain available through explicit symbol inspection.
pub(crate) fn inspect_code_definitions<S: ByteSource>(
    document: &mut Document<S>,
    image: &Executable,
    loaded: Option<&SymbolTable>,
) -> BTreeMap<FileOffset, String> {
    let mut names = BTreeMap::new();
    let owned;
    let table = if let Some(table) = loaded {
        table
    } else {
        if matches!(image.format, BinaryFormat::Elf32 | BinaryFormat::Elf64) {
            let mut size = 0u64;
            for section in image
                .elf_sections()
                .iter()
                .filter(|section| matches!(section.kind, 2 | 3 | 11))
            {
                size = size.saturating_add(section.size);
                if size > CODE_SYMBOL_BYTES as u64
                    || section.flags & 0x800 != 0
                    || section.name.starts_with(".zdebug")
                {
                    return names;
                }
            }
        }
        owned = match inspect_with_limits(
            document,
            image,
            None,
            CODE_SYMBOL_BYTES,
            CODE_SYMBOL_BYTES,
        ) {
            Ok(table) => table,
            Err(_) => return names,
        };
        &owned
    };
    let mut spans = Vec::new();
    let mut add_code = |offset: u64, size: u64| {
        if let Some(end) = offset.checked_add(size)
            && end <= document.len()
            && size != 0
        {
            spans.push((offset, end));
        }
    };
    for region in image.regions.iter().filter(|region| region.executable) {
        add_code(
            region.file.offset.get(),
            region.file.len.min(region.memory_size),
        );
    }
    // Relocatable inputs have section-relative definitions before any load mapping.
    for section in image
        .elf_sections()
        .iter()
        .filter(|section| section.flags & 6 == 6 && section.kind != 8)
    {
        add_code(section.offset, section.size);
    }
    if matches!(image.format, BinaryFormat::Coff32 | BinaryFormat::Coff64) {
        for section in image.pe_sections().iter().filter(|section| {
            section.characteristics & 0x2000_0000 != 0 && section.unavailable.is_none()
        }) {
            add_code(section.raw_offset.get(), section.raw_size);
        }
    }
    let spans = merged_spans(spans);
    let mut text_bytes = 0usize;
    for symbol in &table.entries {
        if symbol.name.is_empty()
            || symbol.label
            || symbol.name.starts_with('.')
            || matches!(symbol.name.as_str(), "$a" | "$d" | "$t" | "$x")
            || !matches!(symbol.kind, SymbolKind::Defined | SymbolKind::Export)
        {
            continue;
        }
        if let Ok(offset) = symbol.target.file_offset(image)
            && let Some(index) = spans
                .partition_point(|(start, _)| *start <= offset.get())
                .checked_sub(1)
            && offset.get() < spans[index].1
            && let std::collections::btree_map::Entry::Vacant(entry) = names.entry(offset)
        {
            text_bytes += symbol.name.len();
            if text_bytes > CODE_SYMBOL_BYTES {
                break;
            }
            entry.insert(symbol.name.clone());
        }
    }
    names
}

fn netware_symbols(image: &Executable) -> Result<SymbolTable, FormatError> {
    let module = image
        .netware
        .as_ref()
        .ok_or(FormatError::Unsupported("missing NetWare metadata"))?;
    let mut table = SymbolTable::new(image);
    table.entries.clone_from(&module.symbols);
    table.dependencies = table
        .entries
        .iter()
        .filter(|symbol| symbol.kind == SymbolKind::Dependency)
        .map(|symbol| SymbolDependency {
            name: symbol.name.clone(),
            record: symbol.record,
        })
        .collect();
    table.notes.extend(
        image
            .notes
            .iter()
            .filter(|note| note.starts_with("NetWare "))
            .cloned(),
    );
    Ok(table)
}

pub(crate) use macho::{MachCodeSymbol, MachCodeSymbols, MachReferenceLoad, objc};

pub(crate) fn inspect_macho_code_symbols<S: ByteSource>(
    document: &mut Document<S>,
    image: &Executable,
) -> Result<MachCodeSymbols, FormatError> {
    MachCodeSymbols::read(&mut relocation_reader(document, image)?, image)
}

/// Load candidate pointer slots for explicit navigation or unpaged metadata.
/// Format inspection already owns the PE, TE, and ELF section records.
pub(crate) fn inspect_loader_relocations<S: ByteSource>(
    document: &mut Document<S>,
    image: &Executable,
) -> Result<(Vec<PointerRelocation>, bool), FormatError> {
    if image.ne.is_some() {
        return Ok(image.ne_reference_relocations());
    }
    if matches!(image.format, BinaryFormat::MachO32 | BinaryFormat::MachO64) {
        let mut load = MachReferenceLoad::new(image);
        loop {
            let mut budget = MAX_READ_BYTES;
            if let Some(result) = load.step(document, image, &mut budget)? {
                return Ok(result);
            }
        }
    }
    Ok((Vec::new(), false))
}

pub(crate) fn start_elf_reference_load<S: ByteSource>(
    document: &mut Document<S>,
    image: &Executable,
) -> Result<(ElfReferenceLoad, usize), FormatError> {
    let mut reader = relocation_reader(document, image)?;
    let load = elf::start_reference_load(&mut reader, image)?;
    Ok((load, reader.read_bytes))
}

pub(crate) fn inspect_elf_branch_pointers<S: ByteSource>(
    document: &mut Document<S>,
    image: &Executable,
) -> Result<ElfBranchPointers, FormatError> {
    elf::branch_pointers(&mut relocation_reader(document, image)?, image)
}

pub(crate) use pe::PeImportLoad;

pub(crate) fn inspect_pe_import_spans<S: ByteSource>(
    document: &mut Document<S>,
    image: &Executable,
) -> Result<Vec<(u64, u64)>, FormatError> {
    let mut load = PeImportLoad::new(document, image)?;
    loop {
        if let Some((spans, _)) = load.step(document, image, MAX_READ_BYTES)? {
            return Ok(spans);
        }
    }
}

/// The name that Decode shows for an exported PE address.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct CodeExport {
    pub name: String,
    /// False when the name is only `#` and the ordinal.
    pub named: bool,
    /// True when no executable section holds the address.
    pub data: bool,
}

pub(crate) fn inspect_pe_code_exports<S: ByteSource>(
    document: &mut Document<S>,
    image: &Executable,
) -> Result<BTreeMap<FileOffset, CodeExport>, FormatError> {
    pe::code_exports(&mut relocation_reader(document, image)?, image)
}

pub(crate) fn inspect_pe_code_imports<S: ByteSource>(
    document: &mut Document<S>,
    image: &Executable,
) -> Result<BTreeMap<VirtualAddress, Option<Symbol>>, FormatError> {
    pe::code_imports(&mut relocation_reader(document, image)?, image)
}

/// The names of the libraries that an ELF image needs.
pub(crate) fn inspect_elf_libraries<S: ByteSource>(
    document: &mut Document<S>,
    image: &Executable,
) -> Result<Vec<String>, FormatError> {
    elf::libraries(&mut relocation_reader(document, image)?, image)
}

/// Read the stored import tables of the current PE image.
pub(crate) fn inspect_pe_raw_imports<S: ByteSource>(
    document: &mut Document<S>,
    image: &Executable,
) -> Result<Vec<PeRawImport>, FormatError> {
    if !matches!(image.format, BinaryFormat::Pe32 | BinaryFormat::Pe64) {
        return Err(FormatError::Unsupported("import tables of a non-PE image"));
    }
    pe::raw_imports::read(&mut relocation_reader(document, image)?, image)
}

fn merged_spans(mut spans: Vec<(u64, u64)>) -> Vec<(u64, u64)> {
    spans.sort_unstable();
    let mut merged: Vec<(u64, u64)> = Vec::new();
    for (start, end) in spans {
        if let Some(last) = merged.last_mut().filter(|last| start <= last.1) {
            last.1 = last.1.max(end);
        } else if start < end {
            merged.push((start, end));
        }
    }
    merged
}

fn relocation_reader<'a, S: ByteSource>(
    document: &'a mut Document<S>,
    image: &Executable,
) -> Result<Reader<'a, S>, FormatError> {
    if image.generation == u64::MAX || image.generation != document.generation() {
        return Err(FormatError::Unsupported(
            "relocations from stale executable metadata",
        ));
    }
    Ok(Reader {
        document,
        slice: image.slice,
        read_bytes: 0,
        text_bytes: 0,
        windows: None,
        read_limit: MAX_SYMBOL_READ_BYTES,
        text_limit: MAX_SYMBOL_TEXT_BYTES,
        canceled: None,
    })
}

/// Split off the errors that describe the stored bytes of one row, so that the
/// rows around it stay. Read failures, limits and cancellation end the reading.
fn row<T>(result: Result<T, FormatError>) -> Result<Result<T, FormatError>, FormatError> {
    match result {
        Ok(value) => Ok(Ok(value)),
        Err(
            error @ (FormatError::Invalid { .. }
            | FormatError::InvalidValue { .. }
            | FormatError::Unsupported(_)),
        ) => Ok(Err(error)),
        Err(error) => Err(error),
    }
}

/// Mark a name of which only the first [`MAX_SYMBOL_NAME_BYTES`] bytes are kept.
fn cut_name(bytes: &mut Vec<u8>) {
    bytes.truncate(MAX_SYMBOL_NAME_BYTES - 3);
    bytes.extend_from_slice(b"...");
}

/// File windows that a [`Reader`] keeps while it reads whole tables. A native
/// source checks the file on every read, and a table has many small records
/// and names. The first reads stay exact, so a small table costs its own bytes.
#[derive(Default)]
struct ReadWindows {
    requests: usize,
    slots: Vec<(u64, Vec<u8>)>,
}

impl ReadWindows {
    const BYTES: usize = MAX_READ_BYTES;
    const SLOTS: usize = 64;
    const EXACT_REQUESTS: usize = 256;
}

struct Reader<'a, S: ByteSource> {
    document: &'a mut Document<S>,
    slice: FileRange,
    read_bytes: usize,
    text_bytes: usize,
    read_limit: usize,
    text_limit: usize,
    canceled: Option<&'a AtomicBool>,
    /// `None` reads exactly what a step asks for.
    windows: Option<ReadWindows>,
}

impl<S: ByteSource> Reader<'_, S> {
    fn check_canceled(&self) -> Result<(), FormatError> {
        if self
            .canceled
            .is_some_and(|canceled| canceled.load(Ordering::Acquire))
        {
            Err(FormatError::Document(Error::Canceled("symbol inspection")))
        } else {
            Ok(())
        }
    }

    /// `offset` is relative to the selected image, including for fat Mach-O.
    fn invalid(&self, message: &'static str, offset: u64) -> FormatError {
        FormatError::Invalid {
            message,
            offset: FileOffset::new(self.slice.offset.get().saturating_add(offset)),
        }
    }

    fn range(&self, offset: u64, len: u64) -> Result<FileRange, FormatError> {
        let absolute = self
            .slice
            .offset
            .get()
            .checked_add(offset)
            .ok_or_else(|| self.invalid("symbol file offset overflow", offset))?;
        if offset > self.slice.len
            || len > self.slice.len - offset
            || absolute > self.document.len()
            || len > self.document.len() - absolute
        {
            return Err(self.invalid(
                "symbol structure is outside the selected file slice",
                offset,
            ));
        }
        Ok(FileRange {
            offset: FileOffset::new(absolute),
            len,
        })
    }

    fn charge_read(&mut self, length: usize) -> Result<(), FormatError> {
        self.read_bytes = self
            .read_bytes
            .checked_add(length)
            .filter(|total| *total <= self.read_limit)
            .ok_or(FormatError::Limit {
                resource: "symbol read bytes",
                limit: self.read_limit,
            })?;
        Ok(())
    }

    fn read<const N: usize>(&mut self, offset: u64) -> Result<[u8; N], FormatError> {
        let mut bytes = [0; N];
        self.read_into(offset, &mut bytes)?;
        Ok(bytes)
    }

    fn read_into(&mut self, offset: u64, bytes: &mut [u8]) -> Result<(), FormatError> {
        self.check_canceled()?;
        let range = self.range(offset, bytes.len() as u64)?;
        self.charge_read(bytes.len())?;
        if self.read_window(range.offset.get(), bytes)? != bytes.len() {
            return Err(self.invalid("short symbol structure read", offset));
        }
        self.check_canceled()?;
        Ok(())
    }

    /// Read a record that is far from the one before it. A window around it
    /// would hold no other record.
    fn read_apart(&mut self, offset: u64, bytes: &mut [u8]) -> Result<(), FormatError> {
        let windows = self.windows.take();
        let read = self.read_into(offset, bytes);
        self.windows = windows;
        read
    }

    /// Read from the window around `at`. A request that crosses a window, and
    /// one whose window cannot be read, goes to the document.
    fn read_window(&mut self, at: u64, out: &mut [u8]) -> Result<usize, FormatError> {
        const SIZE: u64 = ReadWindows::BYTES as u64;
        let start = at - at % SIZE;
        let from = (at - start) as usize;
        if let Some(windows) = &mut self.windows {
            windows.requests += 1;
            if windows.requests > ReadWindows::EXACT_REQUESTS
                && from + out.len() <= ReadWindows::BYTES
            {
                windows
                    .slots
                    .resize_with(ReadWindows::SLOTS, Default::default);
                let slot = (start / SIZE) as usize % ReadWindows::SLOTS;
                let (held, bytes) = &mut windows.slots[slot];
                if bytes.is_empty() || *held != start {
                    *held = start;
                    bytes.resize(ReadWindows::BYTES, 0);
                    let count = self.document.read_at(FileOffset::new(start), bytes);
                    bytes.truncate(count.unwrap_or(0));
                }
                if let Some(held) = bytes.get(from..from + out.len()) {
                    out.copy_from_slice(held);
                    return Ok(out.len());
                }
            }
        }
        Ok(self.document.read_at(FileOffset::new(at), out)?)
    }

    fn bytes(&mut self, offset: u64, length: usize) -> Result<Vec<u8>, FormatError> {
        self.check_canceled()?;
        let range = self.range(offset, length as u64)?;
        self.charge_read(length)?;
        let mut bytes = vec![0; length];
        for (index, chunk) in bytes.chunks_mut(MAX_READ_BYTES).enumerate() {
            let at = range.offset.get() + (index * MAX_READ_BYTES) as u64;
            if self.read_window(at, chunk)? != chunk.len() {
                return Err(self.invalid("short symbol data read", offset));
            }
            self.check_canceled()?;
        }
        Ok(bytes)
    }

    fn table(&self, offset: u64, count: u64, size: u64) -> Result<(), FormatError> {
        if count > MAX_SYMBOLS as u64 {
            return Err(FormatError::Limit {
                resource: "symbol table entries",
                limit: MAX_SYMBOLS,
            });
        }
        if count != 0 && size == 0 {
            return Err(self.invalid("zero-size symbol table entry", offset));
        }
        let length = count
            .checked_mul(size)
            .ok_or_else(|| self.invalid("symbol table size overflow", offset))?;
        self.range(offset, length)?;
        Ok(())
    }

    /// Validate the entire VA span, including overlaps in its interior.
    fn va(
        &self,
        image: &Executable,
        address: VirtualAddress,
        length: u64,
    ) -> Result<u64, FormatError> {
        let end = address
            .get()
            .checked_add(length.max(1))
            .ok_or_else(|| self.invalid("symbol virtual span overflow", 0))?;
        let mut owner = None;
        for region in &image.regions {
            let region_end = region
                .address
                .get()
                .checked_add(region.memory_size)
                .ok_or_else(|| self.invalid("symbol mapping overflow", 0))?;
            if region.memory_size != 0
                && address.get() < region_end
                && end > region.address.get()
                && owner.replace(region).is_some()
            {
                return Err(self.invalid("symbol span crosses or overlaps image mappings", 0));
            }
        }
        let region = owner.ok_or_else(|| self.invalid("symbol address is unmapped", 0))?;
        let backed_end = region
            .address
            .get()
            .checked_add(region.memory_size.min(region.file.len))
            .ok_or_else(|| self.invalid("symbol mapping overflow", 0))?;
        if address.get() < region.address.get() || end > backed_end {
            return Err(self.invalid("symbol span has no contiguous file bytes", 0));
        }
        let file = region
            .file
            .offset
            .get()
            .checked_add(address.get() - region.address.get())
            .ok_or_else(|| self.invalid("symbol file offset overflow", 0))?;
        let relative = file
            .checked_sub(self.slice.offset.get())
            .ok_or_else(|| self.invalid("symbol precedes selected slice", 0))?;
        self.range(relative, length)?;
        Ok(relative)
    }

    fn rva(&self, image: &Executable, rva: u64, length: u64) -> Result<u64, FormatError> {
        let address = image
            .rva_to_va(Rva::new(rva))
            .map_err(|_| self.invalid("symbol RVA overflow or unavailable image base", 0))?;
        self.va(image, address, length)
    }

    /// Read a NUL-terminated name within an explicit slice-relative boundary.
    /// A name longer than [`MAX_SYMBOL_NAME_BYTES`] is cut and ends in `...`.
    fn c_string(&mut self, offset: u64, end: u64) -> Result<String, FormatError> {
        Ok(file_text(&self.c_string_bytes(offset, end)?))
    }

    fn c_string_bytes(&mut self, offset: u64, end: u64) -> Result<Vec<u8>, FormatError> {
        if end < offset {
            return Err(self.invalid("reversed symbol string range", offset));
        }
        self.range(offset, end - offset)?;
        let mut bytes = Vec::new();
        let mut at = offset;
        while at < end && bytes.len() <= MAX_SYMBOL_NAME_BYTES {
            let count = (end - at)
                .min(64)
                .min((MAX_SYMBOL_NAME_BYTES + 1 - bytes.len()) as u64)
                as usize;
            let chunk = self.bytes(at, count)?;
            if let Some(nul) = chunk.iter().position(|byte| *byte == 0) {
                bytes.extend_from_slice(&chunk[..nul]);
                return Ok(bytes);
            }
            bytes.extend_from_slice(&chunk);
            at += count as u64;
        }
        if bytes.len() > MAX_SYMBOL_NAME_BYTES {
            cut_name(&mut bytes);
            Ok(bytes)
        } else {
            Err(self.invalid("unterminated symbol name", offset))
        }
    }

    fn retain_text(&mut self, length: usize) -> Result<(), FormatError> {
        self.text_bytes = self
            .text_bytes
            .checked_add(length)
            .filter(|total| *total <= self.text_limit)
            .ok_or(FormatError::Limit {
                resource: "symbol text bytes",
                limit: self.text_limit,
            })?;
        Ok(())
    }

    fn push(&mut self, table: &mut SymbolTable, symbol: Symbol) -> Result<(), FormatError> {
        if table.entries.len() >= MAX_SYMBOLS {
            return Err(FormatError::Limit {
                resource: "symbols",
                limit: MAX_SYMBOLS,
            });
        }
        let relative = symbol
            .record
            .offset
            .get()
            .checked_sub(self.slice.offset.get())
            .ok_or_else(|| self.invalid("symbol record precedes selected slice", 0))?;
        if symbol.record.len == 0 {
            return Err(self.invalid("empty symbol record", relative));
        }
        self.range(relative, symbol.record.len)?;
        if let SymbolTarget::File(offset)
        | SymbolTarget::StateFile { offset, .. }
        | SymbolTarget::ArmFile(offset)
        | SymbolTarget::ThumbFile(offset) = symbol.target
        {
            let relative = offset
                .get()
                .checked_sub(self.slice.offset.get())
                .ok_or_else(|| self.invalid("symbol target precedes selected slice", 0))?;
            self.range(relative, 1)?;
        }
        self.retain_text(symbol.name.len())?;
        self.retain_text(symbol.detail.len())?;
        self.retain_text(symbol.library.as_ref().map_or(0, String::len))?;
        table.entries.push(symbol);
        Ok(())
    }

    fn note(&mut self, table: &mut SymbolTable, note: &str) -> Result<(), FormatError> {
        if table.notes.iter().any(|existing| existing == note) {
            return Ok(());
        }
        if table.notes.len() >= MAX_SYMBOL_NOTES {
            return Err(FormatError::Limit {
                resource: "symbol coverage notes",
                limit: MAX_SYMBOL_NOTES,
            });
        }
        self.retain_text(note.len())?;
        table.notes.push(note.to_owned());
        Ok(())
    }

    fn push_pe_import_descriptor(
        &mut self,
        table: &mut SymbolTable,
        descriptor: PeImportDescriptor,
    ) -> Result<(), FormatError> {
        if table.pe_import_descriptors.len() >= MAX_SYMBOLS {
            return Err(FormatError::Limit {
                resource: "PE DLL descriptors",
                limit: MAX_SYMBOLS,
            });
        }
        self.retain_text(descriptor.name.len())?;
        table.pe_import_descriptors.push(descriptor);
        Ok(())
    }
}

fn u16_at(bytes: &[u8], offset: usize, endian: Endian) -> u16 {
    let value = [bytes[offset], bytes[offset + 1]];
    match endian {
        Endian::Little => u16::from_le_bytes(value),
        Endian::Big => u16::from_be_bytes(value),
    }
}

fn u32_at(bytes: &[u8], offset: usize, endian: Endian) -> u32 {
    let value = [
        bytes[offset],
        bytes[offset + 1],
        bytes[offset + 2],
        bytes[offset + 3],
    ];
    match endian {
        Endian::Little => u32::from_le_bytes(value),
        Endian::Big => u32::from_be_bytes(value),
    }
}

fn u64_at(bytes: &[u8], offset: usize, endian: Endian) -> u64 {
    let mut value = [0; 8];
    value.copy_from_slice(&bytes[offset..offset + 8]);
    match endian {
        Endian::Little => u64::from_le_bytes(value),
        Endian::Big => u64::from_be_bytes(value),
    }
}
