use std::sync::Arc;

use crate::analysis::{
    Analysis, BranchInstruction, InstructionWindow, Interpretation, ObjectSection, ScanWindow,
};
use crate::document::DocumentRevision;
use crate::formats::{
    BinaryFormat, DosAddress, Endian, Executable, FileRange, Machine, NeAddress, RelocatedValue,
    VirtualAddress, u32_at, u64_at,
};
use crate::instructions::{
    AddressOperand, ArmRevision, BranchTarget, CodePlace, CpuProfile, DecodeMode, DecodeStatus,
    InstructionProfile, MAX_INSTRUCTION_BYTES, MAX_ROW_BYTES, ThumbItState, X86Branch,
    X86ReferenceOperands, decode_reference_candidate, scan_dos_references, scan_linear_references,
    scan_ne_references, scan_netware_references, scan_pe_import_slot_references, scan_references,
    scan_resource_id_references, thumb_encoded_width,
};
use crate::navigation::NavigationPosition;
use crate::symbols::{ArmMapping, ArmMappingKind};
use crate::{ByteSource, Document, Error, FileOffset, MAX_READ_BYTES, SearchProgress};

const LOOKAHEAD_BYTES: usize = MAX_INSTRUCTION_BYTES - 1;
const MAX_STEP_BYTES: usize = MAX_READ_BYTES - LOOKAHEAD_BYTES;
const MAX_POINTER_PROBES_PER_STEP: usize = 256;

pub(crate) struct PointerProbeBudget(usize);

impl PointerProbeBudget {
    pub(crate) fn new() -> Self {
        Self(MAX_POINTER_PROBES_PER_STEP)
    }

    pub(crate) fn exhausted(&self) -> bool {
        self.0 == 0
    }

    pub(crate) fn charge(&mut self) {
        self.0 -= 1;
    }
}

/// Source range for a cross-reference query. Image uses the selected slice
/// when one is present, the active code segment in DOS MZ, and the complete
/// file under raw interpretation.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum ReferenceScope {
    #[default]
    Image,
    Selection,
    Region,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ReferenceDomain {
    Raw,
    Preferred,
    /// The destination is a file offset in an ELF or COFF object, whose
    /// sections have no addresses. Only branches lead there.
    Object,
    /// The destination is a linear address relative to the DOS load module.
    Dos,
    /// The destination is an offset in the DOS COM program segment.
    Com,
    /// The destination is an NE segment-table ordinal and offset.
    Ne,
    /// The destination is an offset in the NetWare host code payload.
    NetWareCode,
    /// The destination is a backed file offset in NetWare data or SHARELIB.
    NetWareFile,
}

/// All addresses are derived from the query's interpretation at invocation.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct ReferenceQuery {
    pub scope: ReferenceScope,
    pub range: FileRange,
    pub destination: VirtualAddress,
    pub domain: ReferenceDomain,
    /// The fallback profile outside annotated instruction ranges.
    pub mode: DecodeMode,
    pub cpu: Option<CpuProfile>,
    pub arm_revision: Option<ArmRevision>,
    pub hiew_x86: bool,
    pub endian: Endian,
    pub bytewise: bool,
    pub raw_pointers: bool,
    pub raw_indirect_slots: bool,
    pub thumb_state_relocations: bool,
    mapped_x86_operands: bool,
    marked_x86_data_target: bool,
    /// Bytes of one address as the decoder of the search names it.
    address_unit: u64,
    boundaries: ReferenceBoundaries,
    pub(crate) arm_mappings_incomplete: bool,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum ReferenceBoundaries {
    Default,
    ArmElfPending,
    ArmElf {
        arm: bool,
        thumb: bool,
        aarch64: bool,
        data: bool,
    },
}

impl ReferenceBoundaries {
    fn from_arm_mappings(
        mappings: &[ArmMapping],
        start: FileOffset,
        end: FileOffset,
        fallback: Option<DecodeMode>,
    ) -> Self {
        // The parser supplies sorted, disjoint, checked ranges. A selection
        // inside a range still uses its annotation.
        let first = mappings
            .partition_point(|span| span.range.offset < start && !span.range.contains(start));
        let mut spans = mappings[first..]
            .iter()
            .take_while(|span| span.range.offset < end)
            .peekable();
        if spans.peek().is_none() && fallback.is_some() {
            return Self::Default;
        }

        let (mut arm, mut thumb, mut aarch64, mut data) = (false, false, false, false);
        let mut uses_fallback = false;
        let mut boundary = start;
        for span in spans {
            let Ok(span_end) = span.range.end() else {
                continue;
            };
            uses_fallback |= boundary < span.range.offset;
            boundary = span_end;
            match span.kind {
                ArmMappingKind::Arm => arm = true,
                ArmMappingKind::Thumb => thumb = true,
                ArmMappingKind::Aarch64 => aarch64 = true,
                ArmMappingKind::Data => data = true,
            }
            if data && (aarch64 || arm && thumb) {
                break;
            }
        }
        uses_fallback |= boundary < end;
        arm |= uses_fallback && fallback == Some(DecodeMode::Arm);
        thumb |= uses_fallback && fallback == Some(DecodeMode::Thumb);
        aarch64 |= uses_fallback && fallback == Some(DecodeMode::Aarch64);
        Self::ArmElf {
            arm,
            thumb,
            aarch64,
            data,
        }
    }
}

impl ReferenceQuery {
    pub fn destination_label(self) -> String {
        // The address as Code shows it, in words for some decoders.
        let address = self.destination.get() / self.address_unit;
        match self.domain {
            ReferenceDomain::Raw => format!("raw VA {address:X}"),
            ReferenceDomain::Preferred => format!("preferred VA {address:X}"),
            ReferenceDomain::Object => format!("file offset {:X}", self.destination.get()),
            ReferenceDomain::Dos => format!("DOS load+{:X}", self.destination.get()),
            ReferenceDomain::Com => format!("DOS COM 0000:{:04X}", self.destination.get()),
            ReferenceDomain::Ne => NeAddress::from_packed(self.destination).map_or_else(
                || "invalid NE address".to_owned(),
                |address| format!("NE {address}"),
            ),
            ReferenceDomain::NetWareCode => format!("NetWare code+{:X}", self.destination.get()),
            ReferenceDomain::NetWareFile => format!("NetWare file+{:X}", self.destination.get()),
        }
    }

    /// Instruction profiles considered for sources in the selected range.
    pub fn source_modes(&self) -> &[DecodeMode] {
        if self.domain == ReferenceDomain::NetWareFile {
            return &[];
        }
        match self.boundaries {
            ReferenceBoundaries::Default => std::slice::from_ref(&self.mode),
            ReferenceBoundaries::ArmElfPending => &[],
            ReferenceBoundaries::ArmElf { aarch64: true, .. } => &[DecodeMode::Aarch64],
            ReferenceBoundaries::ArmElf { arm, thumb, .. } => match (arm, thumb) {
                (true, true) => &[DecodeMode::Arm, DecodeMode::Thumb],
                (true, false) => &[DecodeMode::Arm],
                (false, true) => &[DecodeMode::Thumb],
                (false, false) => &[],
            },
        }
    }

    pub fn source_profile_label(&self) -> String {
        if self.boundaries == ReferenceBoundaries::ArmElfPending {
            return "checking ELF mappings".to_owned();
        }
        match self.source_modes() {
            [] if self.arm_mappings_incomplete => "no checked code".to_owned(),
            [] => "data only".to_owned(),
            [mode] => mode.to_string(),
            [first, second, ..] => format!("{first}/{second}"),
        }
    }

