//! Bounded executable metadata and address translation over logical document bytes.
//!
//! These independently written readers cover image headers and load mappings, not
//! a platform loader or full symbol/import/relocation interpretation. Failure
//! never changes the document; callers retain its raw-byte view.

use crate::file_text;
use std::{
    borrow::Cow,
    error, fmt,
    sync::atomic::{AtomicBool, Ordering},
};

use crate::{ByteSource, Document, Error, FileOffset};

pub use coff::CoffObject;
pub(crate) use coff::symbol_section as coff_symbol_section;
pub(crate) use dos::com_image;
pub use dos::{DosAddress, DosHeader, DosOverlay, DosStub};
pub use ne::{NeAddress, NeExport, NeHeader, NeSegment, NeSelfLoader};
pub use netware::{NetWareHeader, NetWareVersion};
pub(crate) use pe::Directory as PeDirectory;
pub use pe::{
    PeDirectoryRow, PeException, PeExceptionKind, PeResource, PeResourceId, PeSection, PeSymbolRows,
};

mod base_relocation;
mod coff;
pub mod compressed;
mod descriptor;
mod dos;
pub(crate) mod elf;
mod image_layout;
mod inspection;
pub(crate) mod linear;
mod machine;
pub(crate) mod macho;
pub use macho::field_values::cpu_name as macho_cpu_name;
mod mapping_conflicts;
mod ne;
mod netware;
mod open_alerts;
mod pe;
#[cfg(test)]
mod pe_directory_tests;
pub mod pe_edit;
#[cfg(test)]
mod pe_edit_tests;
mod te;

pub use image_layout::{FileLayout, FileRangeKind, ImageRange};
pub use linear::range::{
    DecodeLinearRange, DecodedLinearRange, LinearRangeBacking, LinearRangeOrigin, LinearRangePart,
    LinearRangeRef,
};

#[cfg(test)]
mod coff_tests;
#[cfg(test)]
mod descriptor_tests;
#[cfg(test)]
mod dos_tests;
#[cfg(test)]
mod elf_structure_tests;
#[cfg(test)]
mod linear_tests;
#[cfg(test)]
mod macho_tests;
#[cfg(test)]
mod ne_tests;
#[cfg(test)]
mod netware_tests;
#[cfg(test)]
mod open_alert_tests;
#[cfg(test)]
mod te_tests;
#[cfg(test)]
mod tests;

/// Default maximum bytes read by one inspection, independent of document length.
pub const MAX_FORMAT_READ_BYTES: usize = 1024 * 1024;
/// Cumulative format read budget when inspecting an ELF program table with
/// more than `MAX_FORMAT_ENTRIES` entries.
pub const MAX_ELF_PROGRAM_READ_BYTES: usize = 8 * 1024 * 1024;
/// Cumulative read budget for extended ELF header tables and their metadata.
/// Retained fields, regions, records, notes, and strings keep their own limits.
pub const MAX_ELF_STRUCTURE_READ_BYTES: usize = 16 * 1024 * 1024;
/// Default maximum table entries and maximum retained load regions.
pub const MAX_FORMAT_ENTRIES: usize = 4096;
/// Maximum architectures in a universal Mach-O container.
pub const MAX_FAT_SLICES: usize = 64;
/// Default maximum interpreted numeric fields retained by one inspection.
/// [`BinaryFormat::max_fields`] is the limit of one format.
pub const MAX_FORMAT_FIELDS: usize = 32768;
// Mach-O has one name per segment command and two per section descriptor.
const MAX_RAW_HEADER_FIELDS: usize = 3 * MAX_FORMAT_ENTRIES;
/// Maximum eagerly formatted metadata records across all tables in one image.
pub const MAX_FORMAT_RECORDS: usize = 4096;
/// Maximum explanatory notes retained by one inspection.
pub const MAX_FORMAT_NOTES: usize = 256;
/// Maximum bytes in each retained record name, detail, or inspection note.
pub const MAX_FORMAT_TEXT_BYTES: usize = 1024;

/// Byte order declared by the inspected image, independent of the host.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Endian {
    Little,
    Big,
}

impl fmt::Display for Endian {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Little => "little",
            Self::Big => "big",
        })
    }
}

macro_rules! address_type {
    ($name:ident, $doc:literal) => {
        #[doc = $doc]
        #[derive(Clone, Copy, Debug, Default, Eq, Hash, Ord, PartialEq, PartialOrd)]
        pub struct $name(u64);
        impl $name {
            #[must_use]
            pub const fn new(value: u64) -> Self {
                Self(value)
            }
            #[must_use]
            pub const fn get(self) -> u64 {
                self.0
            }
        }
    };
}

address_type!(
    VirtualAddress,
    "An image virtual address, not a raw-file offset."
);
address_type!(
    Rva,
    "An address relative to an image's explicitly declared base."
);
address_type!(
    SliceOffset,
    "An offset relative to the selected image/container slice."
);

/// A half-open range in the complete raw file, including a container's prefix.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct FileRange {
    pub offset: FileOffset,
    pub len: u64,
}

impl FileRange {
    #[must_use]
    pub fn contains(self, offset: FileOffset) -> bool {
        offset
            .get()
            .checked_sub(self.offset.get())
            .is_some_and(|value| value < self.len)
    }

    pub fn end(self) -> Result<FileOffset, AddressError> {
        self.offset
            .get()
            .checked_add(self.len)
            .map(FileOffset::new)
            .ok_or(AddressError::Overflow)
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum RelocatedValue {
    /// The logical source bytes encode a preferred address in the data order.
    Stored,
    Preferred(VirtualAddress),
    /// A NetWare fixup resolves to a backed byte in a file-only section.
    File(FileOffset),
    /// The loader writes a displacement to this preferred target.
    RelativePreferred(VirtualAddress),
    /// A local Mach-O fixup encodes the preferred target before pointer signing.
    AuthenticatedPreferred(VirtualAddress),
    /// A slot value depends on binding, a resolver, or an external loader cache.
    RuntimeDependent,
}

/// A pointer-sized relocation and its physical provenance.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) struct PointerRelocation {
    pub source: FileRange,
    pub record: FileRange,
    pub value: RelocatedValue,
}

/// The image's machine declaration, not a selected decoder or host CPU.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Machine {
    X86,
    X86_64,
    Arm,
    /// A format machine tag that explicitly requires Thumb/Thumb-2 instructions.
    Thumb,
    Aarch64,
    Other(u32),
}