    /// Assumptions used to choose candidate instruction starts.
    pub const fn instruction_starts(self) -> &'static str {
        if matches!(self.boundaries, ReferenceBoundaries::ArmElfPending) {
            return "Checking ARM ELF mapping symbols";
        }
        if self.arm_mappings_incomplete {
            return match (self.mode, self.bytewise) {
                (DecodeMode::Aarch64, true) => {
                    "Byte starts within checked AArch64 ELF code ranges only"
                }
                (DecodeMode::Aarch64, false) => {
                    "ISA alignment within checked AArch64 ELF code ranges only"
                }
                (_, true) => "Byte starts within checked ARM ELF code ranges only",
                (_, false) => "ISA alignment within checked ARM ELF code ranges only",
            };
        }
        if let ReferenceBoundaries::ArmElf {
            arm,
            thumb,
            aarch64,
            data,
        } = self.boundaries
        {
            if !arm && !thumb && !aarch64 {
                return "ELF-marked data (no instruction starts)";
            }
            return match (self.bytewise, data) {
                (true, true) => {
                    "Byte starts within mapped and ELF symbol bounds (skip marked data)"
                }
                (true, false) => "Byte starts within mapped and ELF symbol bounds",
                (false, true) => {
                    "ISA alignment at scope, mapped and ELF symbol bounds (skip marked data)"
                }
                (false, false) => "ISA alignment at scope, mapped and ELF symbol bounds",
            };
        }
        if self.bytewise && !matches!(self.domain, ReferenceDomain::NetWareFile) {
            if matches!(self.domain, ReferenceDomain::NetWareCode) {
                return "Byte starts within the NetWare code payload";
            }
            return match self.domain {
                ReferenceDomain::Preferred => "Mapped byte starts outside marked data",
                ReferenceDomain::Object => "Every byte of the code sections is a candidate",
                _ => "Every addressable byte is a candidate",
            };
        }
        match (self.domain, self.mode.is_x86()) {
            (ReferenceDomain::Raw, true) => "Decode forward from scope start",
            (ReferenceDomain::Raw, false) => "ISA-aligned starts from scope start",
            (ReferenceDomain::Preferred, true) => "Decode from scope and file-backed bounds",
            (ReferenceDomain::Preferred, false) => "ISA alignment at scope and mapped bounds",
            (ReferenceDomain::Object, true) => "Decode from scope and code section bounds",
            (ReferenceDomain::Object, false) => "ISA alignment at code section starts",
            (ReferenceDomain::Dos | ReferenceDomain::Com, true) => {
                "Decode from scope start within the active DOS code segment"
            }
            (ReferenceDomain::Com | ReferenceDomain::Dos, false) => {
                "ISA alignment at scope and mapped bounds"
            }
            (ReferenceDomain::Ne, _) => "Decode from scope and backed 16-bit code segment bounds",
            (ReferenceDomain::NetWareCode, _) => {
                "Decode from scope within the NetWare code payload"
            }
            (ReferenceDomain::NetWareFile, _) => {
                "No instruction starts in a NetWare file-offset query"
            }
        }
    }

    pub const fn classes(self) -> &'static str {
        if matches!(self.domain, ReferenceDomain::Object) {
            return "Branch";
        }
        if matches!(self.mode, DecodeMode::Contributed(_)) {
            return match (self.domain, self.raw_pointers) {
                (ReferenceDomain::Raw, false) => "Branch, memory",
                (ReferenceDomain::Raw, true) => "Branch, memory, raw pointer candidate",
                _ => "Branch, memory, relocation",
            };
        }
        if matches!(
            self.boundaries,
            ReferenceBoundaries::ArmElf {
                arm: false,
                thumb: false,
                aarch64: false,
                ..
            }
        ) {
            return if self.thumb_state_relocations {
                "Relocation (including Thumb state)"
            } else {
                "Relocation"
            };
        }
        if self.raw_indirect_slots {
            return if self.raw_pointers {
                "Branch, indirect slot, raw pointer candidate"
            } else {
                "Branch, indirect slot"
            };
        }
        match (self.mode.is_x86(), self.domain, self.raw_pointers) {
            (true, ReferenceDomain::Raw, false) => "Branch",
            (true, ReferenceDomain::Raw, true) => "Branch, raw pointer candidate",
            (true, ReferenceDomain::Preferred, _) if !self.mapped_x86_operands => "Branch",
            (true, ReferenceDomain::Preferred, _) if self.marked_x86_data_target => {
                "PC-relative, absolute, literal candidate, relocation"
            }
            (false, ReferenceDomain::Raw, false) => "Branch, PC-relative",
            (false, ReferenceDomain::Raw, true) => "Branch, PC-relative, raw pointer candidate",
            (true, ReferenceDomain::Preferred, _) => {
                "Branch, PC-relative, absolute, literal candidate, relocation"
            }
            (_, ReferenceDomain::Object, _) => "Branch",
            (_, ReferenceDomain::Dos, _) => {
                "Near branch, relocated far branch, CS-relative near and far slots"
            }
            (true, ReferenceDomain::Com, _) if matches!(self.mode, DecodeMode::X86_16) => {
                "Near branch, CS-relative near and far slots"
            }
            (true, ReferenceDomain::Com, _) => "Branch",
            (false, ReferenceDomain::Com, _) => "Branch, PC-relative",
            (_, ReferenceDomain::Ne, _) => {
                "Same-segment branch, internal far branch, CS-relative near and far slots, relocation"
            }
            (_, ReferenceDomain::NetWareCode, _) => "Near branch, local code-base fixup",
            (_, ReferenceDomain::NetWareFile, _) => "Local NetWare section-base fixup",
            (false, ReferenceDomain::Preferred, _) if self.thumb_state_relocations => {
                "Branch, PC-relative, relocation (including Thumb state)"
            }
            (false, ReferenceDomain::Preferred, _) => "Branch, PC-relative, relocation",
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ReferenceKind {
    Branch,
    PcRelative,
    AbsoluteMemory,
    /// An encoded integer equals the address. It may be ordinary program data.
    AddressLiteral,
    /// An instruction passes the number of a resource. It may be any other number.
    ResourceId,
    /// An extension's decoder names the address as one that the instruction
    /// reads, writes or takes a vector from.
    Memory,
    RawPointer,
    Relocation {
        record: FileRange,
    },
    RelativeFixup {
        record: FileRange,
    },
}

impl ReferenceKind {
    pub const fn is_data(self) -> bool {
        matches!(self, Self::RawPointer) || self.relocation_record().is_some()
    }

    /// The physical loader record associated with this stored source.
    pub const fn relocation_record(self) -> Option<FileRange> {
        match self {
            Self::Relocation { record } | Self::RelativeFixup { record } => Some(record),
            _ => None,
        }
    }
}

impl std::fmt::Display for ReferenceKind {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(match self {
            Self::Branch => "Branch",
            Self::PcRelative => "PC-relative",
            Self::AbsoluteMemory => "Absolute memory",
            Self::AddressLiteral => "Literal candidate",
            Self::ResourceId => "Resource ID candidate",
            Self::Memory => "Memory",
            Self::RawPointer => "Raw pointer candidate",
            Self::Relocation { .. } => "Relocated pointer",
            Self::RelativeFixup { .. } => "Relative fixup",
        })
    }
}

/// A checked candidate and the exact logical bytes that produced it.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct ReferenceHit {
    pub source: FileRange,
    pub kind: ReferenceKind,
    pub destination: VirtualAddress,
    pub instruction_mode: Option<DecodeMode>,
    pub(crate) thumb_it: Option<(VirtualAddress, ThumbItState)>,
    bytes: [u8; MAX_ROW_BYTES],
}

impl ReferenceHit {
    fn new(
        offset: FileOffset,
        bytes: &[u8],
        kind: ReferenceKind,
        destination: VirtualAddress,
        instruction_mode: Option<DecodeMode>,
        thumb_it: Option<(VirtualAddress, ThumbItState)>,
    ) -> Self {
        let mut backing = [0; MAX_ROW_BYTES];
        let length = bytes.len().min(backing.len());
        backing[..length].copy_from_slice(&bytes[..length]);
        Self {
            source: FileRange {
                offset,
                len: length as u64,
            },
            kind,
            destination,
            instruction_mode,
            thumb_it,
            bytes: backing,
        }
    }

    #[must_use]
    pub fn bytes(&self) -> &[u8] {
        &self.bytes[..self.source.len.min(MAX_ROW_BYTES as u64) as usize]
    }

    pub(crate) fn relocation(self) -> Option<ReferenceRelocation> {
        let record = self.kind.relocation_record()?;
        let mut bytes = [0; 8];
        let length = bytes.len().min(self.bytes().len());
        bytes[..length].copy_from_slice(&self.bytes()[..length]);
        Some(ReferenceRelocation {
            source: self.source,
            record,
            destination: self.destination,
            bytes,
        })
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) struct InstructionReference {
    pub start: usize,
    pub len: usize,
    pub kind: ReferenceKind,
    pub thumb_it: Option<(VirtualAddress, ThumbItState)>,
}

/// A reference from relocation-backed logical bytes to a preferred image VA.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct ReferenceRelocation {
    pub source: FileRange,
    pub record: FileRange,
    pub destination: VirtualAddress,
    bytes: [u8; 8],
}

impl ReferenceRelocation {
    #[must_use]
    pub fn bytes(&self) -> &[u8] {
        &self.bytes[..self.source.len.min(8) as usize]
    }
}

#[derive(Debug, Default)]
pub(crate) struct ReferenceSearch {
    pub pending: Option<ReferenceScan>,
    pub ready: Option<(ReferenceScan, SearchProgress)>,
    pub resume: Option<ReferenceScan>,
    pub origin: Option<NavigationPosition>,
    pub bytewise: bool,
}

impl ReferenceSearch {
    pub(crate) fn cancel(&mut self) {
        self.pending = None;
        self.ready = None;
        self.origin = None;
    }
}

#[derive(Clone, Debug)]
enum PendingArmTarget {
    Mapping {
        cursor: FileOffset,
        code: bool,
    },
    Thumb {
        offset: FileOffset,
        bytes: [u8; 2],
        filled: usize,
    },
}

/// What a scan of a PE file looks for instead of one address.
#[derive(Clone, Debug)]
pub(crate) enum PeQuery {
    /// Calls and jumps through any of these sorted slots.
    ImportSlots(Arc<[VirtualAddress]>),
    /// Instructions that pass this number of a resource.
    ResourceId(u16),
}

/// A linear scan over one document and interpretation. The resume position
/// always points to the next candidate, including across read boundaries.
#[derive(Clone, Debug)]
pub(crate) struct ReferenceScan {
    target: VirtualAddress,
    /// The byte that `target` shows. An extension's address map can show it
    /// at more than one address.
    target_file: FileOffset,
    pointer_width: usize,
    /// Bytes of one address as the user reads it, and in a pointer of the
    /// program, from the `unit=` line of a decoder.
    address_unit: u64,
    pointer_unit: u64,
    pub(crate) netware_file_target: Option<FileOffset>,
    pe_query: Option<PeQuery>,
    thumb_state_relocations: bool,
    profile: InstructionProfile,
    endian: Endian,
    interpretation: Interpretation,
    revision: DocumentRevision,
    reference_revision: u64,
    next: FileOffset,
    end: u64,
    bytewise: bool,
    pub(crate) raw_pointers: bool,
    x86_operands: X86ReferenceOperands,
    arm_slot_is_backed: bool,
    arm_mappings_incomplete: bool,
    pending_arm_target: Option<PendingArmTarget>,
    arm_code_targets: [Option<bool>; 3],
    dos_segment: Option<u16>,
    /// The section of an object file that the last step read.
    object_section: Option<Arc<ObjectSection>>,
    /// A section of code was searched without its relocations.
    hidden_relocations: bool,
    thumb_context: Option<(InstructionWindow, VirtualAddress)>,
    thumb_it: Option<ThumbItState>,
    // A data hit can precede the next instruction start. Preserve that start
    // and its decoder state while the result is being inspected.
    next_code: FileOffset,
    pub(crate) hit: Option<ReferenceHit>,
}