impl fmt::Display for Machine {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::X86 => f.write_str("x86"),
            Self::X86_64 => f.write_str("x86-64"),
            Self::Arm => f.write_str("ARM"),
            Self::Thumb => f.write_str("ARM/Thumb"),
            Self::Aarch64 => f.write_str("AArch64"),
            Self::Other(value) => write!(f, "machine 0x{value:X}"),
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum BinaryFormat {
    Mz,
    Com,
    Ne,
    Le,
    Lx,
    Nlm,
    Dsk,
    Lan,
    Pe32,
    Pe64,
    Elf32,
    Elf64,
    MachO32,
    MachO64,
    Te32,
    Te64,
    /// The common TE header with a machine whose instruction width is unknown.
    TeUnknown,
    /// A COFF object file, by the width of the addresses of its machine.
    Coff32,
    Coff64,
}

impl BinaryFormat {
    /// Maximum interpreted numeric fields retained by one inspection.
    pub const fn max_fields(self) -> usize {
        match self {
            Self::Pe32 | Self::Pe64 | Self::Coff32 | Self::Coff64 => pe::MAX_FIELDS,
            Self::Elf32 | Self::Elf64 => elf::MAX_FIELDS,
            Self::MachO32 | Self::MachO64 => macho::MAX_FIELDS,
            _ => MAX_FORMAT_FIELDS,
        }
    }
}

impl fmt::Display for BinaryFormat {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Mz => "MZ",
            Self::Com => "COM",
            Self::Ne => "NE",
            Self::Le => "LE",
            Self::Lx => "LX",
            Self::Nlm => "NLM",
            Self::Dsk => "DSK",
            Self::Lan => "LAN",
            Self::Pe32 => "PE32",
            Self::Pe64 => "PE32+",
            Self::Elf32 => "ELF32",
            Self::Elf64 => "ELF64",
            Self::MachO32 => "Mach-O32",
            Self::MachO64 => "Mach-O64",
            Self::Te32 => "TE",
            Self::Te64 => "TE64",
            Self::TeUnknown => "TE (unknown machine width)",
            Self::Coff32 | Self::Coff64 => "COFF object",
        })
    }
}

/// One load mapping. Disk padding beyond `memory_size` remains raw/unmapped.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Region {
    pub name: String,
    pub file: FileRange,
    pub address: VirtualAddress,
    pub memory_size: u64,
    pub readable: bool,
    pub writable: bool,
    pub executable: bool,
    pub header: FileRange,
}

/// An interpreted numeric field linked to its exact backing bytes.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct HeaderField {
    pub name: String,
    pub value: u64,
    pub range: FileRange,
}

/// A checked file range occupied by a format's headers or header tables.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) struct DecodeHeaderRegion {
    pub(crate) range: FileRange,
    pub(crate) name: &'static str,
}

impl HeaderField {
    fn view(&self) -> HeaderFieldView<'_> {
        HeaderFieldView {
            name: &self.name,
            value: HeaderFieldValue::Number(self.value),
            range: self.range,
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
struct RawHeaderField {
    name: String,
    bytes: [u8; 16],
    range: FileRange,
}

impl RawHeaderField {
    fn view(&self) -> HeaderFieldView<'_> {
        HeaderFieldView {
            name: &self.name,
            value: HeaderFieldValue::Bytes(&self.bytes),
            range: self.range,
        }
    }
}

/// A browsable stored field and its complete physical backing span.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct HeaderFieldView<'a> {
    pub name: &'a str,
    pub value: HeaderFieldValue<'a>,
    pub range: FileRange,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum HeaderFieldValue<'a> {
    Number(u64),
    Bytes(&'a [u8]),
}

impl fmt::UpperHex for HeaderFieldValue<'_> {
    fn fmt(&self, out: &mut fmt::Formatter<'_>) -> fmt::Result {
        match *self {
            Self::Number(value) => fmt::UpperHex::fmt(&value, out),
            Self::Bytes(bytes) => {
                for byte in bytes {
                    write!(out, "{byte:02X}")?;
                }
                Ok(())
            }
        }
    }
}

/// ARM execution state explicitly supplied by entry-point metadata.
/// It does not change the format's declared machine or select a host backend.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum EntryMode {
    Arm,
    Thumb,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum StructureKind {
    Header,
    LoadCommand,
    Page,
    Name,
    Import,
    Segment,
    Section,
    Relocation,
    DataDirectory,
    /// Stored PE data-directory fields. Index 4 uses a file offset, other indices use RVAs.
    PeDirectory {
        index: usize,
        address: u64,
        size: u64,
        /// Checked GlobalPtr position when the directory declares no payload.
        point: Option<FileOffset>,
    },
    Resource,
    ResourceData,
    ResourceString {
        id: u16,
        language: u16,
    },
    Certificate,
    DebugDirectory,
    DebugData,
    DataInCode,
    ThreadLocal,
    TlsCallback,
    LoadConfiguration,
    Unwind,
    EntryPoint,
}

impl fmt::Display for StructureKind {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Header => "header",
            Self::LoadCommand => "load command",
            Self::Page => "page",
            Self::Name => "name",
            Self::Import => "import",
            Self::Section => "section",
            Self::Segment => "segment",
            Self::Relocation => "relocation",
            Self::DataDirectory | Self::PeDirectory { .. } => "data directory",
            Self::Resource => "resource",
            Self::ResourceData => "resource data",
            Self::ResourceString { .. } => "resource string",
            Self::Certificate => "certificate",
            Self::DebugDirectory => "debug directory",
            Self::DebugData => "debug data",
            Self::DataInCode => "data in code",
            Self::ThreadLocal => "TLS",
            Self::TlsCallback => "TLS callback",
            Self::LoadConfiguration => "load configuration",
            Self::Unwind => "unwind",
            Self::EntryPoint => "entry point",
        })
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum StructureStatus {
    Interpreted,
    Unsupported,
}

impl fmt::Display for StructureStatus {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Interpreted => "interpreted",
            Self::Unsupported => "unsupported",
        })
    }
}

/// A bounded metadata record with separate source and checked destination spans.
/// An unsupported interpretation never prevents following its raw record.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct StructureRecord {
    pub name: String,
    pub kind: StructureKind,
    pub record: FileRange,
    pub target: Option<FileRange>,
    pub status: StructureStatus,
    pub detail: String,
}

impl StructureRecord {
    /// A checked position for a record whose format declares an address only.
    #[must_use]
    pub const fn target_point(&self) -> Option<FileOffset> {
        match self.kind {
            StructureKind::PeDirectory { point, .. } => point,
            _ => None,
        }
    }
}

/// A selection is valid only for the logical generation and container member
/// that supplied its index. Frontends must not reuse it after edits or switching.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct StructureRef {
    pub generation: u64,
    pub slice: FileRange,
    pub selected_slice: Option<usize>,
    pub index: usize,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct FatSlice {
    pub index: usize,
    pub machine: Machine,
    pub cpu_type: u32,
    pub cpu_subtype: u32,
    pub file: FileRange,
    /// The member alignment in bytes, from the power of two in its record.
    pub alignment: u64,
}

/// On-disk signature declarations. These ranges do not establish validity.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ImageSignature {
    Pe {
        checksum: FileRange,
        directory: FileRange,
        certificates: Option<FileRange>,
    },
    MachO {
        command: FileRange,
        blob: Option<FileRange>,
        coverage: Option<FileRange>,
    },
}

pub use inspection::{FieldState, HeaderInspection, InspectedField};
pub use linear::{LinearExport, LinearForwarder, LinearImportModule, LinearObject};
pub use open_alerts::{OpenAlert, OpenAlertSubject};