impl ReferenceScan {
    pub(crate) fn new(
        analysis: &Analysis,
        document: &Document<impl ByteSource>,
        cursor: FileOffset,
        bytewise: bool,
        target_is_code: bool,
    ) -> Result<Self, Error> {
        let len = document.len();
        if len == 0 {
            return Err(Error::Unavailable("The document is empty"));
        }
        let context = analysis.context();
        let mode = context.mode.ok_or(Error::Unavailable(
            "select an instruction profile to find references",
        ))?;
        let ne = analysis
            .executable
            .as_ref()
            .is_some_and(|image| image.ne.is_some());
        let netware_header = analysis
            .executable
            .as_ref()
            .and_then(|image| image.netware.as_ref());
        let netware = netware_header.is_some();
        let netware_file_target = netware_header
            .and_then(|module| module.file_reference_range(cursor))
            .map(|_| cursor);
        if netware && mode != DecodeMode::X86_32 {
            return Err(Error::Unavailable(
                "NetWare reference search requires x86-32 Decode",
            ));
        }
        let com_program = analysis
            .executable
            .as_ref()
            .and_then(Executable::com_program_range);
        let dos_segment = analysis
            .active_dos_code_segment(document.generation())
            .filter(|_| com_program.is_none() || mode == DecodeMode::X86_16);
        if dos_segment.is_some() && mode != DecodeMode::X86_16 {
            return Err(Error::Unavailable(
                "DOS MZ reference search requires x86-16 Decode",
            ));
        }
        if ne && mode != DecodeMode::X86_16 {
            return Err(Error::Unavailable(
                "NE reference search requires x86-16 Decode",
            ));
        }
        if context.endian == Endian::Big {
            match mode {
                DecodeMode::Arm | DecodeMode::Thumb | DecodeMode::Contributed(_) => {}
                DecodeMode::Aarch64 => {
                    return Err(Error::Unavailable(
                        "AArch64 reference search requires little-endian instruction bytes",
                    ));
                }
                _ => {
                    return Err(Error::Unavailable(
                        "x86 reference search requires little-endian instruction bytes",
                    ));
                }
            }
        }
        let target = if let Some(target) = netware_file_target.filter(|target| target.get() < len) {
            VirtualAddress::new(target.get())
        } else if analysis.shows_object_file() && cursor.get() < len {
            VirtualAddress::new(cursor.get())
        } else {
            let (target, mapped) = analysis.address_at(cursor)?;
            if !mapped
                || cursor.get() >= len
                || analysis
                    .executable
                    .as_ref()
                    .is_some_and(|image| image.va_to_file(target) != Ok(cursor))
            {
                return Err(Error::Unavailable(
                    "the current location has no reference address",
                ));
            }
            // The bytes of one unit have one address for the user, so each of
            // them asks for its references.
            VirtualAddress::new(target.get() - target.get() % analysis.address_unit())
        };
        let (next, end) = match (&analysis.executable, dos_segment, com_program) {
            (_, _, Some(program)) => (
                program.offset,
                program
                    .end()
                    .map_err(|_| {
                        Error::Unavailable("DOS COM program exceeds the file offset range")
                    })?
                    .get()
                    .min(len),
            ),
            (Some(image), Some(segment), None) => {
                let dos = image
                    .dos
                    .ok_or(Error::Unavailable("Missing DOS load module"))?;
                let base = DosAddress { segment, offset: 0 }.linear().get();
                if base >= dos.load.len {
                    return Err(Error::Unavailable(
                        "The active DOS code segment has no file-backed bytes",
                    ));
                }
                let start = dos.load.offset.get();
                let end = start
                    .checked_add(dos.load.len.min(base + 0x10000))
                    .ok_or(Error::Unavailable(
                        "DOS code segment exceeds the file offset range",
                    ))?
                    .min(len);
                (FileOffset::new(start + base), end)
            }
            (Some(image), None, None) => (
                image.slice.offset,
                image
                    .slice
                    .end()
                    .map_err(|_| {
                        Error::Unavailable("reference scan bounds exceed the address space")
                    })?
                    .get()
                    .min(len),
            ),
            (None, _, None) => (FileOffset::new(0), len),
        };
        let pointer_span_is_backed = |width| {
            analysis
                .branch_pointer_span(target, width, mode, len)
                .is_ok()
        };
        let x86_operands = if analysis.interpretation.dos_com
            || dos_segment.is_some()
            || ne
            || netware
            || analysis.shows_object_file()
        {
            X86ReferenceOperands::Branches
        } else if analysis.executable.is_some() {
            X86ReferenceOperands::Mapped {
                slot_bytes_available: [8, 4, 2]
                    .into_iter()
                    .find(|&width| pointer_span_is_backed(width))
                    .unwrap_or(0),
                target_is_marked_data: analysis.instruction_window(cursor).data.is_some(),
            }
        } else if analysis.interpretation.base.is_some()
            && matches!(mode, DecodeMode::X86_32 | DecodeMode::X86_64)
        {
            X86ReferenceOperands::IndirectSlots {
                bytes_available: len - cursor.get(),
            }
        } else {
            X86ReferenceOperands::Branches
        };
        // A Thumb code query can match the state bit in a relocated pointer.
        // Hex and explicit data targets keep their exact numeric address.
        let pending_arm_target =
            analysis
                .arm_reference_mappings_needed()
                .then_some(PendingArmTarget::Mapping {
                    cursor,
                    code: target_is_code,
                });
        let thumb_state_relocations = pending_arm_target.is_none()
            && thumb_state_candidate(analysis, document, cursor, target, target_is_code);
        Ok(Self {
            target,
            target_file: cursor,
            pointer_width: analysis
                .contributed_pointer_width(mode)
                .unwrap_or((mode.bitness() / 8) as usize),
            address_unit: analysis.address_unit(),
            pointer_unit: analysis.pointer_unit(),
            netware_file_target,
            pe_query: None,
            thumb_state_relocations,
            profile: analysis.instruction_profile(mode),
            endian: context.endian,
            interpretation: analysis.interpretation,
            revision: document.revision()?,
            reference_revision: analysis.reference_revision,
            next,
            end,
            bytewise,
            raw_pointers: false,
            x86_operands,
            arm_slot_is_backed: matches!(mode, DecodeMode::Arm | DecodeMode::Thumb)
                && pointer_span_is_backed(4),
            arm_mappings_incomplete: analysis.arm_instruction_mappings_incomplete(),
            pending_arm_target,
            arm_code_targets: [None; 3],
            dos_segment,
            object_section: None,
            hidden_relocations: false,
            thumb_context: None,
            thumb_it: None,
            next_code: next,
            hit: None,
        })
    }

    pub(crate) fn use_pe_query(&mut self, query: PeQuery) {
        self.pe_query = Some(query);
    }

    pub(crate) fn has_pe_query(&self) -> bool {
        self.pe_query.is_some()
    }

    /// Check the full destination once when starting a reference scan.
    pub(crate) fn qualify_thumb_target(
        &mut self,
        analysis: &Analysis,
        document: &mut Document<impl ByteSource>,
    ) -> Result<(), Error> {
        if self.thumb_state_relocations {
            self.thumb_state_relocations =
                match analysis.arm_code_offset(document, self.target, DecodeMode::Thumb) {
                    Ok(_) => true,
                    Err(error @ Error::Io(_)) => return Err(error),
                    Err(_) => false,
                };
        }
        Ok(())
    }

    pub(crate) fn arm_target_pending(&self) -> bool {
        self.pending_arm_target.is_some()
    }

    pub(crate) fn prepare_arm_target<S: ByteSource>(
        &mut self,
        analysis: &Analysis,
        document: &mut Document<S>,
        mut budget: usize,
    ) -> Result<Option<usize>, Error> {
        if let Some(PendingArmTarget::Mapping { cursor, code }) = self.pending_arm_target.as_ref() {
            let (cursor, code) = (*cursor, *code);
            self.pending_arm_target = None;
            self.arm_mappings_incomplete = analysis.arm_instruction_mappings_incomplete();
            if thumb_state_candidate(analysis, document, cursor, self.target, code)
                && let Ok(offset) =
                    analysis.arm_code_span(self.target, DecodeMode::Thumb, 2, document.len())
            {
                self.pending_arm_target = Some(PendingArmTarget::Thumb {
                    offset,
                    bytes: [0; 2],
                    filled: 0,
                });
            }
        }
        if let Some(PendingArmTarget::Thumb {
            offset,
            mut bytes,
            mut filled,
        }) = self.pending_arm_target.take()
        {
            let take = budget.min(bytes.len() - filled);
            let at = FileOffset::new(offset.get() + filled as u64);
            if take != 0 && document.read_at(at, &mut bytes[filled..filled + take])? != take {
                return Ok(Some(0));
            }
            filled += take;
            budget -= take;
            if filled < bytes.len() {
                self.pending_arm_target = Some(PendingArmTarget::Thumb {
                    offset,
                    bytes,
                    filled,
                });
                return Ok(None);
            }
            let halfword = match self.endian {
                Endian::Little => u16::from_le_bytes(bytes),
                Endian::Big => u16::from_be_bytes(bytes),
            };
            let revision = analysis.instruction_profile(DecodeMode::Thumb).arm_revision;
            let width = thumb_encoded_width(halfword, revision);
            self.thumb_state_relocations = analysis
                .arm_code_span(self.target, DecodeMode::Thumb, width, document.len())
                .is_ok();
        }
        Ok(Some(budget))
    }

    pub(crate) fn restrict(
        &mut self,
        range: FileRange,
        scope: ReferenceScope,
    ) -> Result<(), Error> {
        let end = range
            .end()
            .map_err(|_| Error::Unavailable("Reference range overflows"))?;
        let (start, end) = if scope == ReferenceScope::Region && self.dos_segment.is_some() {
            (range.offset.max(self.next), end.get().min(self.end))
        } else {
            (range.offset, end.get())
        };
        if end <= start.get() || start < self.next || end > self.end {
            if self.dos_segment.is_some() {
                return Err(Error::Unavailable(
                    "Reference range is outside the active DOS code segment",
                ));
            }
            return Err(Error::Unavailable(
                "Reference range is outside the selected image or file",
            ));
        }
        self.next = start;
        self.next_code = start;
        self.end = end;
        Ok(())
    }

    pub(crate) fn query(
        &self,
        analysis: &Analysis,
        scope: ReferenceScope,
        domain: ReferenceDomain,
    ) -> ReferenceQuery {
        ReferenceQuery {
            scope,
            range: FileRange {
                offset: self.next,
                len: self.end - self.next.get(),
            },
            destination: self.target,
            domain,
            mode: self.profile.mode,
            cpu: self.profile.cpu,
            arm_revision: self.profile.arm_revision,
            hiew_x86: self.profile.hiew_x86,
            endian: self.endian,
            bytewise: self.bytewise,
            raw_pointers: self.raw_pointers,
            raw_indirect_slots: matches!(
                self.x86_operands,
                X86ReferenceOperands::IndirectSlots { .. }
            ),
            thumb_state_relocations: self.thumb_state_relocations,
            boundaries: if matches!(
                self.pending_arm_target,
                Some(PendingArmTarget::Mapping { .. })
            ) {
                ReferenceBoundaries::ArmElfPending
            } else {
                ReferenceBoundaries::from_arm_mappings(
                    analysis.arm_instruction_mappings(),
                    self.next,
                    FileOffset::new(self.end),
                    (!self.arm_mappings_incomplete).then_some(self.profile.mode),
                )
            },
            arm_mappings_incomplete: self.arm_mappings_incomplete,
            mapped_x86_operands: matches!(self.x86_operands, X86ReferenceOperands::Mapped { .. }),
            marked_x86_data_target: matches!(
                self.x86_operands,
                X86ReferenceOperands::Mapped {
                    target_is_marked_data: true,
                    ..
                }
            ),
            address_unit: self.address_unit,
        }
    }

    pub(crate) fn is_current(
        &self,
        analysis: &Analysis,
        document: &Document<impl ByteSource>,
    ) -> bool {
        let context = analysis.context();
        self.revision.matches(document)
            && self.reference_revision != u64::MAX
            && self.reference_revision == analysis.reference_revision
            && self.interpretation == analysis.interpretation
            && self.endian == context.endian
            && context
                .mode
                .is_some_and(|mode| analysis.instruction_profile(mode) == self.profile)
    }

    pub(crate) const fn position(&self) -> FileOffset {
        self.next
    }