/// Owned metadata for one document generation and one selected image.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Executable {
    pub generation: u64,
    pub format: BinaryFormat,
    pub machine: Machine,
    pub endian: Endian,
    pub bitness: u8,
    pub image_base: Option<VirtualAddress>,
    pub entry: Option<VirtualAddress>,
    pub entry_mode: Option<EntryMode>,
    entry_descriptor: Option<Result<VirtualAddress, &'static str>>,
    pub dos: Option<DosHeader>,
    pub dos_stub: Option<DosStub>,
    dos_overlays: Vec<DosOverlay>,
    dos_relocations: dos::Relocations,
    pub ne: Option<NeHeader>,
    ne_segments: Vec<NeSegment>,
    ne_fixup_sites: std::collections::BTreeMap<u16, Vec<ne::NeFixupSite>>,
    ne_modules: Vec<String>,
    ne_exports: Vec<NeExport>,
    pub netware: Option<NetWareHeader>,
    linear_objects: Vec<LinearObject>,
    linear_exports: Vec<LinearExport>,
    linear_export_names: std::collections::BTreeMap<FileOffset, usize>,
    ne_export_names: std::collections::BTreeMap<FileOffset, usize>,
    linear_import_modules: Vec<LinearImportModule>,
    linear_pages: linear::PageMap,
    linear_fixups: linear::FixupWrites,
    pub slice: FileRange,
    pub selected_slice: Option<usize>,
    pub slices: Vec<FatSlice>,
    fat_container: Option<macho::FatContainer>,
    pub regions: Vec<Region>,
    pub fields: Vec<HeaderField>,
    pub(crate) decode_headers: Vec<DecodeHeaderRegion>,
    raw_header_fields: Vec<RawHeaderField>,
    /// Eager rows. Use [`Self::structure_record`] to include paged records.
    pub records: Vec<StructureRecord>,
    pe_relocations: pe::Relocations,
    pub(crate) pointer_relocations: Vec<PointerRelocation>,
    pub(crate) pointer_relocations_incomplete: bool,
    base_relocations: base_relocation::BaseRelocations,
    pub notes: Vec<String>,
    pub signature: Option<ImageSignature>,
    pe_image_end: Option<VirtualAddress>,
    pe_sections: Vec<PeSection>,
    coff: Option<Box<CoffObject>>,
    pe_resources: Vec<PeResource>,
    pe_exceptions: Vec<PeException>,
    pe_file_metadata: Vec<FileRange>,
    pub(crate) debug_entries: Vec<DebugEntry>,
    file_inventory: image_layout::FileInventory,
    pub(crate) pe_imports: pe::ImportDirectories,
    pub(crate) pe_exports: pe::Directory,
    /// ARM ELF code uses little-endian instructions when a linked image declares BE8.
    pub(crate) arm_be8: bool,
    pub(crate) elf_dynamic: Option<elf::DynamicMetadata>,
    pub(crate) elf_programs: Vec<ElfProgram>,
    pub(crate) elf_sections: Vec<ElfSection>,
    pub(crate) elf_sectionless: bool,
    pub(crate) elf_section_facts: Option<elf::sections::SectionFacts>,
    pub(crate) elf_arm_sections: Option<elf::sections::ArmSections>,
    pub(crate) mach_o_dyld: macho::dyld::Metadata,
    pub(crate) macho_segments: Vec<MachOSegment>,
    pub(crate) macho_sections: Vec<MachOSection>,
    pub(crate) macho_code_data: Vec<FileRange>,
    pub(crate) macho_code_data_incomplete: bool,
    compressed_sections: Vec<compressed::CompressedSection>,
    logical_records: std::collections::BTreeMap<usize, compressed::LogicalLocation>,
    logical_targets: std::collections::BTreeMap<usize, compressed::LogicalLocation>,
    /// Tolerant reading of a header that strict parsing refused (UX register
    /// HDR-05). Such an image has no fields, regions or entry of its own.
    pub inspection: Option<Box<HeaderInspection>>,
    /// Why strict parsing refused the PE, NE, LE or LX header that `e_lfanew`
    /// names, when this DOS program stands in for it. F8 opens that header's
    /// window over its tolerant reading (UX register HDR-05).
    pub rejected_header: Option<String>,
}

/// One entry of a PE or TE debug directory.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) struct DebugEntry {
    pub kind: u64,
    /// The bytes that the entry refers to, when the file stores them.
    pub payload: Option<FileRange>,
}

impl DebugEntry {
    pub(crate) const CODE_VIEW: u64 = 2;
    /// The build is reproducible: a hash stands in place of every time stamp.
    pub(crate) const REPRODUCIBLE: u64 = 16;
}

/// One kept ELF program header, in table order, for the HIEW PrgTbl view.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ElfProgram {
    pub index: usize,
    pub kind: u32,
    pub flags: u32,
    pub offset: u64,
    pub address: u64,
    pub physical: u64,
    pub file_size: u64,
    pub memory_size: u64,
    pub alignment: u64,
    /// Index of the program header's structure record, for checked navigation.
    pub record: usize,
}

/// One kept ELF section header, in table order, for the HIEW SecTbl view.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ElfSection {
    pub index: usize,
    pub name: String,
    pub kind: u32,
    pub flags: u64,
    pub address: u64,
    pub offset: u64,
    pub size: u64,
    pub link: u32,
    pub info: u32,
    pub alignment: u64,
    /// Index of the section header's structure record. Inactive `SHT_NULL`
    /// entries after the first keep a table row but no record, so they do not
    /// consume the retained-record budget.
    pub record: Option<usize>,
}

/// One Mach-O segment command, in command order, for the HIEW SegTbl view.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct MachOSegment {
    pub name: String,
    pub address: u64,
    pub memory_size: u64,
    pub offset: u64,
    pub file_size: u64,
    pub max_protection: u32,
    pub protection: u32,
    pub flags: u32,
    pub sections: u32,
    /// Index of the load command's structure record.
    pub record: usize,
}

/// One Mach-O section header, in table order, for the HIEW SecTbl view.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct MachOSection {
    pub segment: String,
    pub name: String,
    pub address: u64,
    pub size: u64,
    pub offset: u32,
    pub alignment: u32,
    pub flags: u32,
    /// Index of the section header's structure record.
    pub record: usize,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum AddressError {
    Unmapped,
    ZeroFill,
    NoFileBytes,
    Ambiguous,
    Overflow,
    NoImageBase,
    NoCurrentSection,
    OutsideSection,
}

impl fmt::Display for AddressError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Unmapped => "address has no file-backed mapping",
            Self::ZeroFill => "address is zero-fill memory and has no file bytes",
            Self::NoFileBytes => "declared allocation has no file bytes",
            Self::Ambiguous => "address belongs to overlapping mappings",
            Self::Overflow => "address arithmetic overflow",
            Self::NoImageBase => "this format declares no RVA image base",
            Self::NoCurrentSection => "cursor is outside a backed PE section",
            Self::OutsideSection => "offset is outside the current PE section",
        })
    }
}

impl error::Error for AddressError {}

impl Executable {
    pub(crate) fn add_decode_header(
        &mut self,
        name: &'static str,
        range: Result<FileRange, FormatError>,
    ) {
        if let Ok(range) = range
            && range.len != 0
        {
            self.decode_headers.push(DecodeHeaderRegion { range, name });
        }
    }

    /// Whether this is an ELF program that can load at any address. The ELF
    /// type of such a file is that of a shared library.
    pub(crate) fn is_elf_program(&self) -> bool {
        self.elf_dynamic
            .as_ref()
            .is_some_and(elf::DynamicMetadata::is_program)
    }

    /// The value of a header field, read strictly or by a tolerant reading
    /// that found it valid.
    pub(crate) fn header_value(&self, name: &str) -> Option<u64> {
        match self.inspection.as_deref() {
            Some(inspection) => inspection.valid(name),
            None => self
                .fields
                .iter()
                .find(|field| field.name == name)
                .map(|field| field.value),
        }
    }

    /// A reader of this image with a budget of its own, for details that the
    /// inspection does not keep.
    fn detail_reader<'a, S: ByteSource>(
        &self,
        document: &'a mut Document<S>,
    ) -> Result<Reader<'a, S>, FormatError> {
        if self.generation != document.generation() {
            return Err(FormatError::Unsupported("stale executable metadata"));
        }
        Ok(Reader {
            document,
            slice: self.slice,
            read_bytes: 0,
            canceled: None,
        })
    }

    /// Checked universal directory in complete-file coordinates.
    ///
    /// Patch review uses the persisted directory rather than the current
    /// selected member so changes to member descriptors cannot hide their
    /// signature consequences.
    pub(crate) fn universal_directory(&self) -> Option<FileRange> {
        self.fat_container.map(|container| container.directory)
    }

    pub fn header_field_count(&self) -> usize {
        self.fields.len() + self.raw_header_fields.len()
    }

    /// Keep numeric field ordering stable and append independently bounded raw fields.
    pub fn header_fields(&self) -> impl Iterator<Item = HeaderFieldView<'_>> {
        self.fields
            .iter()
            .map(HeaderField::view)
            .chain(self.raw_header_fields.iter().map(RawHeaderField::view))
    }

    /// Fetch one row by its index in the shared field list.
    pub fn header_field(&self, index: usize) -> Option<HeaderFieldView<'_>> {
        match index.checked_sub(self.fields.len()) {
            Some(raw) => self.raw_header_fields.get(raw).map(RawHeaderField::view),
            None => self.fields.get(index).map(HeaderField::view),
        }
    }

    pub fn dos_overlays(&self) -> &[DosOverlay] {
        &self.dos_overlays
    }

    pub fn dos_overlay_fields(&self, index: usize) -> Option<&[HeaderField]> {
        let overlay = self.dos_overlays.get(index)?;
        self.fields.get(overlay.fields.clone())
    }

    /// Whether this is HIEW's MZ reading of a file without an executable
    /// header, from [`raw_dos_header`]: a stub and its fields, nothing else.
    #[must_use]
    pub fn is_raw_dos_header(&self) -> bool {
        // A parsed MZ image always has its DOS header.
        self.format == BinaryFormat::Mz && self.dos.is_none()
    }

    /// Start an image without inferred mappings, records, or loader metadata.
    pub fn new(
        generation: u64,
        format: BinaryFormat,
        machine: Machine,
        endian: Endian,
        bitness: u8,
        slice: FileRange,
    ) -> Self {
        Self {
            generation,
            format,
            machine,
            endian,
            bitness,
            image_base: None,
            entry: None,
            entry_mode: None,
            entry_descriptor: None,
            dos: None,
            dos_stub: None,
            dos_overlays: Vec::new(),
            dos_relocations: dos::Relocations::default(),
            ne: None,
            ne_segments: Vec::new(),
            ne_fixup_sites: std::collections::BTreeMap::new(),
            ne_modules: Vec::new(),
            ne_exports: Vec::new(),
            netware: None,
            linear_objects: Vec::new(),
            linear_exports: Vec::new(),
            linear_export_names: std::collections::BTreeMap::new(),
            ne_export_names: std::collections::BTreeMap::new(),
            linear_import_modules: Vec::new(),
            linear_pages: linear::PageMap::default(),
            linear_fixups: linear::FixupWrites::default(),
            slice,
            selected_slice: None,
            slices: Vec::new(),
            fat_container: None,
            regions: Vec::new(),
            fields: Vec::new(),
            raw_header_fields: Vec::new(),
            records: Vec::new(),
            pe_relocations: pe::Relocations::default(),
            pointer_relocations: Vec::new(),
            pointer_relocations_incomplete: false,
            base_relocations: base_relocation::BaseRelocations::default(),
            notes: Vec::new(),
            signature: None,
            pe_image_end: None,
            pe_sections: Vec::new(),
            coff: None,
            pe_resources: Vec::new(),
            pe_exceptions: Vec::new(),
            pe_file_metadata: Vec::new(),
            debug_entries: Vec::new(),
            file_inventory: image_layout::FileInventory::default(),
            pe_imports: pe::ImportDirectories::default(),
            pe_exports: pe::Directory::default(),
            arm_be8: false,
            elf_dynamic: None,
            elf_programs: Vec::new(),
            elf_sections: Vec::new(),
            elf_sectionless: false,
            elf_section_facts: None,
            elf_arm_sections: None,
            mach_o_dyld: macho::dyld::Metadata::default(),
            macho_segments: Vec::new(),
            macho_sections: Vec::new(),
            macho_code_data: Vec::new(),
            decode_headers: Vec::new(),
            macho_code_data_incomplete: false,
            compressed_sections: Vec::new(),
            logical_records: std::collections::BTreeMap::new(),
            logical_targets: std::collections::BTreeMap::new(),
            inspection: None,
            rejected_header: None,
        }
    }

    /// On-disk descriptors in the same order as the checked NE regions.
    pub fn ne_segments(&self) -> &[NeSegment] {
        &self.ne_segments
    }

    /// Referenced module names in the order of validated NE table entries.
    pub fn ne_modules(&self) -> &[String] {
        &self.ne_modules
    }

    /// Named NE entries with separately validated source records and optional targets.
    pub fn ne_exports(&self) -> &[NeExport] {
        &self.ne_exports
    }

    /// Object-table order in a checked LE or LX image.
    pub fn linear_objects(&self) -> &[LinearObject] {
        &self.linear_objects
    }

    /// Legacy LE/LX export-list rows in ordinal order.
    pub fn linear_exports(&self) -> &[LinearExport] {
        &self.linear_exports
    }

    /// Preferred name for a stored LE/LX entry at a uniquely mapped offset.
    pub fn linear_export_name_at(&self, offset: FileOffset) -> Option<&str> {
        let &index = self.linear_export_names.get(&offset)?;
        self.unique_file_to_va(offset).ok()?;
        Some(self.linear_exports[index].name.as_str())
    }

    /// The first resident NE name whose entry starts at `offset` (NE-02).
    pub fn ne_export_name_at(&self, offset: FileOffset) -> Option<&str> {
        let &index = self.ne_export_names.get(&offset)?;
        self.unique_file_to_va(offset).ok()?;
        Some(self.ne_exports[index].name.as_str())
    }

    /// Referenced LE/LX module names in import-table order.
    pub fn linear_import_modules(&self) -> &[LinearImportModule] {
        &self.linear_import_modules
    }

    pub fn compressed_sections(&self) -> &[compressed::CompressedSection] {
        &self.compressed_sections
    }

    pub fn compressed_section_ref(&self, index: usize) -> Option<compressed::CompressedSectionRef> {
        self.compressed_sections
            .iter()
            .any(|section| section.index == index)
            .then_some(compressed::CompressedSectionRef {
                generation: self.generation,
                slice: self.slice,
                index,
            })
    }

    pub fn logical_record(&self, index: usize) -> Option<compressed::LogicalLocation> {
        self.logical_records.get(&index).copied()
    }

    pub fn logical_target(&self, index: usize) -> Option<compressed::LogicalLocation> {
        self.logical_targets.get(&index).copied()
    }

    fn preferred_logical_location(
        &self,
        index: usize,
        source: bool,
    ) -> Option<compressed::LogicalLocation> {
        if source {
            self.logical_record(index)
                .or_else(|| self.logical_target(index))
        } else {
            self.logical_target(index)
                .or_else(|| self.logical_record(index))
        }
    }

    pub fn linear_range_at_record(&self, index: usize, source: bool) -> Option<LinearRangeRef> {
        LinearRangeRef::from_location(self, self.preferred_logical_location(index, source)?)
    }

    pub fn compressed_at_record(
        &self,
        index: usize,
        source: bool,
    ) -> Option<(compressed::CompressedSectionRef, compressed::LogicalOffset)> {
        if let Some(location) = self.preferred_logical_location(index, source) {
            let end = location.offset.get().checked_add(location.len)?;
            if !self
                .compressed_sections
                .iter()
                .any(|page| page.index == location.section && end <= page.decoded_len)
            {
                return None;
            }
            return Some((
                self.compressed_section_ref(location.section)?,
                location.offset,
            ));
        }
        let record = self.records.get(index)?.record;
        let section = self.compressed_sections.iter().find(|section| {
            record == section.compression_header
                || (!section.encoding.is_linear_page() && record == section.section_header)
        })?;
        Some((
            self.compressed_section_ref(section.index)?,
            compressed::LogicalOffset::new(0),
        ))
    }

    /// Number of navigable rows, including records formatted only on demand.
    #[must_use]
    pub fn structure_count(&self) -> usize {
        self.records.len() + self.dos_relocations.extra_len() + self.pe_relocations.extra_len()
    }

    /// Resolve a row by its stable list index without formatting earlier pages.
    #[must_use]
    pub fn structure_record(&self, index: usize) -> Option<Cow<'_, StructureRecord>> {
        if let Some(record) = self.records.get(index) {
            return Some(Cow::Borrowed(record));
        }
        if let Some(dos) = self.dos {
            self.dos_relocations.extra_record(index, dos.load)
        } else {
            self.pe_relocations.extra_record(index)
        }
        .map(Cow::Owned)
    }

    /// Begin a structure page without visiting or allocating earlier rows.
    pub fn structure_rows_from(
        &self,
        start: usize,
    ) -> impl Iterator<Item = (usize, Cow<'_, StructureRecord>)> {
        (start..self.structure_count())
            .filter_map(|index| Some((index, self.structure_record(index)?)))
    }

    #[must_use]
    pub fn structure_ref(&self, index: usize) -> Option<StructureRef> {
        if index >= self.structure_count() {
            return None;
        }
        Some(StructureRef {
            generation: self.generation,
            slice: self.slice,
            selected_slice: self.selected_slice,
            index,
        })
    }

    /// Query the file-offset indexes without formatting any table rows.
    pub(crate) fn relocation_writes(
        &self,
        span: FileRange,
    ) -> impl Iterator<Item = (FileRange, usize, &'static str)> {
        let dos = self
            .dos_relocations
            .writes(span)
            .map(|(offset, index)| (FileRange { offset, len: 2 }, index, "DOS segment"));
        dos.chain(self.pe_relocations.writes(span))
    }

    /// Checked DOS and PE relocation records whose writes intersect these file bytes.
    pub(crate) fn relocation_writes_overlapping(
        &self,
        span: FileRange,
    ) -> impl Iterator<Item = (usize, &'static str, Cow<'_, StructureRecord>)> {
        // Present matches in table order even if the loader writes earlier bytes last.
        let mut matches: Vec<_> = self
            .relocation_writes(span)
            .map(|(_, index, kind)| (index, kind))
            .collect();
        matches.sort_unstable_by_key(|&(index, _)| index);
        matches
            .into_iter()
            .filter_map(|(index, kind)| Some((index, kind, self.structure_record(index)?)))
    }

    /// Resolve an explicitly requested PE section-relative offset.
    pub(crate) fn pe_local_offset(
        &self,
        cursor: FileOffset,
        value: u64,
    ) -> Result<Option<FileOffset>, AddressError> {
        if matches!(self.format, BinaryFormat::Pe32 | BinaryFormat::Pe64) {
            pe::local_offset(self, cursor, value)
        } else {
            Ok(None)
        }
    }

    /// Resolve the VA shown by a file viewer. PE includes checked raw section
    /// padding in this coordinate system. Loader metadata uses `file_to_va`.
    pub fn file_view_va(&self, offset: FileOffset) -> Result<VirtualAddress, AddressError> {
        self.checked_file_to_va(offset, |region| self.file_view_size(region))
    }

    /// Resolve a displayed VA to its uniquely backed file offset.
    pub fn file_view_offset(&self, address: VirtualAddress) -> Result<FileOffset, AddressError> {
        let offset = self.va_to_file_with(address, |region| self.file_view_size(region))?;
        if self.file_to_va_with(offset, |region| self.file_view_size(region))? != address {
            return Err(AddressError::Ambiguous);
        }
        Ok(offset)
    }

    /// The address that a view with file offsets shows as `offset`.
    pub(crate) fn file_view_address(
        &self,
        offset: FileOffset,
    ) -> Result<VirtualAddress, AddressError> {
        self.file_to_va_with(offset, |region| self.file_view_size(region))
    }

    pub(crate) fn file_view_offset_or_rva(&self, value: u64) -> Result<FileOffset, AddressError> {
        let is_rva = self
            .pe_image_end
            .zip(self.image_base)
            .is_some_and(|(end, base)| value < end.get().saturating_sub(base.get()));
        match self.file_view_offset(VirtualAddress::new(value)) {
            Err(AddressError::Unmapped) if is_rva => self
                .rva_to_va(Rva::new(value))
                .and_then(|address| self.file_view_offset(address)),
            result => result,
        }
    }

    fn file_view_size(&self, region: &Region) -> u64 {
        let Some(end) = self.pe_image_end else {
            return region.memory_size;
        };
        let available = end.get().saturating_sub(region.address.get());
        region.memory_size.max(region.file.len.min(available))
    }

    pub fn file_to_va(&self, offset: FileOffset) -> Result<VirtualAddress, AddressError> {
        self.file_to_va_with(offset, |region| region.memory_size)
    }

    /// A typed instruction address must lead back to the same file byte.
    pub(crate) fn unique_file_to_va(
        &self,
        offset: FileOffset,
    ) -> Result<VirtualAddress, AddressError> {
        self.checked_file_to_va(offset, |region| region.memory_size)
    }

    fn checked_file_to_va(
        &self,
        offset: FileOffset,
        extent: impl Fn(&Region) -> u64,
    ) -> Result<VirtualAddress, AddressError> {
        let address = self.file_to_va_with(offset, &extent)?;
        if self.va_to_file_with(address, extent)? != offset {
            return Err(AddressError::Ambiguous);
        }
        Ok(address)
    }

    fn file_to_va_with(
        &self,
        offset: FileOffset,
        extent: impl Fn(&Region) -> u64,
    ) -> Result<VirtualAddress, AddressError> {
        let mut result = None;
        for region in &self.regions {
            if !region.file.contains(offset) {
                continue;
            }
            let delta = offset.get() - region.file.offset.get();
            if delta >= extent(region) {
                continue;
            }
            let address = region
                .address
                .get()
                .checked_add(delta)
                .ok_or(AddressError::Overflow)?;
            if result.replace(VirtualAddress::new(address)).is_some() {
                return Err(AddressError::Ambiguous);
            }
        }
        result.ok_or(AddressError::Unmapped)
    }

    pub fn va_to_file(&self, address: VirtualAddress) -> Result<FileOffset, AddressError> {
        self.va_to_file_with(address, |region| region.memory_size)
    }

    /// A typed destination must identify one backing byte in both directions.
    pub(crate) fn unique_va_to_file(
        &self,
        address: VirtualAddress,
    ) -> Result<FileOffset, AddressError> {
        let offset = self.va_to_file(address)?;
        if self.file_to_va(offset)? != address {
            return Err(AddressError::Ambiguous);
        }
        Ok(offset)
    }

    fn va_to_file_with(
        &self,
        address: VirtualAddress,
        extent: impl Fn(&Region) -> u64,
    ) -> Result<FileOffset, AddressError> {
        let mut result = None;
        for region in &self.regions {
            let Some(delta) = address.get().checked_sub(region.address.get()) else {
                continue;
            };
            if delta >= extent(region) {
                continue;
            }
            let mapped = if delta >= region.file.len {
                Err(AddressError::ZeroFill)
            } else {
                region
                    .file
                    .offset
                    .get()
                    .checked_add(delta)
                    .map(FileOffset::new)
                    .ok_or(AddressError::Overflow)
            };
            if result.replace(mapped).is_some() {
                return Err(AddressError::Ambiguous);
            }
        }
        result.unwrap_or(Err(AddressError::Unmapped))
    }

    pub fn rva_to_va(&self, rva: Rva) -> Result<VirtualAddress, AddressError> {
        self.image_base
            .ok_or(AddressError::NoImageBase)?
            .get()
            .checked_add(rva.get())
            .map(VirtualAddress::new)
            .ok_or(AddressError::Overflow)
    }

    pub fn va_to_rva(&self, address: VirtualAddress) -> Result<Rva, AddressError> {
        address
            .get()
            .checked_sub(self.image_base.ok_or(AddressError::NoImageBase)?.get())
            .map(Rva::new)
            .ok_or(AddressError::Unmapped)
    }

    pub fn slice_to_file(&self, offset: SliceOffset) -> Result<FileOffset, AddressError> {
        if offset.get() >= self.slice.len {
            return Err(AddressError::Unmapped);
        }
        self.slice
            .offset
            .get()
            .checked_add(offset.get())
            .map(FileOffset::new)
            .ok_or(AddressError::Overflow)
    }

    pub fn file_to_slice(&self, offset: FileOffset) -> Result<SliceOffset, AddressError> {
        if !self.slice.contains(offset) {
            return Err(AddressError::Unmapped);
        }
        Ok(SliceOffset::new(offset.get() - self.slice.offset.get()))
    }
}