    pub(crate) fn step<S: ByteSource>(
        &mut self,
        analysis: &Analysis,
        document: &mut Document<S>,
        budget: usize,
    ) -> Result<SearchProgress, Error> {
        self.hit = None;
        if self.next.get() >= self.end {
            return self.finish(analysis);
        }
        if budget == 0 {
            return Ok(SearchProgress::Pending { next: self.next });
        }
        if let Some(target) = self.netware_file_target
            && let Some(image) = &analysis.executable
        {
            if let Some(hit) =
                self.netware_relocation(image, document, self.end, RelocatedValue::File(target))?
            {
                self.hit = Some(hit);
                return Ok(SearchProgress::Found(hit.source.offset));
            }
            return if self.next.get() >= self.end {
                self.finish(analysis)
            } else {
                Ok(SearchProgress::Pending { next: self.next })
            };
        }
        let mut probes = PointerProbeBudget::new();
        let mapping = analysis.instruction_window(self.next);
        let scope_end = mapping.end.map_or(self.end, |end| self.end.min(end.get()));
        let start = self.next.get();
        let image = analysis.executable.as_ref();
        let (address, span_end) = match image {
            // The rows of an ELF object have file offsets for addresses.
            Some(_) if analysis.shows_object_file() => {
                let (code, end) = analysis.object_code_run(start, scope_end);
                (code.then(|| VirtualAddress::new(start)), end)
            }
            Some(image) => mapping_run(image, start, scope_end),
            None if analysis.active_map().is_some() => analysis.map_run(self.next, scope_end),
            None => {
                let span_end = scope_end.min(analysis.raw_addressable_end());
                // The rest of the file has no address under this raw base.
                // Preserve hits already found before reaching that suffix.
                if start >= span_end {
                    self.next = FileOffset::new(self.end);
                    return self.finish(analysis);
                }
                (Some(analysis.address_at(self.next)?.0), span_end)
            }
        };
        let profile = mapping
            .mode
            .map_or(self.profile, |mode| analysis.instruction_profile(mode));
        let thumb = profile.mode == DecodeMode::Thumb
            && !ArmRevision::lacks(profile.arm_revision, ArmRevision::V6T2)
            && !self.bytewise;
        if let Some(address) = address {
            let contributed = analysis.contributed_scan_limits(profile.mode);
            let (step_bytes, lookahead) = contributed.unwrap_or((MAX_STEP_BYTES, LOOKAHEAD_BYTES));
            let step_bytes = step_bytes.min(MAX_READ_BYTES - lookahead);
            let limit = (span_end - start).min(budget.min(step_bytes) as u64) as usize;
            let requested_end = start
                .saturating_add((limit + lookahead) as u64)
                .min(self.end);
            let read_end = if let Some(image) = image
                && requested_end > span_end
                && image.ne.is_none()
            {
                adjacent_mapping_end(image, start, address, span_end, requested_end)
            } else {
                span_end.min(requested_end)
            };
            let read_len = (read_end - start) as usize;
            let mut buffer = [0; MAX_READ_BYTES];
            let count = document.read_at(self.next, &mut buffer[..read_len])?;
            let limit = limit.min(count);
            let bytes = &buffer[..count];
            // A code boundary limits decoding. A relocation describes its own
            // stored bytes and may extend across the boundary.
            let instructions = &bytes[..(scope_end - start).min(count as u64) as usize];
            let slot = if self.pe_query.is_some() {
                None
            } else if let Some(image) = &analysis.executable {
                relocation_match(
                    image,
                    self.target,
                    self.thumb_state_relocations,
                    self.next,
                    bytes,
                    limit,
                )
            } else if self.raw_pointers {
                self.raw_pointer_match(address, bytes, limit)
            } else {
                None
            };
            // Decode through a candidate at the data hit's start too. Its
            // length determines the next aligned instruction even when the
            // present row is published as a relocation.
            let stop = slot.map_or(limit, |slot| {
                (slot.source.offset.get() - start) as usize + 1
            });
            let code = (self.next_code.get().max(start) - start) as usize;
            let code_address = address
                .get()
                .checked_add(code as u64)
                .map(VirtualAddress::new);
            let mut matched_import = None;
            let known = self.object_section.take();
            let object = analysis.object_section(document, start, known)?;
            self.object_section.clone_from(&object);
            let object = object.as_deref();
            self.hidden_relocations |= object.is_some_and(ObjectSection::hides_relocations);
            let (advanced, hit) = if mapping.data.is_some()
                || self.arm_mappings_incomplete && mapping.mode.is_none()
                || code >= stop
            {
                (code.max(stop), None)
            } else if let DecodeMode::Contributed(name) = profile.mode {
                let window = ScanWindow {
                    bytes: instructions,
                    file: self.next,
                    address,
                };
                let (advanced, found) = analysis.scan_contributed(
                    document,
                    name,
                    window,
                    code..stop,
                    self.bytewise,
                    |document, source, target| {
                        let address = if target.kind.is_code() {
                            let encoded = BranchTarget {
                                address: target.address,
                                mode: profile.mode,
                            };
                            let target =
                                analysis.linked_target(document, object, source, encoded)?;
                            target.map(|target| target.address)
                        } else {
                            (!analysis.shows_object_file()).then_some(target.address)
                        };
                        Ok(address.is_some_and(|address| {
                            address == self.target || analysis.map_shows(address, self.target_file)
                        }))
                    },
                )?;
                (
                    advanced,
                    found.map(|found| InstructionReference {
                        start: found.start,
                        len: found.length,
                        kind: if found.kind.is_code() {
                            ReferenceKind::Branch
                        } else {
                            ReferenceKind::Memory
                        },
                        thumb_it: None,
                    }),
                )
            } else if let (Some(segment), Some(image)) = (self.dos_segment, &analysis.executable) {
                let segment_base = DosAddress { segment, offset: 0 }.linear().get();
                let offset = code_address
                    .and_then(|address| address.get().checked_sub(segment_base))
                    .and_then(|offset| u16::try_from(offset).ok())
                    .ok_or(Error::Unavailable(
                        "Reference start is outside the DOS code segment",
                    ))?;
                let (advanced, hit) = scan_dos_references(
                    &instructions[code..],
                    stop - code,
                    (
                        FileOffset::new(start + code as u64),
                        DosAddress { segment, offset },
                    ),
                    profile,
                    (self.target, image),
                    (self.bytewise, &mut probes),
                    |source, length, slot| {
                        analysis.dos_branch_slot_reference(
                            document,
                            source,
                            length,
                            segment,
                            slot,
                            self.target,
                        )
                    },
                )?;
                (
                    code + advanced,
                    hit.map(|hit| InstructionReference {
                        start: code + hit.start,
                        ..hit
                    }),
                )
            } else if let Some(image) = analysis
                .executable
                .as_ref()
                .filter(|image| image.ne.is_some())
            {
                if let Some(source) = code_address.and_then(NeAddress::from_packed)
                    && image.ne_code_segment(source.segment)
                    && let Some(target) = NeAddress::from_packed(self.target)
                {
                    let (advanced, hit) = scan_ne_references(
                        &instructions[code..],
                        stop - code,
                        (FileOffset::new(start + code as u64), source),
                        profile,
                        (target, image),
                        (self.bytewise, &mut probes),
                        |instruction, slot| {
                            Analysis::ne_branch_slot_reference(
                                image,
                                document,
                                instruction,
                                source.segment,
                                slot,
                                target,
                            )
                        },
                    )?;
                    (
                        code + advanced,
                        hit.map(|hit| InstructionReference {
                            start: code + hit.start,
                            ..hit
                        }),
                    )
                } else {
                    (stop, None)
                }
            } else if let Some(PeQuery::ResourceId(id)) = self.pe_query {
                // Numbers in data and headers say nothing about a resource.
                if image.is_some_and(|image| {
                    image.regions.iter().any(|region| {
                        region.executable && region.file.contains(FileOffset::new(start))
                    })
                }) {
                    let (advanced, hit) = scan_resource_id_references(
                        &instructions[code..],
                        stop - code,
                        code_address.ok_or(Error::Unavailable("reference address overflows"))?,
                        profile,
                        id,
                        (self.bytewise, &mut probes),
                    )?;
                    (
                        code + advanced,
                        hit.map(|hit| InstructionReference {
                            start: code + hit.start,
                            ..hit
                        }),
                    )
                } else {
                    (stop, None)
                }
            } else if let Some(PeQuery::ImportSlots(slots)) = &self.pe_query {
                let (advanced, hit) = scan_pe_import_slot_references(
                    &instructions[code..],
                    stop - code,
                    code_address.ok_or(Error::Unavailable("reference address overflows"))?,
                    profile,
                    slots,
                    (self.bytewise, &mut probes),
                )?;
                (
                    code + advanced,
                    hit.map(|(hit, slot)| {
                        matched_import = Some(slot);
                        InstructionReference {
                            start: code + hit.start,
                            ..hit
                        }
                    }),
                )
            } else if let Some(image) = image.filter(|image| image.netware.is_some()) {
                let (advanced, hit) = scan_netware_references(
                    &instructions[code..],
                    stop - code,
                    (
                        FileOffset::new(start + code as u64),
                        code_address.ok_or(Error::Unavailable("reference address overflows"))?,
                    ),
                    profile,
                    (self.target, image),
                    (self.bytewise, &mut probes),
                )?;
                (
                    code + advanced,
                    hit.map(|hit| InstructionReference {
                        start: code + hit.start,
                        ..hit
                    }),
                )
            } else if profile.mode.is_x86()
                && let Some(image) = analysis
                    .executable
                    .as_ref()
                    .filter(|image| image.is_linear_image())
            {
                let (advanced, hit) = scan_linear_references(
                    &instructions[code..],
                    stop - code,
                    (
                        FileOffset::new(start + code as u64),
                        code_address.ok_or(Error::Unavailable("reference address overflows"))?,
                    ),
                    profile,
                    (self.target, image),
                    (self.bytewise, &mut probes),
                    |range, operand, trailing_dword_address| {
                        analysis.linear_slot_reference(
                            document,
                            operand,
                            profile.mode,
                            BranchInstruction {
                                range,
                                trailing_dword_address,
                            },
                            self.target,
                        )
                    },
                )?;
                (
                    code + advanced,
                    hit.map(|hit| InstructionReference {
                        start: code + hit.start,
                        ..hit
                    }),
                )
            } else if profile.mode.is_x86() {
                let (advanced, hit) = scan_references(
                    &instructions[code..],
                    stop - code,
                    (
                        code_address.ok_or(Error::Unavailable("reference address overflows"))?,
                        self.target,
                    ),
                    profile,
                    self.x86_operands,
                    (self.bytewise, &mut probes),
                    |relative, length, branch| {
                        let relative = (code + relative) as u64;
                        let offset = start + relative;
                        let (operand, trailing_dword_address) = match branch {
                            X86Branch::Direct(target, word) => {
                                let source = VirtualAddress::new(address.get() + relative);
                                let end = source.get().wrapping_add(length as u64);
                                let target = word
                                    .filter(|_| profile.mode == DecodeMode::X86_16)
                                    .map_or(target, |form| {
                                        analysis.word_target(target, source.get()..end, form)
                                    });
                                let encoded = BranchTarget {
                                    address: target,
                                    mode: profile.mode,
                                };
                                let source = (offset..offset + length as u64, source);
                                return Ok(analysis
                                    .linked_target(document, object, source, encoded)?
                                    .is_some_and(|target| target.address == self.target));
                            }
                            X86Branch::Indirect {
                                operand,
                                trailing_dword,
                            } => (operand, trailing_dword),
                        };
                        let source = BranchInstruction {
                            range: FileRange {
                                offset: FileOffset::new(offset),
                                len: length as u64,
                            },
                            trailing_dword_address,
                        };
                        analysis.indirect_reference_matches(
                            document,
                            operand,
                            profile.mode,
                            source,
                            self.target,
                        )
                    },
                )?;
                (
                    code + advanced,
                    hit.map(|hit| InstructionReference {
                        start: code + hit.start,
                        ..hit
                    }),
                )
            } else {
                let address =
                    code_address.ok_or(Error::Unavailable("reference address overflows"))?;
                if thumb && self.thumb_context != Some((mapping, address)) {
                    self.thumb_it = analysis.thumb_it_at(
                        document,
                        FileOffset::new(start + code as u64),
                        Executable::unique_file_to_va,
                        self.endian,
                        mapping,
                    )?;
                }
                let (advanced, hit) = self.scan_arm(
                    &instructions[code..],
                    stop - code,
                    (address, FileOffset::new(start + code as u64)),
                    profile,
                    (thumb, &mut probes),
                    (analysis, document, object),
                )?;
                self.thumb_context = if thumb {
                    address
                        .get()
                        .checked_add(advanced as u64)
                        .map(|next| (mapping, VirtualAddress::new(next)))
                } else {
                    None
                };
                (
                    code + advanced,
                    hit.map(|hit| InstructionReference {
                        start: code + hit.start,
                        ..hit
                    }),
                )
            };
            self.next_code = FileOffset::new(start + advanced as u64);
            // An instruction may end past this step's work limit. A relocation
            // starting in the lookahead must still be checked in the next step.
            self.next = if self.raw_pointers
                || analysis
                    .executable
                    .as_ref()
                    .is_some_and(|image| !image.pointer_relocations.is_empty())
            {
                FileOffset::new(start + advanced.min(limit) as u64)
            } else {
                self.next_code
            };
            // Resume decoding before publishing a later data hit if the
            // pointer budget or the decoder calls of this step ran out before
            // reaching that hit's start.
            let unfinished = probes.exhausted() || contributed.is_some();
            let slot = slot.filter(|_| hit.is_some() || !unfinished || advanced >= stop);
            if let Some(hit) = hit
                && slot.is_none_or(|slot| {
                    slot.kind == ReferenceKind::RawPointer
                        || slot.source.offset.get() - start != hit.start as u64
                })
            {
                let offset = FileOffset::new(start + hit.start as u64);
                if let Some(slot) = slot {
                    // A code hit can span the pending data candidate. Resume
                    // data scanning there while keeping the next code boundary.
                    // A coincident raw pointer loses to the instruction, so
                    // resume one byte later to check for other data hits.
                    let resume = slot.source.offset.get().max(offset.get() + 1);
                    self.next = self.next.min(FileOffset::new(resume));
                }
                let source =
                    bytes
                        .get(hit.start..hit.start + hit.len)
                        .ok_or(Error::Unavailable(
                            "Reference instruction exceeds its source range",
                        ))?;
                self.hit = Some(ReferenceHit::new(
                    offset,
                    source,
                    hit.kind,
                    matched_import.unwrap_or(self.target),
                    Some(profile.mode),
                    hit.thumb_it,
                ));
                return Ok(SearchProgress::Found(offset));
            }
            if let Some(slot) = slot {
                self.hit = Some(slot);
                // Advance the result cursor independently of the decoded
                // instruction boundary. A later instruction can start within
                // these data bytes and still have its own reference row.
                self.next = FileOffset::new(slot.source.offset.get() + 1);
                return Ok(SearchProgress::Found(slot.source.offset));
            }
        } else {
            self.thumb_context = None;
            if let Some(image) = image.filter(|image| image.netware.is_some()) {
                if let Some(hit) = self.netware_relocation(
                    image,
                    document,
                    span_end,
                    RelocatedValue::Preferred(self.target),
                )? {
                    self.hit = Some(hit);
                    return Ok(SearchProgress::Found(hit.source.offset));
                }
            } else {
                self.next = FileOffset::new(span_end);
            }
        }
        if self.next.get() >= self.end {
            self.finish(analysis)
        } else {
            Ok(SearchProgress::Pending { next: self.next })
        }
    }