/// An inspection failure never changes logical document bytes or edit state.
#[derive(Debug)]
pub enum FormatError {
    Document(Error),
    Invalid {
        message: &'static str,
        offset: FileOffset,
    },
    InvalidValue {
        field: &'static str,
        stored: u64,
        expected: u64,
        offset: FileOffset,
    },
    Unsupported(&'static str),
    Limit {
        resource: &'static str,
        limit: usize,
    },
    InvalidSlice {
        requested: usize,
        count: usize,
    },
}

impl fmt::Display for FormatError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Document(error) => write!(f, "format inspection: {error}"),
            Self::Invalid { message, offset } => {
                write!(f, "{message} at file offset 0x{:X}", offset.get())
            }
            Self::InvalidValue {
                field,
                stored,
                expected,
                offset,
            } => {
                write!(
                    f,
                    "{field} is {stored}, expected {expected} at file offset 0x{:X}",
                    offset.get()
                )
            }
            Self::Unsupported(feature) => {
                write!(f, "format inspection does not yet support {feature}")
            }
            Self::Limit { resource, limit } => write!(f, "format {resource} exceeds limit {limit}"),
            Self::InvalidSlice { requested, count } => {
                write!(f, "slice {requested} is unavailable ({count} slices)")
            }
        }
    }
}

impl error::Error for FormatError {
    fn source(&self) -> Option<&(dyn error::Error + 'static)> {
        match self {
            Self::Document(error) => Some(error),
            _ => None,
        }
    }
}

impl From<Error> for FormatError {
    fn from(error: Error) -> Self {
        Self::Document(error)
    }
}

/// Inspect headers and mappings without reading the complete file.
///
/// `None` means unrecognized raw data. Recognized malformed/unsupported data
/// returns an error so the caller can explain the raw-view fallback. Universal
/// Mach-O defaults to the first table entry, never the host architecture; the
/// selected index and all validated slice descriptors remain visible.
pub fn inspect<S: ByteSource>(
    document: &mut Document<S>,
    slice: Option<usize>,
) -> Result<Option<Executable>, FormatError> {
    inspect_with_cancel(document, slice, None)
}

/// Read the first 40h bytes as HIEW 8.63 does for its MZ window on a file
/// without an executable header (UX register FK-19). The result is never the
/// document's executable; see [`Executable::is_raw_dos_header`].
pub fn raw_dos_header<S: ByteSource>(
    document: &mut Document<S>,
) -> Result<Executable, FormatError> {
    let generation = document.generation();
    let len = document.len();
    let mut reader = Reader {
        document,
        slice: FileRange {
            offset: FileOffset::new(0),
            len,
        },
        read_bytes: 0,
        canceled: None,
    };
    dos::raw_header(&mut reader, generation)
}

/// Read the stored header of a recognized format that strict parsing
/// refused with `problem`, for F8 (UX register HDR-05). `None` when the file
/// has no format with a tolerant reading. The result is never the document's
/// executable: it has no regions, fields or entry address.
pub fn inspect_header<S: ByteSource>(
    document: &mut Document<S>,
    problem: &str,
) -> Result<Option<Executable>, FormatError> {
    inspect_header_member(document, problem, None)
}