    // NetWare data and SHARELIB sites can lack a code-relative address.
    fn netware_relocation<S: ByteSource>(
        &mut self,
        image: &Executable,
        document: &mut Document<S>,
        end: u64,
        target: RelocatedValue,
    ) -> Result<Option<ReferenceHit>, Error> {
        let index = image
            .pointer_relocations
            .partition_point(|entry| entry.source.offset < self.next);
        let Some(entry) = image
            .pointer_relocations
            .get(index)
            .filter(|entry| entry.source.offset.get() < end)
        else {
            self.next = FileOffset::new(end);
            return Ok(None);
        };
        self.next = FileOffset::new(entry.source.offset.get() + 1);
        if entry.value != target
            || entry.source.len != 4
            || !entry.source.end().is_ok_and(|limit| limit.get() <= end)
        {
            return Ok(None);
        }
        let mut bytes = [0; 4];
        if document.read_at(entry.source.offset, &mut bytes)? != bytes.len() {
            return Err(Error::ReferenceScanIncomplete);
        }
        Ok(Some(ReferenceHit::new(
            entry.source.offset,
            &bytes,
            ReferenceKind::Relocation {
                record: entry.record,
            },
            self.target,
            None,
            None,
        )))
    }

    fn raw_pointer_match(
        &self,
        address: VirtualAddress,
        bytes: &[u8],
        limit: usize,
    ) -> Option<ReferenceHit> {
        let width = self.pointer_width;
        // Data holds the address as the machine counts it.
        if !self.target.get().is_multiple_of(self.pointer_unit) {
            return None;
        }
        let value = self.target.get() / self.pointer_unit;
        let encoding = match self.endian {
            Endian::Little => value.to_le_bytes(),
            Endian::Big => value.to_be_bytes(),
        };
        let (needle, remaining) = match self.endian {
            Endian::Little => encoding.split_at(width),
            Endian::Big => {
                let (remaining, needle) = encoding.split_at(encoding.len() - width);
                (needle, remaining)
            }
        };
        if remaining.iter().any(|byte| *byte != 0) {
            return None;
        }
        let (first, stride) = if self.bytewise {
            (0, 1)
        } else {
            let alignment = (address.get() % width as u64) as usize;
            ((width - alignment) % width, width)
        };
        for offset in (first..limit).step_by(stride) {
            if bytes.get(offset..offset + width) == Some(needle) {
                return Some(ReferenceHit::new(
                    FileOffset::new(self.next.get() + offset as u64),
                    needle,
                    ReferenceKind::RawPointer,
                    self.target,
                    None,
                    None,
                ));
            }
        }
        None
    }

    fn scan_arm(
        &mut self,
        bytes: &[u8],
        limit: usize,
        (address, file): (VirtualAddress, FileOffset),
        profile: InstructionProfile,
        (thumb, probes): (bool, &mut PointerProbeBudget),
        (analysis, document, object): (
            &Analysis,
            &mut Document<impl ByteSource>,
            Option<&ObjectSection>,
        ),
    ) -> Result<(usize, Option<InstructionReference>), Error> {
        let alignment = profile.mode.alignment() as u64;
        // A section of an object file can start at any file offset.
        let origin = analysis.code_origin(address);
        let mut at = 0;
        while at < limit && !probes.exhausted() {
            let Some(ip) = address.get().checked_add(at as u64) else {
                return Ok((limit, None));
            };
            let misalignment = (ip - origin) % alignment;
            if !self.bytewise && misalignment != 0 {
                at += (alignment - misalignment) as usize;
                self.thumb_it = None;
                continue;
            }
            let thumb_it = self.thumb_it.filter(|_| thumb);
            let decoded = decode_reference_candidate(
                &bytes[at..],
                CodePlace::new(VirtualAddress::new(ip), origin),
                profile,
                self.endian,
                thumb.then_some(&mut self.thumb_it),
            );
            let next = if self.bytewise {
                at + 1
            } else {
                at + decoded.length.max(1)
            };
            if decoded.status == DecodeStatus::Decoded {
                let branch = match decoded.direct_branch {
                    Some(encoded) => {
                        let offset = file.get() + at as u64;
                        let source = offset..offset + decoded.length as u64;
                        let source = (source, VirtualAddress::new(ip));
                        analysis.linked_target(document, object, source, encoded)?
                    }
                    None => None,
                };
                let branch_matches =
                    if let Some(branch) = branch.filter(|branch| branch.address == self.target) {
                        self.checked_arm_code_target(analysis, document, branch)?
                    } else {
                        false
                    };
                let kind = if branch_matches {
                    Some(ReferenceKind::Branch)
                } else {
                    decoded
                        .address_operand
                        .filter(|_| !analysis.shows_object_file())
                        .filter(|operand| operand.address() == self.target)
                        .filter(|operand| {
                            !matches!(operand, AddressOperand::Indirect { .. })
                                || self.arm_slot_is_backed
                        })
                        .map(|_| ReferenceKind::PcRelative)
                };
                let kind = if kind.is_some() {
                    kind
                } else if let Some(operand @ AddressOperand::Indirect { .. }) =
                    decoded.address_operand
                {
                    probes.charge();
                    let source = BranchInstruction {
                        range: FileRange {
                            offset: FileOffset::new(file.get() + at as u64),
                            len: decoded.length as u64,
                        },
                        trailing_dword_address: false,
                    };
                    analysis
                        .indirect_reference_matches(
                            document,
                            operand,
                            profile.mode,
                            source,
                            self.target,
                        )?
                        .then_some(ReferenceKind::Branch)
                } else {
                    None
                };
                if let Some(kind) = kind {
                    return Ok((
                        next,
                        Some(InstructionReference {
                            start: at,
                            len: decoded.length,
                            kind,
                            thumb_it: thumb_it.map(|state| (VirtualAddress::new(ip), state)),
                        }),
                    ));
                }
            } else {
                self.thumb_it = None;
            }
            at = next;
        }
        Ok((at.min(bytes.len()), None))
    }

    fn checked_arm_code_target(
        &mut self,
        analysis: &Analysis,
        document: &mut Document<impl ByteSource>,
        branch: BranchTarget,
    ) -> Result<bool, Error> {
        let index = match branch.mode {
            DecodeMode::Arm => 0,
            DecodeMode::Thumb => 1,
            DecodeMode::Aarch64 => 2,
            _ => return Ok(false),
        };
        if let Some(valid) = self.arm_code_targets[index] {
            return Ok(valid);
        }
        // Every matching branch uses the same destination address. Cache the
        // result per mode so a Thumb halfword is read at most once per scan.
        let valid = match analysis.branch_offset(document, branch) {
            Ok(_) => true,
            Err(error @ Error::Io(_)) => return Err(error),
            Err(_) => false,
        };
        self.arm_code_targets[index] = Some(valid);
        Ok(valid)
    }

    fn finish(&self, analysis: &Analysis) -> Result<SearchProgress, Error> {
        if self.arm_mappings_incomplete {
            return Err(if self.profile.mode == DecodeMode::Aarch64 {
                Error::ReferenceAarch64MappingsIncomplete
            } else {
                Error::ReferenceArmMappingsIncomplete
            });
        }
        if analysis.executable.as_ref().is_some_and(|image| {
            let relocations_incomplete = match (self.netware_file_target, &image.netware) {
                (Some(target), Some(module)) => {
                    module.file_references_incomplete(target, image.pointer_relocations_incomplete)
                }
                // The branches of an object file use the tables of their
                // sections, not the inventory of the whole file.
                _ if analysis.has_object_links() => {
                    self.hidden_relocations || analysis.omits_object_code()
                }
                _ => image.pointer_relocations_incomplete,
            };
            relocations_incomplete
                || image.macho_code_data_incomplete
                || (image.dos.is_some() && !image.dos_relocations_complete())
        }) {
            return Err(Error::ReferenceScanIncomplete);
        }
        Ok(SearchProgress::NotFound)
    }
}

// A Thumb code query can match the state bit in a relocated pointer.
// Hex and explicit data targets keep their exact numeric address.
fn thumb_state_candidate(
    analysis: &Analysis,
    document: &Document<impl ByteSource>,
    cursor: FileOffset,
    target: VirtualAddress,
    code: bool,
) -> bool {
    code && target.get().is_multiple_of(2)
        && analysis.executable.as_ref().is_some_and(|image| {
            (image.is_arm_coff_image()
                || image.machine == Machine::Arm
                    && (image.format == BinaryFormat::Elf32
                        || image.format == BinaryFormat::MachO32
                            && image.mach_o_dyld.pointer_fixups))
                && image
                    .regions
                    .iter()
                    .any(|region| region.executable && region.file.contains(cursor))
        })
        && analysis.context_at(document, cursor).mode == Some(DecodeMode::Thumb)
}

fn relocation_match(
    image: &Executable,
    target: VirtualAddress,
    thumb_state_relocations: bool,
    start: FileOffset,
    bytes: &[u8],
    limit: usize,
) -> Option<ReferenceHit> {
    let next = image
        .pointer_relocations
        .partition_point(|entry| entry.source.offset < start);
    for entry in &image.pointer_relocations[next..] {
        let offset = entry.source.offset.get() - start.get();
        if offset >= limit as u64 {
            break;
        }
        let offset = offset as usize;
        let length = entry.source.len as usize;
        let Some(source) = bytes.get(offset..offset + length) else {
            continue;
        };
        let value = match entry.value {
            RelocatedValue::Preferred(address)
            | RelocatedValue::RelativePreferred(address)
            | RelocatedValue::AuthenticatedPreferred(address) => address,
            RelocatedValue::Stored => VirtualAddress::new(match length {
                4 => u64::from(u32_at(source, 0, image.endian)),
                _ => u64_at(source, 0, image.endian),
            }),
            RelocatedValue::RuntimeDependent | RelocatedValue::File(_) => continue,
        };
        let thumb_pointer_required = thumb_state_relocations
            && length == 4
            && image.is_arm_coff_image()
            && image.machine == Machine::Thumb;
        if (value == target && !thumb_pointer_required)
            || (thumb_state_relocations && length == 4 && value.get() == (target.get() | 1))
        {
            return Some(ReferenceHit::new(
                entry.source.offset,
                source,
                if matches!(entry.value, RelocatedValue::RelativePreferred(_)) {
                    ReferenceKind::RelativeFixup {
                        record: entry.record,
                    }
                } else {
                    ReferenceKind::Relocation {
                        record: entry.record,
                    }
                },
                target,
                None,
                None,
            ));
        }
    }
    None
}

// Find the next boundary in either address space. A virtual overlap can
// begin or end inside a physically contiguous file region.
fn mapping_run(image: &Executable, offset: u64, end: u64) -> (Option<VirtualAddress>, u64) {
    let mut end = physical_mapping_end(image, offset, end);
    let start = FileOffset::new(offset);
    let Ok(address) = image.file_to_va(start) else {
        return (None, end);
    };

    let origin = address.get();
    let remaining = (u64::MAX - origin).saturating_add(1);
    end = end.min(offset.saturating_add(remaining));
    for region in &image.regions {
        if region.memory_size == 0 {
            continue;
        }
        let base = region.address.get();
        for boundary in [Some(base), base.checked_add(region.memory_size)]
            .into_iter()
            .flatten()
        {
            if boundary > origin {
                end = end.min(offset.saturating_add(boundary - origin));
            }
        }
    }
    (
        (image.va_to_file(address) == Ok(start)).then_some(address),
        end,
    )
}

fn physical_mapping_end(image: &Executable, offset: u64, mut end: u64) -> u64 {
    for region in &image.regions {
        let start = region.file.offset.get();
        let size = region.file.len.min(region.memory_size);
        if size == 0 {
            continue;
        }
        if start > offset {
            end = end.min(start);
        } else if let Some(region_end) = start.checked_add(size)
            && region_end > offset
        {
            end = end.min(region_end);
        }
    }
    end
}

// Lookahead may finish an instruction across a program-header boundary.
// Candidate starts still use the current span and its original work budget.
fn adjacent_mapping_end(
    image: &Executable,
    start: u64,
    address: VirtualAddress,
    mut end: u64,
    limit: u64,
) -> u64 {
    while end < limit {
        let expected = address
            .get()
            .checked_add(end - start)
            .map(VirtualAddress::new);
        let (mapped, next) = mapping_run(image, end, limit);
        if expected.is_none() || mapped != expected {
            break;
        }
        end = next;
    }
    end
}