/// [`inspect_header`] that reads member `slice` of a universal Mach-O
/// file. Other files have no members, and `Some` gives `None`.
pub fn inspect_header_member<S: ByteSource>(
    document: &mut Document<S>,
    problem: &str,
    slice: Option<usize>,
) -> Result<Option<Executable>, FormatError> {
    let generation = document.generation();
    let len = document.len();
    let mut reader = Reader {
        document,
        slice: FileRange {
            offset: FileOffset::new(0),
            len,
        },
        read_bytes: 0,
        canceled: None,
    };
    let magic = reader.magic()?;
    if macho::is_fat(magic) && !macho::is_java_class(&mut reader)? {
        return macho::inspect_fat(&mut reader, generation, slice, problem);
    }
    if slice.is_some() {
        return Ok(None);
    }
    if magic.starts_with(b"VZ") {
        return te::inspect(&mut reader, generation, problem).map(Some);
    }
    if magic.starts_with(b"\x7fELF") {
        return elf::inspect(&mut reader, generation, problem).map(Some);
    }
    if magic == *b"NetW" && netware::has_signature(&mut reader)? {
        return netware::inspect(&mut reader, generation, problem).map(Some);
    }
    if macho::is_thin(magic) {
        return macho::inspect(&mut reader, generation, magic, problem).map(Some);
    }
    if (magic.starts_with(b"MZ") || magic.starts_with(b"ZM"))
        && let Some(pe) = pe::signature_offset(&mut reader)?
    {
        return pe::inspect(&mut reader, generation, pe, problem).map(Some);
    }
    if !(magic.starts_with(b"MZ") || magic.starts_with(b"ZM")) {
        return Ok(None);
    }
    match dos::segmented_header(&mut reader)? {
        Some((offset, signature)) => match &signature {
            b"NE" => ne::inspect(&mut reader, generation, offset, problem),
            b"LE" => linear::inspect(&mut reader, generation, offset, linear::Layout::Le, problem),
            _ => linear::inspect(&mut reader, generation, offset, linear::Layout::Lx, problem),
        }
        .map(Some),
        None => dos::inspect(&mut reader, generation, problem).map(Some),
    }
}

/// The alerts that HIEW 8.63 shows, one after another, while it opens the
/// file and before its first screen (UX register HDR-08 and the open alerts
/// after it).
pub fn open_alerts<S: ByteSource>(
    document: &mut Document<S>,
) -> Result<Vec<OpenAlert>, FormatError> {
    let len = document.len();
    let mut reader = Reader {
        document,
        slice: FileRange {
            offset: FileOffset::new(0),
            len,
        },
        read_bytes: 0,
        canceled: None,
    };
    open_alerts::alerts(&mut reader)
}

/// HIEW 8.63's alert when Enter picks member `index` in the member table of
/// a universal Mach-O, if it shows one (UX register MACHO-04 and MACHO-05).
pub fn universal_member_alert<S: ByteSource>(
    document: &mut Document<S>,
    index: usize,
) -> Result<Option<OpenAlert>, FormatError> {
    let len = document.len();
    let mut reader = Reader {
        document,
        slice: FileRange {
            offset: FileOffset::new(0),
            len,
        },
        read_bytes: 0,
        canceled: None,
    };
    open_alerts::member_alert(&mut reader, index as u64)
}

pub(crate) fn inspect_cancellable<S: ByteSource>(
    document: &mut Document<S>,
    slice: Option<usize>,
    canceled: &AtomicBool,
) -> Result<Option<Executable>, FormatError> {
    inspect_with_cancel(document, slice, Some(canceled))
}

fn inspect_with_cancel<S: ByteSource>(
    document: &mut Document<S>,
    slice: Option<usize>,
    canceled: Option<&AtomicBool>,
) -> Result<Option<Executable>, FormatError> {
    let generation = document.generation();
    let len = document.len();
    let mut reader = Reader {
        document,
        slice: FileRange {
            offset: FileOffset::new(0),
            len,
        },
        read_bytes: 0,
        canceled,
    };
    let magic = reader.magic()?;
    if macho::is_fat(magic) && !macho::is_java_class(&mut reader)? {
        return macho::parse_fat(&mut reader, slice, generation).map(Some);
    }
    if let Some(requested) = slice {
        return Err(FormatError::InvalidSlice {
            requested,
            count: 0,
        });
    }
    let mut image = parse_image(&mut reader, magic, generation)?;
    if let Some(image) = &mut image {
        base_relocation::finish_relocations(image);
        image.pointer_relocations_incomplete |=
            finalize_pointer_relocations(&mut image.pointer_relocations);
        descriptor::read_entry_descriptor(&mut reader, image)?;
    }
    Ok(image)
}

pub(crate) fn finalize_pointer_relocations(relocations: &mut Vec<PointerRelocation>) -> bool {
    relocations.sort_unstable_by_key(|r| (r.source.offset, r.source.len, r.record.offset));
    relocations.dedup();
    // Discard all candidates in an overlapping group. Applying multiple
    // relocations to the same bytes does not describe one stored pointer.
    let end_of = |r: &PointerRelocation| r.source.offset.get().saturating_add(r.source.len);
    let mut next = 0;
    let mut retained = 0;
    let mut incomplete = false;
    while next < relocations.len() {
        let start = next;
        let mut end = end_of(&relocations[next]);
        next += 1;
        while next < relocations.len() && relocations[next].source.offset.get() < end {
            end = end.max(end_of(&relocations[next]));
            next += 1;
        }
        let candidates = &relocations[start..next];
        if let Some(first) = candidates
            .iter()
            .find(|r| r.value != RelocatedValue::RuntimeDependent)
        {
            if candidates.len() == 1 {
                relocations[retained] = *first;
                retained += 1;
            } else {
                incomplete = true;
            }
        }
    }
    relocations.truncate(retained);
    incomplete
}

fn parse_image<S: ByteSource>(
    reader: &mut Reader<'_, S>,
    magic: [u8; 4],
    generation: u64,
) -> Result<Option<Executable>, FormatError> {
    if magic.starts_with(b"MZ") || magic.starts_with(b"ZM") {
        dos::parse(reader, generation).map(Some)
    } else if magic.starts_with(b"VZ") {
        te::parse(reader, generation).map(Some)
    } else if magic == *b"NetW" && netware::has_signature(reader)? {
        netware::parse(reader, generation).map(Some)
    } else if magic == *b"\x7fELF" {
        elf::parse(reader, generation).map(Some)
    } else if macho::is_thin(magic) {
        macho::parse(reader, magic, generation).map(Some)
    } else {
        coff::parse(reader, generation)
    }
}

struct Reader<'a, S: ByteSource> {
    document: &'a mut Document<S>,
    slice: FileRange,
    read_bytes: usize,
    canceled: Option<&'a AtomicBool>,
}

impl<S: ByteSource> Reader<'_, S> {
    fn check_canceled(&self) -> Result<(), FormatError> {
        if self
            .canceled
            .is_some_and(|canceled| canceled.load(Ordering::Acquire))
        {
            Err(FormatError::Document(Error::Canceled("format inspection")))
        } else {
            Ok(())
        }
    }

    fn magic(&mut self) -> Result<[u8; 4], FormatError> {
        self.check_canceled()?;
        if self.slice.len >= 4 {
            return self.read::<4>(0);
        }
        let mut bytes = [0; 4];
        let count = self.slice.len.min(4) as usize;
        self.read_bytes = self
            .read_bytes
            .checked_add(count)
            .filter(|value| *value <= MAX_FORMAT_READ_BYTES)
            .ok_or(FormatError::Limit {
                resource: "read bytes",
                limit: MAX_FORMAT_READ_BYTES,
            })?;
        self.document
            .read_at(self.slice.offset, &mut bytes[..count])?;
        self.check_canceled()?;
        Ok(bytes)
    }

    fn invalid(&self, message: &'static str, offset: u64) -> FormatError {
        FormatError::Invalid {
            message,
            offset: FileOffset::new(self.slice.offset.get().saturating_add(offset)),
        }
    }

    fn range(&self, offset: u64, len: u64) -> Result<FileRange, FormatError> {
        if offset > self.slice.len || len > self.slice.len - offset {
            return Err(self.invalid("truncated or out-of-range structure", offset));
        }
        let absolute = self
            .slice
            .offset
            .get()
            .checked_add(offset)
            .ok_or_else(|| self.invalid("file offset overflow", offset))?;
        Ok(FileRange {
            offset: FileOffset::new(absolute),
            len,
        })
    }

    /// The `len` bytes at `offset` that the slice stores, in order; `None`
    /// for each byte past its end. Only stored bytes are read.
    fn stored(&mut self, offset: u64, len: usize) -> Result<Vec<Option<u8>>, FormatError> {
        let available = self.slice.len.saturating_sub(offset);
        let count = usize::try_from(available).map_or(len, |available| available.min(len));
        let mut bytes = vec![0; count];
        if count > 0 {
            self.read_into(offset, &mut bytes)?;
        }
        let mut out: Vec<Option<u8>> = bytes.into_iter().map(Some).collect();
        out.resize(len, None);
        Ok(out)
    }

    fn read<const N: usize>(&mut self, offset: u64) -> Result<[u8; N], FormatError> {
        let mut out = [0; N];
        self.read_into(offset, &mut out)?;
        Ok(out)
    }

    fn read_into(&mut self, offset: u64, out: &mut [u8]) -> Result<(), FormatError> {
        self.read_into_with_limit(offset, out, MAX_FORMAT_READ_BYTES)
    }

    fn read_into_with_limit(
        &mut self,
        offset: u64,
        out: &mut [u8],
        limit: usize,
    ) -> Result<(), FormatError> {
        self.check_canceled()?;
        let range = self.range(offset, out.len() as u64)?;
        self.read_bytes = self
            .read_bytes
            .checked_add(out.len())
            .filter(|count| *count <= limit)
            .ok_or(FormatError::Limit {
                resource: "read bytes",
                limit,
            })?;
        if self.document.read_at(range.offset, out)? != out.len() {
            return Err(self.invalid("short structure read", offset));
        }
        self.check_canceled()?;
        Ok(())
    }

    fn table(&self, offset: u64, count: usize, size: u64) -> Result<(), FormatError> {
        if count > MAX_FORMAT_ENTRIES {
            return Err(FormatError::Limit {
                resource: "table entries",
                limit: MAX_FORMAT_ENTRIES,
            });
        }
        let len = (count as u64)
            .checked_mul(size)
            .ok_or_else(|| self.invalid("table length overflow", offset))?;
        self.range(offset, len)?;
        Ok(())
    }

    fn field(
        &self,
        image: &mut Executable,
        name: impl Into<String>,
        value: u64,
        offset: u64,
        len: u64,
    ) -> Result<(), FormatError> {
        let limit = image.format.max_fields();
        if image.fields.len() >= limit {
            return Err(FormatError::Limit {
                resource: "header fields",
                limit,
            });
        }
        image.fields.push(HeaderField {
            name: name.into(),
            value,
            range: self.range(offset, len)?,
        });
        Ok(())
    }

    fn raw_header_field(
        &self,
        image: &mut Executable,
        name: String,
        bytes: [u8; 16],
        offset: u64,
    ) -> Result<(), FormatError> {
        if image.raw_header_fields.len() >= MAX_RAW_HEADER_FIELDS {
            return Err(FormatError::Limit {
                resource: "raw header fields",
                limit: MAX_RAW_HEADER_FIELDS,
            });
        }
        image.raw_header_fields.push(RawHeaderField {
            name,
            bytes,
            range: self.range(offset, bytes.len() as u64)?,
        });
        Ok(())
    }

    fn region(&self, image: &mut Executable, region: Region) -> Result<(), FormatError> {
        if image.regions.len() >= MAX_FORMAT_ENTRIES {
            return Err(FormatError::Limit {
                resource: "load regions",
                limit: MAX_FORMAT_ENTRIES,
            });
        }
        region
            .address
            .get()
            .checked_add(region.memory_size)
            .ok_or_else(|| {
                self.invalid(
                    "virtual range overflow",
                    region
                        .header
                        .offset
                        .get()
                        .saturating_sub(self.slice.offset.get()),
                )
            })?;
        image.regions.push(region);
        Ok(())
    }

    fn record(&self, image: &mut Executable, record: StructureRecord) -> Result<(), FormatError> {
        if image.records.len() >= MAX_FORMAT_RECORDS {
            return Err(FormatError::Limit {
                resource: "structure records",
                limit: MAX_FORMAT_RECORDS,
            });
        }
        for text in [&record.name, &record.detail] {
            self.check_text(text)?;
        }
        for range in [Some(record.record), record.target].into_iter().flatten() {
            let offset = range
                .offset
                .get()
                .checked_sub(self.slice.offset.get())
                .ok_or_else(|| self.invalid("structure span precedes selected image", 0))?;
            self.range(offset, range.len)?;
        }
        image.records.push(record);
        Ok(())
    }

    fn check_text(&self, text: &str) -> Result<(), FormatError> {
        if text.len() > MAX_FORMAT_TEXT_BYTES {
            return Err(FormatError::Limit {
                resource: "structure text bytes",
                limit: MAX_FORMAT_TEXT_BYTES,
            });
        }
        Ok(())
    }

    fn note(&self, image: &mut Executable, note: impl Into<String>) -> Result<(), FormatError> {
        if image.notes.len() >= MAX_FORMAT_NOTES {
            return Err(FormatError::Limit {
                resource: "inspection notes",
                limit: MAX_FORMAT_NOTES,
            });
        }
        let note = note.into();
        self.check_text(&note)?;
        image.notes.push(note);
        Ok(())
    }
}

fn image<S: ByteSource>(
    reader: &Reader<'_, S>,
    generation: u64,
    format: BinaryFormat,
    machine: Machine,
    endian: Endian,
    bitness: u8,
) -> Executable {
    Executable::new(generation, format, machine, endian, bitness, reader.slice)
}

fn u16_at(bytes: &[u8], offset: usize, endian: Endian) -> u16 {
    let value = [bytes[offset], bytes[offset + 1]];
    match endian {
        Endian::Little => u16::from_le_bytes(value),
        Endian::Big => u16::from_be_bytes(value),
    }
}

pub(crate) fn u32_at(bytes: &[u8], offset: usize, endian: Endian) -> u32 {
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

pub(crate) fn u64_at(bytes: &[u8], offset: usize, endian: Endian) -> u64 {
    let value = [
        bytes[offset],
        bytes[offset + 1],
        bytes[offset + 2],
        bytes[offset + 3],
        bytes[offset + 4],
        bytes[offset + 5],
        bytes[offset + 6],
        bytes[offset + 7],
    ];
    match endian {
        Endian::Little => u64::from_le_bytes(value),
        Endian::Big => u64::from_be_bytes(value),
    }
}

fn name(bytes: &[u8]) -> String {
    file_text(bytes.split(|&byte| byte == 0).next().unwrap_or_default())
}
