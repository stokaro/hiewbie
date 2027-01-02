//! Shared, bounded interpretation state. No terminal or host-CPU assumptions.

use std::collections::{BTreeMap, VecDeque};
use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, Ordering};

use crate::formats::{
    self, BinaryFormat, DosAddress, Endian, EntryMode, Executable, FileRange, Machine, NeAddress,
    RelocatedValue, VirtualAddress,
};
use crate::instructions::{
    AddressOperand, ArmRevision, BranchTarget, CodePlace, CpuProfile, DecodeMode, DecodeStatus,
    DecodedInstruction, InstructionProfile, MAX_INSTRUCTION_BYTES, MAX_ROW_BYTES, ThumbItState,
    X86CsBranchSlot, X86FarBranch, arm32_span_fits, decode_in_profile, decode_thumb_with_it,
    literal_load_width, mapped_data, thumb_encoded_width, x86_flat_span_fits,
};
use crate::references::ReferenceKind;
use crate::symbols::{self, ArmMapping, ArmMappingKind, SymbolTable};
use crate::{ByteSource, Document, DocumentRevision, Error, FileOffset, JumpTable};

mod address_map;
mod contributed;
mod data_place;
mod decode_headers;
mod object_links;
mod thumb_it;

pub(crate) use data_place::{DataPlace, MapOffsets, OffsetView, RawView, written_address};
pub use object_links::BranchLink;
use object_links::ObjectSections;
pub(crate) use object_links::{FieldRelocation, ObjectLink, ObjectSection};
use object_links::{replace_text, retarget};

pub(crate) use address_map::MapView;
pub(crate) use contributed::ScanWindow;
pub(crate) use decode_headers::MAX_HEADER_ROW_BYTES;

/// Maximum instructions requested in one viewport/navigation operation.
pub const MAX_CODE_ROWS: usize = 256;
/// Maximum retained positions in each navigation history.
pub const MAX_NAVIGATION_HISTORY: usize = 256;
const RAW_ADDRESS_OVERFLOW: &str = "raw base plus file offset overflows a virtual address";

#[derive(Clone, Copy, Debug)]
pub(crate) struct CodeWindow {
    pub start: FileOffset,
    pub limit: usize,
    pub group_padding: bool,
    pub generation: u64,
    pub selected_row: Option<(FileOffset, u64)>,
    pub previous_row: Option<FileOffset>,
}

/// Exclusive limit on instruction starts. A viewport walk may supply the
/// contiguous logical bytes immediately before it for this command only.
#[derive(Clone, Copy)]
pub(crate) struct RowEnd<'a> {
    pub offset: FileOffset,
    pub before: &'a [u8],
}

impl<'a> RowEnd<'a> {
    pub fn at(offset: FileOffset) -> Self {
        Self {
            offset,
            before: &[],
        }
    }

    fn bytes_at(self, offset: FileOffset, len: usize) -> Option<&'a [u8]> {
        let back = usize::try_from(self.offset.get().checked_sub(offset.get())?).ok()?;
        let index = self.before.len().checked_sub(back)?;
        self.before.get(index..)?.get(..len)
    }
}

/// Effective decoder selection, kept distinct from a file's declared machine.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct DecodeContext {
    pub mode: Option<DecodeMode>,
    /// Instruction byte order. The executable retains its own data byte order.
    pub endian: Endian,
    pub cpu: Option<CpuProfile>,
    pub arm_revision: Option<ArmRevision>,
    pub base: VirtualAddress,
    pub overridden: bool,
    pub raw: bool,
}

/// A decoded row begins at a complete-file offset, including a fat-file prefix.
#[derive(Clone, Debug)]
pub struct CodeRow {
    pub offset: FileOffset,
    pub instruction: DecodedInstruction,
    /// Effective mode of this row. Data rows have no instruction mode.
    pub mode: Option<DecodeMode>,
    /// True when the instruction address is a mapped or explicitly based VA.
    /// False marks a row displayed at its file offset without a mapped VA.
    pub mapped: bool,
    pub branch_number: Option<usize>,
    /// Configured key for that destination in this viewport.
    pub branch_label: Option<char>,
    /// A physical destination resolved from a checked header field.
    pub header_target: Option<FileOffset>,
    /// Operand with a checked, file-backed address in the selected image.
    pub operand: Option<AddressOperand>,
    pub(crate) loader_operand: LoaderOperand,
    /// Address marked at the destination row after resolving an indirect slot.
    pub indirect_target: Option<VirtualAddress>,
    /// Marks the first valid row in a span whose Thumb IT context is unknown.
    pub thumb_it_unknown: bool,
    /// The value that an ARM or Thumb literal load reads at `operand`.
    pub loaded_value: Option<LoadedValue>,
    /// A direct branch that cannot be followed: its destination has no byte in
    /// the file, or the row has no virtual address. HIEW 8.63 gives it no
    /// jump-table key and marks it `X`.
    pub branch_outside_file: bool,
    /// The virtual address of the destination when only the row has none.
    /// HIEW 8.63 shows it in place of the file offset.
    pub branch_virtual_address: Option<VirtualAddress>,
    /// The destination of a branch to which the address map gives no file
    /// bytes. The row then has no key.
    pub(crate) map_branch: Option<VirtualAddress>,
    /// The destination of a branch in an object file, when another file has
    /// it. The row then has no key.
    pub external_branch: Option<Box<str>>,
    pub(crate) dos_target: Option<DosAddress>,
    indirect_branch_target: Option<BranchTarget>,
    pub(crate) branch_problem: Option<&'static str>,
    /// Why the destination of an x86 branch through memory is unknown.
    pub(crate) cell_problem: Option<String>,
    pub(crate) address_cell: bool,
    /// The second key of the row: the address that an ARM or Thumb literal
    /// load reads, the immediate address of an x86 row that also names a
    /// memory address, the slot of an x86 branch with a known destination, or
    /// the second data address of an extension's row.
    pub pointer: Option<PointerKey>,
}

/// The address of a memory operand after the loader of an LE or LX program
/// wrote its fixups.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub(crate) enum LoaderOperand {
    /// The loader does not write to the operand.
    #[default]
    Stored,
    Fixed(VirtualAddress),
    /// The file does not tell what the loader writes.
    Unknown,
}

/// HIEW 8.63 gives an ARM or Thumb literal load a second key when the word
/// it reads is an address in the file. `LDR PC` follows its checked
/// destination with it; another load opens the address in Decode. An x86 row
/// with a memory address and an immediate address has a key for each, and both
/// open the bytes at their address. So do the first two data addresses of an
/// extension's row that has no code target.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct PointerKey {
    pub number: usize,
    /// Configured key for that number in this viewport.
    pub label: Option<char>,
    pub target: BranchTarget,
    /// For `LDR PC`, whether the loader checks proved the destination.
    /// Following an unproven one reports why.
    pub(crate) checked: bool,
}

/// What a label key leads to. Rows that lead to the same place share a key.
/// An x86 branch through a pointer slot leads to the checked destination. A
/// slot without one names its own row.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum LabelKey {
    Branch(BranchTarget, Option<u16>),
    Data(VirtualAddress),
    Pointer(VirtualAddress),
    Header(FileOffset),
    Own,
}

/// Give `key` the number of an earlier row that leads to the same place, or
/// the next number while keys remain.
pub(crate) fn label_number(keys: &mut Vec<LabelKey>, key: LabelKey, limit: usize) -> Option<usize> {
    if key != LabelKey::Own
        && let Some(index) = keys.iter().position(|known| *known == key)
    {
        return Some(index + 1);
    }
    if keys.len() >= limit {
        return None;
    }
    keys.push(key);
    Some(keys.len())
}

/// The bytes that a PC-relative ARM or Thumb load reads, when the file backs
/// all of them at consecutive addresses.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct LoadedValue {
    /// 1, 2, 4 or 8 bytes.
    pub width: u8,
    pub value: u64,
}

impl CodeRow {
    /// Whether the byte at `offset` belongs to the instruction.
    #[must_use]
    pub fn contains(&self, offset: FileOffset) -> bool {
        let start = self.offset.get();
        (start..start + self.instruction.length as u64).contains(&offset.get())
    }

    /// Why a numbered destination cannot be resolved in the selected interpretation.
    #[must_use]
    pub fn branch_problem(&self) -> Option<&str> {
        self.branch_problem.or(self.cell_problem.as_deref())
    }

    /// External NE ordinal written to the complete operand of a mapped immediate far branch.
    #[must_use]
    pub fn ne_ordinal_import<'a>(&self, image: &'a Executable) -> Option<(&'a str, u16)> {
        if !self.mapped || self.mode != Some(DecodeMode::X86_16) || image.format != BinaryFormat::Ne
        {
            return None;
        }
        let far = self.instruction.x86_far_branch?;
        let source = NeAddress::from_packed(image.file_to_va(self.offset).ok()?)?;
        image.ne_immediate_far_ordinal(
            source.segment,
            self.offset,
            self.instruction.length,
            far.segment_byte,
            self.instruction.x86_immediate_bytes,
        )
    }

    /// A branch destination resolved in the selected file interpretation.
    #[must_use]
    pub fn branch_target(&self) -> Option<BranchTarget> {
        self.dos_target
            .map(dos_branch_target)
            .or(self.instruction.direct_branch)
            .or(self.indirect_branch_target)
    }

    /// Whether the key of this row belongs to a call or jump through memory
    /// without a known destination, such as a call of an import. The key opens
    /// the cell that will hold the address.
    #[must_use]
    pub const fn opens_address_cell(&self) -> bool {
        self.address_cell && self.branch_number.is_some()
    }

    /// Whether the second key of this row opens the cell that holds the
    /// address of its first key.
    #[must_use]
    pub fn pointer_opens_address_cell(&self) -> bool {
        self.pointer.is_some()
            && self.mode.is_some_and(DecodeMode::is_x86)
            && matches!(self.operand, Some(AddressOperand::Indirect { .. }))
    }

    /// Where execution continues: a branch target, or the checked
    /// destination of an ARM or Thumb `LDR PC` literal.
    #[must_use]
    pub fn code_destination(&self) -> Option<BranchTarget> {
        self.branch_target().or_else(|| {
            self.pointer
                .filter(|pointer| {
                    pointer.checked && matches!(self.operand, Some(AddressOperand::Indirect { .. }))
                })
                .map(|pointer| pointer.target)
        })
    }

    /// This row with its pointer key as the branch to follow. An unproven
    /// `LDR PC` destination leaves only the slot, so following reports why.
    pub(crate) fn following_pointer(mut self) -> Self {
        if let Some(pointer) = self.pointer {
            self.dos_target = None;
            self.instruction.direct_branch = None;
            self.indirect_branch_target = pointer.checked.then_some(pointer.target);
        }
        self
    }
}

#[derive(Clone, Copy)]
pub(crate) struct BranchInstruction {
    pub range: FileRange,
    pub trailing_dword_address: bool,
}

impl BranchInstruction {
    fn decoded(instruction: &DecodedInstruction, offset: FileOffset) -> Self {
        Self {
            range: FileRange {
                offset,
                len: instruction.length as u64,
            },
            trailing_dword_address: instruction.x86_displacement_bytes == 4
                && instruction.x86_immediate_bytes == 0,
        }
    }
}

struct BranchSlot<T> {
    operand: AddressOperand,
    target: Result<T, Error>,
}

impl<T: Copy> BranchSlot<T> {
    fn reference_kind(
        self,
        target: VirtualAddress,
        address: impl FnOnce(T) -> VirtualAddress,
    ) -> Result<Option<ReferenceKind>, Error> {
        match self.target {
            Ok(destination) if address(destination) == target => Ok(Some(ReferenceKind::Branch)),
            Ok(_) | Err(Error::Unavailable(_)) => {
                Ok((self.operand.address() == target).then_some(ReferenceKind::AbsoluteMemory))
            }
            Err(error) => Err(error),
        }
    }
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub(crate) struct Interpretation {
    pub mode: Option<DecodeMode>,
    pub endian: Option<Endian>,
    pub cpu: Option<CpuProfile>,
    pub arm_revision: Option<ArmRevision>,
    pub base: Option<VirtualAddress>,
    pub raw: bool,
    pub dos_com: bool,
    pub slice: Option<usize>,
    /// A far jump establishes a DOS code segment only for the decoded revision.
    pub dos_code_segment: Option<(u16, u64)>,
    /// Which extension's address map applies (ADR 0015).
    pub map: crate::address_map::MapChoice,
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct Location {
    pub offset: FileOffset,
    pub interpretation: Interpretation,
    /// The banks and the mirror of an extension's address map.
    pub map_view: MapView,
    pub show_file_offsets: bool,
    pub symbol_mode: Option<DecodeMode>,
    pub generation: u64,
    pub order: u64,
    pub kind: LocationKind,
}

#[derive(Clone, Copy, Debug)]
pub(crate) enum LocationKind {
    Branch,
    CodeViewportBranch(crate::BookmarkViewport),
    ReferenceHit {
        thumb_it: Option<(VirtualAddress, ThumbItState)>,
        top: Option<FileOffset>,
    },
    DataOperand {
        top: FileOffset,
    },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct InstructionWindow {
    start: FileOffset,
    pub(crate) end: Option<FileOffset>,
    pub(crate) mode: Option<DecodeMode>,
    pub(crate) data: Option<&'static str>,
}

impl InstructionWindow {
    /// Whether a Thumb instruction can start here. An object file without
    /// mapping symbols has only file offsets, and its sections of code start
    /// at even ones.
    fn thumb_aligned(self, offset: FileOffset, address: VirtualAddress, mapped: bool) -> bool {
        let position = match self.mode {
            _ if mapped => address.get(),
            Some(DecodeMode::Thumb) => offset.get() - self.start.get(),
            None => offset.get(),
            Some(_) => return false,
        };
        position.is_multiple_of(2)
    }
}

#[derive(Debug, Default)]
pub(crate) struct Analysis {
    pub interpretation: Interpretation,
    /// Retires reference results even when earlier settings are restored.
    pub(crate) reference_revision: u64,
    pub hiew_x86: bool,
    pub jump_table: JumpTable,
    pub raw_decode_default: Option<DecodeMode>,
    /// The decoder that raw detection chose when the file opened (UX register
    /// RAW-01). It ranks below image metadata and explicit choices.
    pub raw_detected: Option<DecodeMode>,
    /// The finding of hiewbie's detectors, also for a set without a decoder.
    pub raw_candidate: Option<crate::raw_detection::Candidate>,
    /// A navigation hint from parsed symbols, below an explicit user override.
    pub symbol_mode: Option<DecodeMode>,
    pub executable: Option<Executable>,
    pub(crate) structured_decode: bool,
    decode_header_index: OnceLock<decode_headers::DecodeHeaders>,
    /// HIEW's MZ reading of a file without an executable (UX register
    /// FK-19), read when F8 needs it.
    pub raw_dos: Option<Executable>,
    /// The tolerant reading of a recognized header that strict parsing
    /// refused (UX register HDR-05), read when F8 needs it.
    pub inspected: Option<Executable>,
    pub problem: Option<String>,
    pub symbols: Option<SymbolTable>,
    pub symbol_problem: Option<String>,
    symbols_loaded: bool,
    loader_relocations_loaded: bool,
    elf_reference_load: Option<Box<symbols::ElfReferenceLoad>>,
    elf_mapping_load: Option<Box<symbols::ElfMappingLoad>>,
    elf_reference_mappings: Option<symbols::ArmMappingInventory>,
    macho_reference_load: Option<Box<symbols::MachReferenceLoad>>,
    elf_branch_pointers: Option<Result<symbols::ElfBranchPointers, String>>,
    pe_import_load: Option<Box<symbols::PeImportLoad>>,
    pe_import_spans: Option<Result<Vec<(u64, u64)>, String>>,
    pub(crate) pe_code_imports: Option<BTreeMap<VirtualAddress, Option<symbols::Symbol>>>,
    pe_code_exports: Option<BTreeMap<FileOffset, symbols::CodeExport>>,
    macho_code_symbols: Option<symbols::MachCodeSymbols>,
    code_definitions: Option<BTreeMap<FileOffset, String>>,
    go_code_symbols: Option<BTreeMap<FileOffset, symbols::go::GoFunction>>,
    objc_code_symbols: Option<BTreeMap<FileOffset, String>>,
    /// The names of the last symbols that a view asked for.
    macho_names: BTreeMap<FileOffset, Option<symbols::MachCodeSymbol>>,
    pub(crate) pe_summary: Option<Result<formats::PeSymbolRows, String>>,
    revision: Option<DocumentRevision>,
    pub numbered_window: Option<CodeWindow>,
    /// Give no keys to x86 immediates that hold an address.
    pub encoded_immediates: bool,
    pub mask_labels: crate::search::MaskLabels,
    pub history: VecDeque<Location>,
    pub walk: VecDeque<(FileOffset, FileOffset)>,
    thumb_boundaries: BTreeMap<FileOffset, (VirtualAddress, ThumbItState)>,
    /// The last function that a symbol or a branch opened.
    pub(crate) thumb_function: Option<FileOffset>,
    /// Decoders that extensions contribute, and what they decoded.
    pub(crate) contributed: contributed::Contributed,
    /// The sections of an object file that the last rows are in.
    object_sections: ObjectSections,
    /// Address maps that extensions contribute, and the one that applies.
    pub(crate) maps: address_map::ContributedMaps,
    /// The banks and the mirror the user looks through in that map.
    pub(crate) map_view: MapView,
    /// Format views that extensions contribute, and which one F8 opens.
    pub(crate) format_views: crate::format_view::FormatViews,
    /// Pixel views that extensions contribute, and which of them open.
    pub(crate) pixel_views: crate::pixels::PixelViews,
}

/// More names than the rows of a large screen refer to.
const MAX_MACHO_NAMES: usize = 4096;

fn check_analysis_canceled(canceled: Option<&AtomicBool>) -> Result<(), Error> {
    if canceled.is_some_and(|canceled| canceled.load(Ordering::Acquire)) {
        Err(Error::Canceled("analysis preparation"))
    } else {
        Ok(())
    }
}

fn inspect_symbols<S: ByteSource>(
    document: &mut Document<S>,
    image: Option<&Executable>,
    analysis_problem: Option<&str>,
    canceled: Option<&AtomicBool>,
) -> Result<(Option<SymbolTable>, Option<String>), Error> {
    check_analysis_canceled(canceled)?;
    let Some(image) = image else {
        return Ok((
            None,
            Some(analysis_problem.map_or_else(
                || "no executable symbol tables are available in raw interpretation".into(),
                str::to_owned,
            )),
        ));
    };
    let inspected = match canceled {
        Some(canceled) => symbols::inspect_cancellable(document, image, canceled),
        None => symbols::inspect(document, image),
    };
    match inspected {
        Ok(symbols) => Ok((Some(symbols), None)),
        Err(formats::FormatError::Document(Error::Canceled(operation))) => {
            Err(Error::Canceled(operation))
        }
        Err(error) => Ok((None, Some(error.to_string()))),
    }
}

pub(crate) enum PreparedAnalysis {
    Current,
    PeSummary {
        revision: DocumentRevision,
        interpretation: Interpretation,
        rows: Result<formats::PeSymbolRows, String>,
    },
    Symbols {
        revision: DocumentRevision,
        interpretation: Interpretation,
        symbols: Option<SymbolTable>,
        problem: Option<String>,
    },
    Full {
        revision: DocumentRevision,
        interpretation: Interpretation,
        selected_slice: Option<usize>,
        executable: Box<Option<Executable>>,
        problem: Option<String>,
        symbols: Option<SymbolTable>,
        symbol_problem: Option<String>,
        symbols_loaded: bool,
    },
}

impl Analysis {
    pub(crate) fn needs_preparation<S: ByteSource>(
        &self,
        document: &Document<S>,
        include_symbols: bool,
    ) -> bool {
        !self.is_current(document) || (include_symbols && !self.symbols_loaded)
    }

    pub(crate) fn reference_context(&self) -> (Interpretation, Option<DecodeMode>) {
        (
            self.interpretation,
            self.symbol_mode
                .filter(|_| self.interpretation.mode.is_none()),
        )
    }

    pub(crate) fn note_reference_context_change(
        &mut self,
        previous: (Interpretation, Option<DecodeMode>),
    ) -> bool {
        let changed = self.reference_context() != previous;
        if changed {
            self.reference_revision = self.reference_revision.saturating_add(1);
            self.cancel_reference_preparation();
        }
        changed
    }

    pub fn instruction_profile(&self, mode: DecodeMode) -> InstructionProfile {
        InstructionProfile {
            mode,
            hiew_x86: self.hiew_x86,
            cpu: self.cpu_for(mode),
            arm_revision: self.arm_revision_for(mode),
        }
    }

    fn cpu_for(&self, mode: DecodeMode) -> Option<CpuProfile> {
        self.interpretation
            .cpu
            .filter(|cpu| cpu.applies_to(mode))
            .or_else(|| self.file_profile(mode))
    }

    /// The profile that the file itself selects in `mode`: the map of an
    /// extension names it, or the header of an executable does.
    pub(crate) fn file_profile(&self, mode: DecodeMode) -> Option<CpuProfile> {
        self.map_profile(mode)
            .or_else(|| self.contributed.bound_profile(mode))
    }

    fn arm_revision_for(&self, mode: DecodeMode) -> Option<ArmRevision> {
        matches!(mode, DecodeMode::Arm | DecodeMode::Thumb)
            .then(|| {
                self.interpretation
                    .arm_revision
                    .or_else(|| self.map_arm_revision(mode))
            })
            .flatten()
    }

    pub fn invalidate(&mut self) {
        self.symbol_mode = None;
        self.thumb_function = None;
        self.revision = None;
        self.executable = None;
        self.decode_header_index.take();
        self.raw_dos = None;
        self.inspected = None;
        self.loader_relocations_loaded = false;
        self.elf_reference_mappings = None;
        self.cancel_reference_preparation();
        self.elf_branch_pointers = None;
        self.pe_import_spans = None;
        self.pe_code_imports = None;
        self.pe_code_exports = None;
        self.macho_code_symbols = None;
        self.macho_names.clear();
        self.go_code_symbols = None;
        self.objc_code_symbols = None;
        self.code_definitions = None;
        self.pe_summary = None;
        self.problem = None;
        self.clear_symbols();
        self.reset_code_window();
    }

    pub fn reset_code_window(&mut self) {
        self.numbered_window = None;
        self.walk.clear();
        self.thumb_boundaries.clear();
    }

    pub fn refresh<S: ByteSource>(&mut self, document: &mut Document<S>) {
        if let Err(error) = self.refresh_with_cancel(document, false, None, false) {
            self.invalidate();
            self.problem = Some(error.to_string());
        }
        self.refresh_map(document);
    }

    pub(crate) fn prepare_cancellable<S: ByteSource>(
        &self,
        document: &mut Document<S>,
        include_symbols: bool,
        canceled: &AtomicBool,
    ) -> Result<PreparedAnalysis, Error> {
        self.prepare_with_cancel(document, include_symbols, Some(canceled))
    }

    pub(crate) fn prepare_pe_summary<S: ByteSource>(
        &self,
        document: &mut Document<S>,
        canceled: &AtomicBool,
    ) -> Result<PreparedAnalysis, Error> {
        check_analysis_canceled(Some(canceled))?;
        let Some(image) = self
            .executable
            .as_ref()
            .filter(|image| matches!(image.format, BinaryFormat::Pe32 | BinaryFormat::Pe64))
        else {
            return Ok(PreparedAnalysis::Current);
        };
        if self.pe_summary.is_some() || !self.is_current(document) {
            return Ok(PreparedAnalysis::Current);
        }
        let revision = document.revision()?;
        let rows = image.inspect_pe_symbol_rows(document, Some(canceled));
        check_analysis_canceled(Some(canceled))?;
        Ok(PreparedAnalysis::PeSummary {
            revision,
            interpretation: self.interpretation,
            rows: rows.map_err(|error| error.to_string()),
        })
    }

    fn refresh_with_cancel<S: ByteSource>(
        &mut self,
        document: &mut Document<S>,
        include_symbols: bool,
        canceled: Option<&AtomicBool>,
        keep_format: bool,
    ) -> Result<(), Error> {
        let prepared = self.prepare_with_cancel(document, include_symbols, canceled)?;
        self.apply_prepared(document, prepared, keep_format)
    }

    fn prepare_with_cancel<S: ByteSource>(
        &self,
        document: &mut Document<S>,
        include_symbols: bool,
        canceled: Option<&AtomicBool>,
    ) -> Result<PreparedAnalysis, Error> {
        check_analysis_canceled(canceled)?;
        if self.is_current(document) {
            if include_symbols && !self.symbols_loaded {
                let (symbols, symbol_problem) = inspect_symbols(
                    document,
                    self.executable.as_ref(),
                    self.problem.as_deref(),
                    canceled,
                )?;
                check_analysis_canceled(canceled)?;
                return Ok(PreparedAnalysis::Symbols {
                    revision: document.revision()?,
                    interpretation: self.interpretation,
                    symbols,
                    problem: symbol_problem,
                });
            }
            return Ok(PreparedAnalysis::Current);
        }

        let mut selected_slice = self.interpretation.slice;
        let (executable, problem) = if self.interpretation.dos_com {
            (
                Some(formats::com_image(document.generation(), document.len())),
                None,
            )
        } else if self.interpretation.raw {
            (None, None)
        } else {
            let inspect = |document: &mut Document<S>, slice| match canceled {
                Some(canceled) => formats::inspect_cancellable(document, slice, canceled),
                None => formats::inspect(document, slice),
            };
            let inspected = inspect(document, selected_slice).or_else(|error| {
                if !matches!(error, formats::FormatError::InvalidSlice { .. }) {
                    return Err(error);
                }
                let image = inspect(document, None)?.ok_or(error)?;
                // Pending edits can temporarily remove the preferred ordinal.
                // Keep it until those edits are discarded or saved.
                if !document.is_dirty() {
                    selected_slice = None;
                }
                Ok(Some(image))
            });
            match inspected {
                Ok(executable) => (executable, None),
                Err(formats::FormatError::Document(Error::Canceled(operation))) => {
                    return Err(Error::Canceled(operation));
                }
                Err(error) => (None, Some(error.to_string())),
            }
        };

        let (symbols, symbol_problem, symbols_loaded) = if include_symbols {
            let (symbols, problem) =
                inspect_symbols(document, executable.as_ref(), problem.as_deref(), canceled)?;
            (symbols, problem, true)
        } else {
            (None, None, false)
        };
        check_analysis_canceled(canceled)?;

        Ok(PreparedAnalysis::Full {
            revision: document.revision()?,
            interpretation: self.interpretation,
            selected_slice,
            executable: Box::new(executable),
            problem,
            symbols,
            symbol_problem,
            symbols_loaded,
        })
    }

    /// `keep_format` is set for Code: HIEW 8.63 keeps decoding with the opened
    /// format while pending overwrites break its headers, so a NOP over `MZ`
    /// leaves a PE32+ image in a64. Saving or discarding inspects the file again.
    pub(crate) fn apply_prepared<S: ByteSource>(
        &mut self,
        document: &Document<S>,
        prepared: PreparedAnalysis,
        keep_format: bool,
    ) -> Result<(), Error> {
        match prepared {
            PreparedAnalysis::Current => Ok(()),
            PreparedAnalysis::PeSummary {
                revision,
                interpretation,
                rows,
            } => {
                if !revision.matches(document)
                    || self.interpretation != interpretation
                    || !self.is_current(document)
                {
                    return Err(Error::Analysis(
                        "PE summary completed for a stale document or interpretation".into(),
                    ));
                }
                self.pe_summary = Some(rows);
                Ok(())
            }
            PreparedAnalysis::Symbols {
                revision,
                interpretation,
                symbols,
                problem,
            } => {
                if !revision.matches(document)
                    || self.interpretation != interpretation
                    || !self.is_current(document)
                {
                    return Err(Error::Analysis(
                        "symbol inspection completed for a stale document or interpretation".into(),
                    ));
                }
                self.symbols = symbols;
                self.symbol_problem = problem;
                self.symbols_loaded = true;
                self.code_definitions = None;
                Ok(())
            }
            PreparedAnalysis::Full {
                revision,
                interpretation,
                selected_slice,
                executable,
                problem,
                symbols,
                symbol_problem,
                symbols_loaded,
            } => {
                if !revision.matches(document) || self.interpretation != interpretation {
                    return Err(Error::Analysis(
                        "analysis completed for a stale document or interpretation".into(),
                    ));
                }
                self.symbol_mode = None;
                self.loader_relocations_loaded = false;
                self.elf_reference_mappings = None;
                self.cancel_reference_preparation();
                self.elf_branch_pointers = None;
                self.pe_import_spans = None;
                self.pe_code_imports = None;
                self.pe_code_exports = None;
                // An edit that moves no byte keeps the names. A program can
                // have a large table, and each typed byte comes here.
                let place = |image: &Option<Executable>| {
                    image.as_ref().map(|image| (image.format, image.slice))
                };
                if !document.is_dirty()
                    || document.has_structural_edits()
                    || place(&self.executable) != place(&executable)
                {
                    self.macho_code_symbols = None;
                    self.macho_names.clear();
                    self.go_code_symbols = None;
                    self.objc_code_symbols = None;
                    self.code_definitions = None;
                }
                self.pe_summary = None;
                self.reset_code_window();
                self.decode_header_index.take();
                self.interpretation.slice = selected_slice;
                let opened = match self.executable.take() {
                    Some(mut image)
                        if keep_format
                            && executable.is_none()
                            && document.is_dirty()
                            && self
                                .revision
                                .as_ref()
                                .is_some_and(|previous| previous.same_layout(document)) =>
                    {
                        image.generation = document.generation();
                        Some(image)
                    }
                    _ => None,
                };
                if opened.is_some() {
                    // The symbols were read without the opened format; read them again.
                    self.executable = opened;
                    self.decode_header_index
                        .get_or_init(decode_headers::DecodeHeaders::default);
                    self.raw_dos = None;
                    self.inspected = None;
                    self.problem = None;
                    self.clear_symbols();
                } else {
                    self.executable = *executable;
                    self.raw_dos = None;
                    self.inspected = None;
                    self.problem = problem;
                    self.symbols = symbols;
                    self.symbol_problem = symbol_problem;
                    self.symbols_loaded = symbols_loaded;
                }
                self.bind_machine();
                self.revision = Some(revision);
                Ok(())
            }
        }
    }

    fn clear_symbols(&mut self) {
        self.symbols = None;
        self.symbol_problem = None;
        self.symbols_loaded = false;
    }

    pub fn refresh_symbols<S: ByteSource>(&mut self, document: &mut Document<S>) {
        if let Err(error) = self.refresh_with_cancel(document, true, None, false) {
            self.invalidate();
            self.problem = Some(error.to_string());
        }
    }

    /// Read the names of the exported addresses once per revision. A damaged
    /// table supplies none; the export list reports the problem.
    pub(crate) fn prepare_code_exports<S: ByteSource>(&mut self, document: &mut Document<S>) {
        if self.pe_code_exports.is_none()
            && self.is_current(document)
            && let Some(image) = self
                .executable
                .as_ref()
                .filter(|image| matches!(image.format, BinaryFormat::Pe32 | BinaryFormat::Pe64))
        {
            self.pe_code_exports =
                Some(symbols::inspect_pe_code_exports(document, image).unwrap_or_default());
        }
    }

    /// Read the symbol of a Mach-O file at `offset`, for `code_symbol`.
    pub(crate) fn prepare_code_symbol<S: ByteSource>(
        &mut self,
        document: &mut Document<S>,
        offset: FileOffset,
    ) {
        let current = self.is_current(document);
        if self.macho_code_symbols.is_none() {
            let Some(image) = self.executable.as_ref().filter(|image| {
                current && matches!(image.format, BinaryFormat::MachO32 | BinaryFormat::MachO64)
            }) else {
                return;
            };
            self.macho_code_symbols =
                Some(symbols::inspect_macho_code_symbols(document, image).unwrap_or_default());
        }
        if let Some(symbols) = &self.macho_code_symbols
            && !self.macho_names.contains_key(&offset)
        {
            if self.macho_names.len() >= MAX_MACHO_NAMES {
                self.macho_names.clear();
                self.go_code_symbols = None;
                self.objc_code_symbols = None;
                self.code_definitions = None;
            }
            let name = symbols.name_at(document, offset, !current);
            self.macho_names.insert(offset, name);
        }
    }

    /// The symbol at a file offset, after `prepare_code_symbol`.
    pub(crate) fn code_symbol(&self, offset: FileOffset) -> Option<&symbols::MachCodeSymbol> {
        self.macho_names.get(&offset)?.as_ref()
    }

    pub(crate) fn prepare_code_definitions<S: ByteSource>(&mut self, document: &mut Document<S>) {
        if self.code_definitions.is_none()
            && self.is_current(document)
            && let Some(image) = self.executable.as_ref().filter(|image| {
                matches!(
                    image.format,
                    BinaryFormat::Elf32
                        | BinaryFormat::Elf64
                        | BinaryFormat::Coff32
                        | BinaryFormat::Coff64
                )
            })
        {
            self.code_definitions = Some(symbols::inspect_code_definitions(
                document,
                image,
                self.symbols.as_ref(),
            ));
        }
    }

    pub(crate) fn code_definition(&self, offset: FileOffset) -> Option<&str> {
        self.code_definitions
            .as_ref()?
            .get(&offset)
            .map(String::as_str)
    }

    pub(crate) fn prepare_language_metadata<S: ByteSource>(&mut self, document: &mut Document<S>) {
        if !self.is_current(document) {
            return;
        }
        if let Some(image) = &self.executable {
            if self.go_code_symbols.is_none() {
                self.go_code_symbols =
                    Some(symbols::go::functions(document, image).unwrap_or_default());
            }
            if self.objc_code_symbols.is_none() {
                self.objc_code_symbols = Some(symbols::objc::names(document, image));
            }
        }
    }

    pub(crate) fn language_symbol(&self, offset: FileOffset) -> Option<&str> {
        self.go_code_symbols
            .as_ref()
            .and_then(|symbols| symbols.get(&offset))
            .map(|symbol| symbol.name.as_str())
            .or_else(|| {
                self.objc_code_symbols
                    .as_ref()?
                    .get(&offset)
                    .map(String::as_str)
            })
            .or_else(|| self.code_definition(offset))
    }

    /// The export at a file offset, from the last names that were read.
    pub(crate) fn code_export(&self, offset: FileOffset) -> Option<&symbols::CodeExport> {
        self.pe_code_exports.as_ref()?.get(&offset)
    }

    pub(crate) fn prepare_code_imports<S: ByteSource>(
        &mut self,
        document: &mut Document<S>,
        rows: &[CodeRow],
    ) {
        if self.pe_code_imports.is_some() || !self.is_current(document) {
            return;
        }
        let Some(image) = &self.executable else {
            return;
        };
        let imports = image.pe_imports;
        if !(imports.ordinary.present() || imports.delay.present()) {
            return;
        }
        let candidate = rows.iter().filter_map(|row| {
            if !row.mapped || !row.mode.is_some_and(DecodeMode::is_x86) {
                return None;
            }
            match row.operand? {
                AddressOperand::Memory(address)
                | AddressOperand::Indirect { slot: address, .. } => image.va_to_rva(address).ok(),
                AddressOperand::Literal(_) => None,
            }
        });
        if candidate.into_iter().any(|rva| {
            imports.delay.present()
                || !imports.iat.present()
                || rva
                    .get()
                    .checked_sub(imports.iat.rva)
                    .is_some_and(|position| position < imports.iat.size)
        }) {
            self.load_code_imports(document);
        }
    }

    /// Read the named import slots of a PE image once.
    pub(crate) fn load_code_imports<S: ByteSource>(&mut self, document: &mut Document<S>) {
        if self.pe_code_imports.is_none()
            && self.is_current(document)
            && let Some(image) = &self.executable
            && (image.pe_imports.ordinary.present() || image.pe_imports.delay.present())
        {
            self.pe_code_imports =
                Some(symbols::inspect_pe_code_imports(document, image).unwrap_or_default());
        }
    }

    pub(crate) fn load_reference_relocations<S: ByteSource>(
        &mut self,
        document: &mut Document<S>,
    ) -> Result<(), Error> {
        if self.loader_relocations_loaded {
            return Ok(());
        }
        self.macho_reference_load = None;
        if let Some(image) = &mut self.executable {
            match symbols::inspect_loader_relocations(document, image) {
                Ok((pointers, incomplete)) => add_loaded_relocations(image, pointers, incomplete),
                Err(formats::FormatError::Document(error)) => return Err(error),
                Err(_) => {
                    image.pointer_relocations_incomplete = true;
                }
            }
        }
        if let (Some(image), Some(spans)) = (&mut self.executable, &self.pe_import_spans) {
            match spans {
                Ok(spans) => {
                    let start = image.slice.offset;
                    image
                        .pointer_relocations
                        .retain(|entry| !pe_import_overlaps(spans, start, entry.source));
                }
                Err(_) => {
                    image.pointer_relocations.clear();
                    image.pointer_relocations_incomplete = true;
                }
            }
        }
        self.loader_relocations_loaded = true;
        Ok(())
    }

    pub(crate) fn cancel_reference_preparation(&mut self) {
        self.elf_reference_load = None;
        self.elf_mapping_load = None;
        self.macho_reference_load = None;
        self.pe_import_load = None;
    }

    pub(crate) fn reference_preparation_bytes_read(&self) -> Option<usize> {
        self.arm_mapping_preparation_bytes_read()
            .or_else(|| {
                self.elf_reference_load
                    .as_deref()
                    .map(symbols::ElfReferenceLoad::bytes_read)
            })
            .or_else(|| {
                self.macho_reference_load
                    .as_deref()
                    .map(symbols::MachReferenceLoad::bytes_read)
            })
            .or_else(|| {
                self.pe_import_load
                    .as_deref()
                    .map(symbols::PeImportLoad::bytes_read)
            })
    }

    pub(crate) fn arm_mapping_preparation_bytes_read(&self) -> Option<usize> {
        self.elf_mapping_load
            .as_deref()
            .map(symbols::ElfMappingLoad::bytes_read)
    }

    /// Return the remaining budget after preparing the ARM mapping symbols.
    /// Pending preparation never publishes a partial mapping inventory.
    pub(crate) fn prepare_arm_mapping_metadata<S: ByteSource>(
        &mut self,
        document: &mut Document<S>,
        mut budget: usize,
    ) -> Result<Option<usize>, Error> {
        if self.arm_reference_mappings_needed() {
            self.start_arm_reference_metadata(document)?;
            if budget == 0 && self.elf_mapping_load.is_some() {
                return Ok(None);
            }
            if let Some(mut load) = self.elf_mapping_load.take()
                && let Some(image) = self.executable.as_ref()
            {
                match load.step(document, image, budget) {
                    Ok(Some((inventory, remaining))) => {
                        self.elf_reference_mappings = Some(inventory);
                        budget = remaining;
                    }
                    Ok(None) => {
                        self.elf_mapping_load = Some(load);
                        return Ok(None);
                    }
                    Err(formats::FormatError::Document(error)) => return Err(error),
                    Err(_) => {
                        self.elf_reference_mappings = Some(symbols::ArmMappingInventory {
                            incomplete: true,
                            ..symbols::ArmMappingInventory::default()
                        });
                        budget = 0;
                    }
                }
            }
        }
        Ok(Some(budget))
    }

    /// Return the search budget left after preparing the reference metadata.
    /// Pending preparation never publishes a partial relocation inventory.
    pub(crate) fn prepare_reference_metadata<S: ByteSource>(
        &mut self,
        document: &mut Document<S>,
        budget: usize,
    ) -> Result<Option<usize>, Error> {
        let Some(budget) = self.prepare_arm_mapping_metadata(document, budget)? else {
            return Ok(None);
        };
        if budget == 0 {
            return Ok(Some(0));
        }
        if !self.loader_relocations_loaded
            && let Some(image) = self.executable.as_mut()
            && image.elf_dynamic.is_some()
        {
            let load = match self.elf_reference_load.take() {
                Some(load) => Ok((load, budget)),
                None => symbols::start_elf_reference_load(document, image)
                    .map(|(load, read)| (Box::new(load), budget.saturating_sub(read))),
            };
            let step = load.and_then(|(mut load, budget)| {
                let step = load.step(document, image, budget)?;
                if step.is_none() {
                    self.elf_reference_load = Some(load);
                }
                Ok(step)
            });
            let (metadata, remaining) = match step {
                Ok(Some(outcome)) => outcome,
                Ok(None) => return Ok(None),
                Err(formats::FormatError::Document(error)) => return Err(error),
                Err(error) => (
                    symbols::ElfReferenceMetadata {
                        pointers: Vec::new(),
                        incomplete: true,
                        branch_pointers: Err(error),
                    },
                    0,
                ),
            };
            image.pointer_relocations = metadata.pointers;
            image.pointer_relocations_incomplete |= metadata.incomplete;
            self.elf_branch_pointers =
                Some(metadata.branch_pointers.map_err(|error| error.to_string()));
            self.loader_relocations_loaded = true;
            return Ok(Some(remaining));
        }
        if !self.loader_relocations_loaded
            && let Some(image) = self.executable.as_mut()
            && matches!(image.format, BinaryFormat::MachO32 | BinaryFormat::MachO64)
        {
            let mut load = self
                .macho_reference_load
                .take()
                .unwrap_or_else(|| Box::new(symbols::MachReferenceLoad::new(image)));
            let mut remaining = budget;
            match load.step(document, image, &mut remaining) {
                Ok(Some((pointers, incomplete))) => {
                    add_loaded_relocations(image, pointers, incomplete)
                }
                Ok(None) => {
                    self.macho_reference_load = Some(load);
                    return Ok(None);
                }
                Err(formats::FormatError::Document(error)) => return Err(error),
                Err(_) => {
                    image.pointer_relocations_incomplete = true;
                    remaining = 0;
                }
            }
            self.loader_relocations_loaded = true;
            return Ok(Some(remaining));
        }
        let indirect = self.context().mode.is_some_and(|mode| {
            mode.is_x86() || matches!(mode, DecodeMode::Arm | DecodeMode::Thumb)
        });
        let mut remaining = budget;
        if self.pe_import_spans.is_none()
            && let Some(image) = &self.executable
            && image.pe_imports.requires_slot_check()
            && (indirect || !image.pointer_relocations.is_empty())
        {
            let load = match self.pe_import_load.take() {
                Some(load) => Ok(load),
                None => symbols::PeImportLoad::new(document, image).map(Box::new),
            };
            let step = load.and_then(|mut load| {
                let step = load.step(document, image, budget)?;
                if step.is_none() {
                    self.pe_import_load = Some(load);
                }
                Ok(step)
            });
            self.pe_import_spans = Some(match step {
                Ok(Some((spans, unused))) => {
                    remaining = unused;
                    Ok(spans)
                }
                Ok(None) => return Ok(None),
                Err(formats::FormatError::Document(error)) => return Err(error),
                Err(error) => {
                    remaining = 0;
                    Err(incomplete_pe_imports(error))
                }
            });
        }
        self.load_reference_relocations(document)?;
        if indirect {
            self.load_elf_branch_pointers(document)?;
        }
        Ok(Some(remaining))
    }

    fn load_elf_branch_pointers<S: ByteSource>(
        &mut self,
        document: &mut Document<S>,
    ) -> Result<(), Error> {
        if self.elf_branch_pointers.is_none()
            && let Some(image) = &self.executable
            && image.elf_dynamic.is_some()
        {
            self.elf_branch_pointers = Some(
                match symbols::inspect_elf_branch_pointers(document, image) {
                    Ok(pointers) => Ok(pointers),
                    Err(formats::FormatError::Document(error)) => return Err(error),
                    Err(error) => Err(error.to_string()),
                },
            );
        }
        Ok(())
    }

    fn load_pe_import_spans<S: ByteSource>(
        &mut self,
        document: &mut Document<S>,
    ) -> Result<(), Error> {
        if self.pe_import_spans.is_none()
            && let Some(image) = &self.executable
            && image.pe_imports.requires_slot_check()
        {
            self.pe_import_load = None;
            self.pe_import_spans = Some(match symbols::inspect_pe_import_spans(document, image) {
                Ok(spans) => Ok(spans),
                Err(formats::FormatError::Document(error)) => return Err(error),
                Err(error) => Err(incomplete_pe_imports(error)),
            });
        }
        Ok(())
    }

    pub fn refresh_code<S: ByteSource>(&mut self, document: &mut Document<S>) {
        if let Err(error) = self.refresh_with_cancel(document, false, None, true) {
            self.invalidate();
            self.problem = Some(error.to_string());
        }
        self.refresh_map(document);
        if self.arm_reference_mappings_needed() && self.elf_mapping_load.is_none() {
            self.refresh_symbols(document);
        }
    }

    pub(crate) fn arm_reference_mappings_needed(&self) -> bool {
        self.uses_arm_instruction_mappings()
            && self.elf_reference_mappings.is_none()
            && !self.symbols_loaded
    }

    pub(crate) fn start_arm_reference_metadata<S: ByteSource>(
        &mut self,
        document: &mut Document<S>,
    ) -> Result<(), Error> {
        if self.arm_reference_mappings_needed()
            && self.elf_mapping_load.is_none()
            && let Some(image) = self.executable.as_ref()
        {
            match symbols::ElfMappingLoad::new(document, image) {
                Ok(load) => self.elf_mapping_load = Some(Box::new(load)),
                Err(formats::FormatError::Document(error)) => return Err(error),
                Err(_) => {
                    self.elf_reference_mappings = Some(symbols::ArmMappingInventory {
                        incomplete: true,
                        ..symbols::ArmMappingInventory::default()
                    })
                }
            }
        }
        Ok(())
    }

    pub(crate) fn uses_arm_instruction_mappings(&self) -> bool {
        self.interpretation.mode.is_none()
            && self
                .executable
                .as_ref()
                .is_some_and(|image| !image.elf_sectionless && ArmMapping::applies_to(image))
    }

    pub fn is_current(&self, document: &Document<impl ByteSource>) -> bool {
        self.revision
            .as_ref()
            .is_some_and(|revision| revision.matches(document))
    }

    pub fn context_at(
        &self,
        document: &Document<impl ByteSource>,
        offset: FileOffset,
    ) -> DecodeContext {
        if self.is_current(document) {
            let mut context = self.context();
            if let Some(mode) = self.instruction_window(offset).mode {
                context.mode = Some(mode);
            }
            context
        } else {
            let mut context = Self {
                interpretation: self.interpretation,
                ..Self::default()
            }
            .context();
            // The fresh analysis knows no extension, and so no unit of address.
            if let Some(base) = self.raw_base() {
                context.base = base;
            }
            context
        }
    }

    pub(crate) fn arm_instruction_mappings(&self) -> &[ArmMapping] {
        if !self.uses_arm_instruction_mappings() {
            return &[];
        }
        if let Some(inventory) = &self.elf_reference_mappings {
            return &inventory.ranges;
        }
        self.symbols
            .as_ref()
            .map_or(&[], |symbols| symbols.arm_mappings.as_slice())
    }

    pub(crate) fn arm_instruction_mappings_incomplete(&self) -> bool {
        self.uses_arm_instruction_mappings()
            && self.elf_reference_mappings.as_ref().map_or_else(
                || {
                    self.symbol_problem.is_some()
                        || self
                            .symbols
                            .as_ref()
                            .is_some_and(|symbols| symbols.arm_mappings_incomplete)
                },
                |inventory| inventory.incomplete,
            )
    }

    fn decode_headers(&self) -> Option<(&Executable, &decode_headers::DecodeHeaders)> {
        if !self.structured_decode || self.interpretation.raw {
            return None;
        }
        let image = self
            .executable
            .as_ref()
            .filter(|image| !image.decode_headers.is_empty())?;
        Some((
            image,
            self.decode_header_index
                .get_or_init(|| decode_headers::DecodeHeaders::new(image)),
        ))
    }

    pub(crate) fn decode_header(
        &self,
        offset: FileOffset,
    ) -> Option<decode_headers::HeaderReading<'_>> {
        let (image, headers) = self.decode_headers()?;
        headers.reading(image, offset)
    }

    pub(crate) fn code_section(
        &self,
        offset: FileOffset,
    ) -> Option<(FileRange, &formats::MachOSection)> {
        let (image, headers) = self.decode_headers()?;
        headers.section(image, offset)
    }

    pub(crate) fn header_row_start(&self, offset: FileOffset) -> Option<FileOffset> {
        let (image, headers) = self.decode_headers()?;
        Some(headers.row(image, offset)?.offset)
    }

    fn header_room(&self, offset: FileOffset) -> Option<usize> {
        let (image, headers) = self.decode_headers()?;
        let end = headers.row(image, offset)?.end().ok()?;
        Some((end.get() - offset.get()) as usize)
    }

    fn header_target(&self, offset: FileOffset, len: u64) -> Option<FileOffset> {
        let image = self.executable.as_ref()?;
        if !matches!(image.format, BinaryFormat::MachO32 | BinaryFormat::MachO64) {
            return None;
        }
        let header = self.decode_header(offset)?;
        let field = header.field?;
        let formats::HeaderFieldValue::Number(value) = field.value else {
            return None;
        };
        let target = formats::macho::field_values::target(image, field, header.command, value)?;
        (target.get() < len && target != offset).then_some(target)
    }

    pub(crate) fn instruction_window(&self, offset: FileOffset) -> InstructionWindow {
        let mut window = self.native_instruction_window(offset);
        if let Some((_, headers)) = self.decode_headers() {
            let (before, next) = headers.neighbors(offset);
            if let Some(region) = before {
                if region.range.contains(offset) {
                    return InstructionWindow {
                        start: region.range.offset,
                        end: region.range.end().ok(),
                        mode: None,
                        data: Some(region.name),
                    };
                }
                if let Ok(end) = region.range.end() {
                    window.start = window.start.max(end);
                }
            }
            if let Some(next) = next {
                window.end = Some(window.end.map_or(next, |end| end.min(next)));
            }
        }
        window
    }

    fn native_instruction_window(&self, offset: FileOffset) -> InstructionWindow {
        if self.interpretation.mode.is_none()
            && let Some(image) = &self.executable
            && image.is_linear_image()
            && image.machine == Machine::X86
            && let Some(end) = image.dos_stub.map(|stub| stub.newer_header)
            && offset >= image.slice.offset
            && offset < end
        {
            return InstructionWindow {
                start: image.slice.offset,
                end: Some(end),
                mode: Some(DecodeMode::X86_16),
                data: None,
            };
        }
        if let Some(image) = &self.executable
            && !image.macho_code_data.is_empty()
        {
            let spans = &image.macho_code_data;
            let index = spans.partition_point(|span| span.offset <= offset);
            let previous = index.checked_sub(1).map(|i| spans[i]);
            if let Some(span) = previous.filter(|span| span.contains(offset)) {
                return InstructionWindow {
                    start: span.offset,
                    end: span.end().ok(),
                    mode: None,
                    data: Some("Mach-O LC_DATA_IN_CODE"),
                };
            }
            return InstructionWindow {
                start: previous
                    .and_then(|span| span.end().ok())
                    .unwrap_or_default(),
                end: spans.get(index).map(|span| span.offset),
                mode: None,
                data: None,
            };
        }
        let spans = self.arm_instruction_mappings();
        let index = spans.partition_point(|span| span.range.offset <= offset);
        let previous = index.checked_sub(1).map(|i| spans[i]);
        if let Some(span) = previous.filter(|span| span.range.contains(offset)) {
            return InstructionWindow {
                start: span.range.offset,
                end: span.range.end().ok(),
                mode: span.kind.mode(),
                data: (span.kind == ArmMappingKind::Data).then_some("ELF $d mapping"),
            };
        }
        InstructionWindow {
            start: previous
                .and_then(|span| span.range.end().ok())
                .unwrap_or_default(),
            end: spans.get(index).map(|span| span.range.offset),
            mode: None,
            data: None,
        }
    }

    pub fn automatic_raw(&self) -> bool {
        self.revision.is_some()
            && !self.interpretation.raw
            && self.problem.is_none()
            && self.executable.is_none()
    }

    /// The decoder that metadata, symbols or raw defaults select when no
    /// decoder is chosen explicitly.
    pub fn inferred_mode(&self) -> Option<DecodeMode> {
        let inferred = self
            .executable
            .as_ref()
            .and_then(|image| match image.machine {
                Machine::X86 if image.bitness == 16 => Some(DecodeMode::X86_16),
                Machine::X86 => Some(DecodeMode::X86_32),
                Machine::X86_64 => Some(DecodeMode::X86_64),
                Machine::Arm => Some(match image.entry_mode {
                    Some(EntryMode::Thumb) => DecodeMode::Thumb,
                    Some(EntryMode::Arm) => DecodeMode::Arm,
                    None if image.entry.is_some_and(|entry| entry.get() & 1 != 0) => {
                        DecodeMode::Thumb
                    }
                    None => DecodeMode::Arm,
                }),
                Machine::Aarch64 => Some(DecodeMode::Aarch64),
                Machine::Thumb => Some(DecodeMode::Thumb),
                Machine::Other(_) => self.machine_decoder().map(DecodeMode::Contributed),
            });
        let mapped = self.map_code().map(|code| code.mode);
        self.symbol_mode.or(mapped).or(inferred).or_else(|| {
            self.automatic_raw().then(|| {
                self.raw_detected
                    .or_else(|| self.machine_decoder().map(DecodeMode::Contributed))
                    .or(self.raw_decode_default)
                    .unwrap_or(DecodeMode::X86_32)
            })
        })
    }

    /// Bytes of one address of the current decoder as the user reads and
    /// types it: the `unit=` of a contributed one, and 1 for every other one.
    pub(crate) fn address_unit(&self) -> u64 {
        self.contributed_mode().map_or(1, |known| known.unit.into())
    }

    /// Bytes of one address in a pointer that the program stores.
    pub(crate) fn pointer_unit(&self) -> u64 {
        self.contributed_mode()
            .map_or(1, |known| known.pointer_unit.into())
    }

    /// The current decoder, if an extension has it.
    fn contributed_mode(&self) -> Option<&crate::instructions::ContributedArchitecture> {
        let mode = self.interpretation.mode.or_else(|| self.inferred_mode());
        let Some(DecodeMode::Contributed(name)) = mode else {
            return None;
        };
        self.contributed.architecture(name)
    }

    /// The byte address of the first byte under the raw base, which the user
    /// gave in the addresses of the decoder.
    fn raw_base(&self) -> Option<VirtualAddress> {
        let base = self.interpretation.base?;
        // A product past the last address leaves no address for any byte.
        Some(VirtualAddress::new(
            base.get().saturating_mul(self.address_unit()),
        ))
    }

    pub fn context(&self) -> DecodeContext {
        let parsed = self.executable.as_ref();
        let mode = self.interpretation.mode.or_else(|| self.inferred_mode());
        let endian = self.interpretation.endian.unwrap_or_else(|| match mode {
            Some(DecodeMode::Aarch64) => {
                // A64 fetches are always little-endian, including in BE ELF.
                Endian::Little
            }
            Some(DecodeMode::Arm | DecodeMode::Thumb)
                if parsed.is_some_and(|image| image.arm_be8) =>
            {
                Endian::Little
            }
            _ => parsed.map_or(Endian::Little, |image| image.endian),
        });
        DecodeContext {
            mode,
            endian,
            cpu: mode.and_then(|mode| self.cpu_for(mode)),
            arm_revision: mode.and_then(|mode| self.arm_revision_for(mode)),
            base: self
                .raw_base()
                .or(parsed.and_then(|image| image.image_base))
                .unwrap_or_default(),
            overridden: self.interpretation.mode.is_some()
                || self.interpretation.endian.is_some()
                || mode.and_then(|mode| self.cpu_for(mode)).is_some()
                || mode.and_then(|mode| self.arm_revision_for(mode)).is_some()
                || self.interpretation.base.is_some()
                || self.interpretation.dos_com
                || self.interpretation.raw,
            raw: self.interpretation.raw || parsed.is_none(),
        }
    }

    /// Exclusive file-offset bound for addresses representable with a raw base.
    pub(crate) fn raw_addressable_end(&self) -> u64 {
        (u64::MAX - self.raw_base().unwrap_or_default().get()).saturating_add(1)
    }

    pub fn address_at(&self, offset: FileOffset) -> Result<(VirtualAddress, bool), Error> {
        self.address_at_with(offset, Executable::file_to_va)
    }

    fn address_at_with(
        &self,
        offset: FileOffset,
        map: impl Fn(&Executable, FileOffset) -> Result<VirtualAddress, formats::AddressError>,
    ) -> Result<(VirtualAddress, bool), Error> {
        if let Some(active) = self.active_map() {
            return Ok(match self.map_address(active, offset) {
                Some(address) => (VirtualAddress::new(address), true),
                None => (VirtualAddress::new(offset.get()), false),
            });
        }
        if let Some(image) = &self.executable {
            return Ok(match map(image, offset) {
                Ok(address) => (address, true),
                Err(_) => (VirtualAddress::new(offset.get()), false),
            });
        }
        let address = self
            .raw_base()
            .unwrap_or_default()
            .get()
            .checked_add(offset.get())
            .ok_or(Error::Unavailable(RAW_ADDRESS_OVERFLOW))?;
        Ok((VirtualAddress::new(address), true))
    }

    pub fn virtual_offset(&self, address: VirtualAddress, len: u64) -> Result<FileOffset, Error> {
        if let Some(active) = self.active_map() {
            return self.map_offset(active, address, len);
        }
        // The user chose a map that does not apply: say why, instead of
        // resolving the address some other way.
        if matches!(
            self.interpretation.map,
            crate::address_map::MapChoice::Selected(_)
        ) && let Some(problem) = self.maps.problem()
        {
            return Err(Error::Analysis(problem.to_owned()));
        }
        let offset = if let Some(image) = &self.executable {
            image.va_to_file(address).map_err(analysis_error)?
        } else {
            if !self.interpretation.raw
                && self.interpretation.mode.is_none()
                && self.interpretation.base.is_none()
            {
                // A map that stopped for this document is the likelier reason.
                return Err(Error::Analysis(self.maps.problem().map_or_else(
                    || "no virtual mapping; select a raw architecture/base explicitly".into(),
                    str::to_owned,
                )));
            }
            let offset = address
                .get()
                .checked_sub(self.context().base.get())
                .ok_or_else(|| {
                    Error::Analysis("virtual address precedes the explicit raw base".into())
                })?;
            FileOffset::new(offset)
        };
        check_target_offset(offset, len)
    }

    pub fn dotted_offset(&self, value: u64, len: u64) -> Result<FileOffset, Error> {
        if let Some(active) = self.active_map() {
            return self.map_offset(active, VirtualAddress::new(value), len);
        }
        let Some(image) = &self.executable else {
            let chosen = &self.interpretation;
            if chosen.base.is_none()
                && !matches!(chosen.map, crate::address_map::MapChoice::Selected(_))
                && self.maps.problem().is_none()
            {
                // Without addresses HIEW 8.63 reads the number as an offset.
                return check_target_offset(FileOffset::new(value), len);
            }
            let offset = self.virtual_offset(VirtualAddress::new(value), len);
            return offset.map_err(beyond_the_file);
        };
        let offset = image
            .file_view_offset_or_rva(value)
            .map_err(analysis_error)?;
        check_target_offset(offset, len).map_err(beyond_the_file)
    }

    pub fn section_offset(
        &self,
        cursor: FileOffset,
        value: u64,
        len: u64,
    ) -> Result<FileOffset, Error> {
        let image = self
            .executable
            .as_ref()
            .ok_or_else(|| analysis_error("No interpreted PE image"))?;
        let offset = image
            .pe_local_offset(cursor, value)
            .map_err(analysis_error)?
            .ok_or_else(|| analysis_error(formats::AddressError::OutsideSection))?;
        check_target_offset(offset, len)
    }

    pub(crate) fn branch_offset<S: ByteSource>(
        &self,
        document: &mut Document<S>,
        branch: BranchTarget,
    ) -> Result<FileOffset, Error> {
        let address = branch.address;
        let len = document.len();
        if let Some(active) = self.active_map() {
            return self.map_offset(active, address, len);
        }
        if self.shows_object_file() {
            let offset = check_target_offset(FileOffset::new(address.get()), len)?;
            if branch.mode == DecodeMode::Aarch64
                && let Some(problem) = self.aarch64_destination_problem(offset)
            {
                return Err(analysis_error(problem));
            }
            self.reject_marked_code_destination(offset)?;
            return Ok(offset);
        }
        if matches!(branch.mode, DecodeMode::Arm | DecodeMode::Thumb) {
            return self.arm_code_offset(document, address, branch.mode);
        }
        if branch.mode == DecodeMode::Aarch64 {
            let width = branch.mode.alignment();
            if !address.get().is_multiple_of(width as u64) {
                return Err(analysis_error("AArch64 code destination is misaligned"));
            }
            let offset = self
                .contiguous_virtual_span(address, width, len)
                .map_err(|error| analysis_error(format!("AArch64 code destination: {error}")))?;
            if let Some(problem) = self.aarch64_destination_problem(offset) {
                return Err(analysis_error(problem));
            }
            return Ok(offset);
        }
        if let Some(image) = &self.executable {
            let offset = image.file_view_offset(address).map_err(analysis_error)?;
            self.reject_marked_code_destination(offset)?;
            return check_target_offset(offset, len);
        }
        if !self.automatic_raw() {
            return self.virtual_offset(address, len);
        }
        check_target_offset(FileOffset::new(address.get()), len)
    }

    /// Whether a branch in a row without a virtual address shows where it
    /// leads. HIEW 8.63 does so in object files and after the last section of
    /// a PE file.
    fn shows_unmapped_branches(&self) -> bool {
        self.active_map().is_none()
            && self
                .executable
                .as_ref()
                .is_some_and(|image| image.netware.is_none())
    }

    /// The virtual address at the file offset that such a branch leads to.
    fn unmapped_target(
        &self,
        target: BranchTarget,
        map: impl Fn(&Executable, FileOffset) -> Result<VirtualAddress, formats::AddressError>,
    ) -> Option<VirtualAddress> {
        let image = self.executable.as_ref()?;
        map(image, FileOffset::new(target.address.get())).ok()
    }

    /// Whether a flat image has no file byte at an x86 branch destination: a
    /// zero-filled part of a section or no section at all.
    fn image_has_no_byte_at(&self, target: BranchTarget) -> bool {
        matches!(target.mode, DecodeMode::X86_32 | DecodeMode::X86_64)
            && self.active_map().is_none()
            && self.executable.as_ref().is_some_and(|image| {
                matches!(
                    image.file_view_offset(target.address),
                    Err(formats::AddressError::ZeroFill | formats::AddressError::Unmapped)
                )
            })
    }

    /// Whether a raw file has no byte at an x86 branch destination, using the
    /// mapping of [`Self::branch_offset`]. HIEW 8.63 was observed marking such
    /// branches on raw files only, so executable images keep their numbered
    /// destination and its precise follow error.
    fn raw_x86_destination_outside_file(&self, address: VirtualAddress, len: u64) -> bool {
        if let Some(active) = self.active_map() {
            return self.map_offset(active, address, len).is_err();
        }
        if self.executable.is_some() {
            return false;
        }
        if !self.automatic_raw() {
            return self.virtual_offset(address, len).is_err();
        }
        check_target_offset(FileOffset::new(address.get()), len).is_err()
    }

    fn aarch64_destination_problem(&self, offset: FileOffset) -> Option<&'static str> {
        let window = self.instruction_window(offset);
        if window.data.is_some()
            || window.end.is_some_and(|end| {
                end.get() - offset.get() < DecodeMode::Aarch64.alignment() as u64
            })
        {
            return Some("AArch64 code destination intersects marked data");
        }
        if window.mode.is_none() && self.arm_instruction_mappings_incomplete() {
            return Some("AArch64 code destination has no verified ELF instruction mapping");
        }
        None
    }

    fn reject_marked_code_destination(&self, offset: FileOffset) -> Result<(), Error> {
        if self.instruction_window(offset).data.is_some() {
            return Err(analysis_error("Code destination points into marked data"));
        }
        Ok(())
    }

    pub fn operand_offset(&self, address: VirtualAddress, len: u64) -> Result<FileOffset, Error> {
        let offset = self.virtual_offset(address, len)?;
        // A map of an extension resolves each address to one byte. The byte can
        // have another address in view, that of a mirror.
        if self.active_map().is_some() {
            return Ok(offset);
        }
        if self.address_at(offset)? != (address, true) {
            return Err(analysis_error(
                "operand address has an ambiguous file mapping",
            ));
        }
        Ok(offset)
    }

    /// The byte order of the words that code loads. The instructions of
    /// AArch64 and of a BE8 image are little-endian in a big-endian file too.
    fn data_endian(&self, code: Endian) -> Endian {
        if self.interpretation.endian.is_some() || self.interpretation.raw {
            return code;
        }
        self.executable.as_ref().map_or(code, |image| image.endian)
    }

    /// `width` bytes at `address` in the data byte order, when each one has
    /// a checked file offset directly after the previous one.
    fn loaded_value<S: ByteSource>(
        &self,
        document: &mut Document<S>,
        address: VirtualAddress,
        width: u8,
        endian: Endian,
    ) -> Option<LoadedValue> {
        let count = usize::from(width).min(8);
        let len = document.len();
        let first = self.operand_offset(address, len).ok()?;
        for index in 1..count as u64 {
            let next = VirtualAddress::new(address.get().checked_add(index)?);
            if self.operand_offset(next, len).ok()?.get() != first.get().checked_add(index)? {
                return None;
            }
        }
        let mut bytes = [0; 8];
        if document.read_at(first, &mut bytes[..count]).ok()? != count {
            return None;
        }
        let bytes = &bytes[..count];
        let value = match endian {
            Endian::Little => bytes
                .iter()
                .rev()
                .fold(0, |value, &byte| value << 8 | u64::from(byte)),
            Endian::Big => bytes
                .iter()
                .fold(0, |value, &byte| value << 8 | u64::from(byte)),
        };
        Some(LoadedValue { width, value })
    }

    pub fn has_macho_loader_pointers(&self) -> bool {
        self.executable
            .as_ref()
            .is_some_and(|image| image.mach_o_dyld.pointer_fixups)
    }

    pub(crate) fn active_dos_code_segment(&self, generation: u64) -> Option<u16> {
        let image = self.executable.as_ref()?;
        if image.format == BinaryFormat::Com {
            return Some(0);
        }
        let dos = image.dos?;
        Some(
            self.interpretation
                .dos_code_segment
                .filter(|&(_, established)| generation != u64::MAX && established == generation)
                .map_or(dos.entry.segment, |(segment, _)| segment),
        )
    }

    fn dos_far_destination(
        &self,
        start: FileOffset,
        length: usize,
        branch: X86FarBranch,
        len: u64,
    ) -> Result<DosAddress, &'static str> {
        let image = self
            .executable
            .as_ref()
            .ok_or("far branch requires a known segment mapping")?;
        image.verify_dos_branch_span(start, length, Some(branch.segment_byte))?;
        self.checked_dos_target(branch.segment, branch.offset, len)
    }

    fn dos_branch_slot<S: ByteSource>(
        &self,
        document: &mut Document<S>,
        instruction_offset: FileOffset,
        instruction_length: usize,
        segment: u16,
        slot: X86CsBranchSlot,
    ) -> Result<BranchSlot<DosAddress>, &'static str> {
        let image = self
            .executable
            .as_ref()
            .ok_or("indirect branch requires a known DOS segment mapping")?;
        image.verify_dos_branch_span(instruction_offset, instruction_length, None)?;
        let width = slot.offset_width + if slot.far { 2 } else { 0 };
        if slot
            .offset
            .checked_add(width as u64)
            .is_none_or(|end| end > 0x10000)
        {
            return Err("DOS branch pointer exceeds the code segment");
        }
        let address = DosAddress {
            segment,
            offset: slot.offset as u16,
        }
        .linear();
        let location = self
            .contiguous_virtual_span(address, width, document.len())
            .map_err(|_| "DOS branch pointer is not fully backed by the load module")?;
        let target = image
            .verify_dos_branch_span(location, width, slot.far.then_some(slot.offset_width))
            .map_err(Error::Unavailable)
            .and_then(|()| {
                let mut bytes = [0; 6];
                if document.read_at(location, &mut bytes[..width])? != width {
                    return Err(std::io::Error::new(
                        std::io::ErrorKind::UnexpectedEof,
                        "DOS branch pointer is truncated",
                    )
                    .into());
                }
                let target_segment = if slot.far {
                    u16::from_le_bytes([bytes[slot.offset_width], bytes[slot.offset_width + 1]])
                } else {
                    segment
                };
                bytes[slot.offset_width..].fill(0);
                let offset = u32::from_le_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]);
                self.checked_dos_target(target_segment, offset, document.len())
                    .map_err(Error::Unavailable)
            });
        Ok(BranchSlot {
            operand: AddressOperand::Indirect {
                slot: address,
                width,
            },
            target,
        })
    }

    pub(crate) fn dos_branch_slot_reference<S: ByteSource>(
        &self,
        document: &mut Document<S>,
        instruction_offset: FileOffset,
        instruction_length: usize,
        segment: u16,
        slot: X86CsBranchSlot,
        target: VirtualAddress,
    ) -> Result<Option<ReferenceKind>, Error> {
        let Ok(slot) = self.dos_branch_slot(
            document,
            instruction_offset,
            instruction_length,
            segment,
            slot,
        ) else {
            return Ok(None);
        };
        slot.reference_kind(target, DosAddress::linear)
    }

    fn ne_branch_slot<S: ByteSource>(
        image: &Executable,
        document: &mut Document<S>,
        instruction: FileRange,
        segment: u16,
        slot: X86CsBranchSlot,
    ) -> Result<BranchSlot<VirtualAddress>, &'static str> {
        let width = slot.offset_width + if slot.far { 2 } else { 0 };
        let (address, range) = image.ne_cs_slot(segment, instruction, slot.offset, width)?;
        let destination = if slot.far {
            image
                .ne_internal_far_target(segment, range, range)
                .ok_or(Error::Unavailable(
                    "NE far pointer has no unique file-backed internal fixup",
                ))
        } else {
            image
                .ne_near_slot_fixup(segment, range)
                .map_err(Error::Unavailable)
                .and_then(|fixup| {
                    let target = if let Some(target) = fixup {
                        target
                    } else {
                        let mut bytes = [0; 4];
                        if document.read_at(range.offset, &mut bytes[..width])? != width {
                            return Err(std::io::Error::new(
                                std::io::ErrorKind::UnexpectedEof,
                                "NE near branch pointer is truncated",
                            )
                            .into());
                        }
                        NeAddress {
                            segment,
                            offset: u32::from_le_bytes(bytes).try_into().map_err(|_| {
                                Error::Unavailable("NE near branch offset exceeds 16 bits")
                            })?,
                        }
                    };
                    image.ne_code_target(target).ok_or(Error::Unavailable(
                        "NE near branch destination has no unambiguous file backing",
                    ))
                })
        };
        Ok(BranchSlot {
            operand: AddressOperand::Indirect {
                slot: address.packed(),
                width,
            },
            target: destination,
        })
    }

    pub(crate) fn ne_branch_slot_reference<S: ByteSource>(
        image: &Executable,
        document: &mut Document<S>,
        instruction: FileRange,
        segment: u16,
        slot: X86CsBranchSlot,
        target: NeAddress,
    ) -> Result<Option<ReferenceKind>, Error> {
        let Ok(slot) = Self::ne_branch_slot(image, document, instruction, segment, slot) else {
            return Ok(None);
        };
        slot.reference_kind(target.packed(), std::convert::identity)
    }

    fn checked_dos_target(
        &self,
        segment: u16,
        offset: u32,
        len: u64,
    ) -> Result<DosAddress, &'static str> {
        let target = DosAddress {
            segment,
            offset: u16::try_from(offset).map_err(|_| "DOS branch offset exceeds 16 bits")?,
        };
        self.operand_offset(target.linear(), len)
            .map_err(|_| "DOS branch destination is outside the backed load module")?;
        Ok(target)
    }

    pub(crate) fn follow_indirect_destination<S: ByteSource>(
        &mut self,
        document: &mut Document<S>,
        slot: VirtualAddress,
        width: usize,
        mode: DecodeMode,
        source: (&DecodedInstruction, FileOffset),
    ) -> Result<(BranchTarget, FileOffset), Error> {
        if self.has_macho_loader_pointers() {
            self.branch_pointer_span(slot, width, mode, document.len())?;
            self.load_reference_relocations(document)?;
        }
        if self.pe_import_spans.is_none()
            && let Some(image) = &self.executable
            && image.pe_imports.requires_slot_check()
        {
            self.branch_pointer_span(slot, width, mode, document.len())?;
            self.load_pe_import_spans(document)?;
        }
        self.load_elf_branch_pointers(document)?;
        self.indirect_destination(
            document,
            slot,
            width,
            mode,
            true,
            BranchInstruction::decoded(source.0, source.1),
        )
    }

    pub(crate) fn indirect_reference_matches<S: ByteSource>(
        &self,
        document: &mut Document<S>,
        operand: AddressOperand,
        mode: DecodeMode,
        source: BranchInstruction,
        target: VirtualAddress,
    ) -> Result<bool, Error> {
        let AddressOperand::Indirect { slot, width } = operand else {
            return Ok(false);
        };
        match self.indirect_destination(document, slot, width, mode, true, source) {
            Ok((branch, _)) => Ok(branch.address == target),
            Err(error @ Error::Io(_)) => Err(error),
            Err(_) => Ok(false),
        }
    }

    fn linear_indirect_operand(
        &self,
        image: &Executable,
        operand: AddressOperand,
        mode: DecodeMode,
        instruction: BranchInstruction,
        len: u64,
    ) -> Option<AddressOperand> {
        let AddressOperand::Indirect { mut slot, width: 4 } = operand else {
            return None;
        };
        if mode != DecodeMode::X86_32 {
            return None;
        }
        let mut unchanged = instruction.range;
        if instruction.trailing_dword_address && unchanged.len > 4 {
            let field = FileRange {
                offset: FileOffset::new(unchanged.end().ok()?.get() - 4),
                len: 4,
            };
            if let Some(address) = image.linear_pointer(field) {
                slot = address;
                unchanged.len -= 4;
            }
        }
        if !image.linear_code_unchanged(unchanged) {
            return None;
        }
        self.branch_pointer_span(slot, 4, mode, len).ok()?;
        Some(AddressOperand::Indirect { slot, width: 4 })
    }

    /// What the loader makes of the four-byte address of a memory operand.
    fn loader_operand(
        image: &Executable,
        instruction: &DecodedInstruction,
        offset: FileOffset,
    ) -> LoaderOperand {
        let behind = instruction.x86_displacement_bytes + instruction.x86_immediate_bytes;
        let Some(at) = instruction.length.checked_sub(behind) else {
            return LoaderOperand::Unknown;
        };
        let field = FileRange {
            offset: FileOffset::new(offset.get().saturating_add(at as u64)),
            len: instruction.x86_displacement_bytes as u64,
        };
        if image.linear_code_unchanged(field) {
            return LoaderOperand::Stored;
        }
        image
            .linear_pointer(field)
            .map_or(LoaderOperand::Unknown, LoaderOperand::Fixed)
    }

    pub(crate) fn linear_slot_reference<S: ByteSource>(
        &self,
        document: &mut Document<S>,
        operand: AddressOperand,
        mode: DecodeMode,
        instruction: BranchInstruction,
        target: VirtualAddress,
    ) -> Result<Option<ReferenceKind>, Error> {
        let Some(image) = self
            .executable
            .as_ref()
            .filter(|image| image.is_linear_image())
        else {
            return Ok(None);
        };
        let Some(AddressOperand::Indirect { slot, width }) =
            self.linear_indirect_operand(image, operand, mode, instruction, document.len())
        else {
            return Ok(None);
        };
        if slot == target {
            return Ok(Some(ReferenceKind::AbsoluteMemory));
        }
        match self.indirect_destination(document, slot, width, mode, true, instruction) {
            Ok((branch, _)) => Ok((branch.address == target).then_some(ReferenceKind::Branch)),
            Err(error @ Error::Io(_)) => Err(error),
            Err(_) => Ok(None),
        }
    }

    fn indirect_destination<S: ByteSource>(
        &self,
        document: &mut Document<S>,
        slot: VirtualAddress,
        width: usize,
        mode: DecodeMode,
        resolve_loader: bool,
        instruction: BranchInstruction,
    ) -> Result<(BranchTarget, FileOffset), Error> {
        if !matches!(width, 2 | 4 | 8) {
            return Err(analysis_error("unsupported indirect pointer width"));
        }
        let source = instruction.range;
        let len = document.len();
        let start = self.branch_pointer_span(slot, width, mode, len)?;
        if let Some(image) = &self.executable
            && image.pe_imports.requires_slot_check()
        {
            let spans = self
                .pe_import_spans
                .as_ref()
                .ok_or_else(|| analysis_error("PE import slots are checked on follow"))?
                .as_ref()
                .map_err(analysis_error)?;
            if pe_import_overlaps(
                spans,
                image.slice.offset,
                FileRange {
                    offset: start,
                    len: width as u64,
                },
            ) {
                return Err(analysis_error(
                    "PE import slot destination requires runtime loader state",
                ));
            }
            if pe_import_overlaps(spans, image.slice.offset, source) {
                return Err(analysis_error(
                    "PE import slot overlaps the branch instruction",
                ));
            }
        }
        if matches!(mode, DecodeMode::Arm | DecodeMode::Thumb) {
            if width != 4 {
                return Err(analysis_error("an ARM literal pointer requires one word"));
            }
            return self.arm_literal_destination(document, slot, start, resolve_loader, source);
        }
        let value = if let Some(image) = &self.executable
            && image.is_linear_image()
        {
            let value = image
                .linear_pointer(FileRange {
                    offset: start,
                    len: width as u64,
                })
                .ok_or_else(|| analysis_error("LE/LX slot lacks a checked local 32-bit fixup"))?;
            RelocatedValue::Preferred(value)
        } else if let Some(image) = &self.executable
            && image.mach_o_dyld.pointer_fixups
        {
            self.macho_branch_pointer(image, start, width)?
        } else if let Some(image) = &self.executable
            && image.elf_dynamic.is_some()
        {
            self.elf_branch_pointer_value(image, slot, width, resolve_loader)?
        } else if let Some(image) = &self.executable
            && image.uses_coff_base_relocations()
            && mode.is_x86()
        {
            let address_field = (mode == DecodeMode::X86_32 && instruction.trailing_dword_address)
                .then(|| source.end().ok()?.get().checked_sub(4).map(FileOffset::new))
                .flatten()
                .filter(|offset| *offset > source.offset)
                .map(|offset| FileRange { offset, len: 4 });
            coff_branch_pointer(
                image,
                source,
                address_field,
                FileRange {
                    offset: start,
                    len: width as u64,
                },
                true,
            )?
        } else {
            RelocatedValue::Stored
        };
        let address = match value {
            RelocatedValue::Stored => {
                let mut bytes = [0; 8];
                if document.read_at(start, &mut bytes[..width])? != width {
                    return Err(analysis_error("indirect pointer is truncated"));
                }
                if self.executable.as_ref().is_some_and(|image| {
                    image.mach_o_dyld.pointer_fixups && image.endian == Endian::Big
                }) {
                    bytes[..width].reverse();
                }
                VirtualAddress::new(u64::from_le_bytes(bytes))
            }
            RelocatedValue::Preferred(address) => address,
            RelocatedValue::AuthenticatedPreferred(_) => {
                return Err(analysis_error(
                    "Mach-O authenticated pointer only has a preferred file target",
                ));
            }
            RelocatedValue::RelativePreferred(_) => {
                return Err(analysis_error(
                    "a relative displacement does not encode a pointer",
                ));
            }
            RelocatedValue::File(_) => {
                return Err(analysis_error("a file-only fixup has no virtual target"));
            }
            RelocatedValue::RuntimeDependent => {
                return Err(analysis_error(
                    "ELF pointer destination requires runtime loader state",
                ));
            }
        };
        let offset = self.operand_offset(address, len)?;
        self.reject_marked_code_destination(offset)?;
        if self.executable.as_ref().is_some_and(|image| {
            image.is_linear_image()
                && !image
                    .regions
                    .iter()
                    .any(|region| region.executable && region.file.contains(offset))
        }) {
            return Err(analysis_error(
                "LE/LX slot destination is outside executable storage",
            ));
        }
        Ok((BranchTarget { address, mode }, offset))
    }

    fn arm_literal_destination<S: ByteSource>(
        &self,
        document: &mut Document<S>,
        slot: VirtualAddress,
        start: FileOffset,
        resolve_loader: bool,
        source: FileRange,
    ) -> Result<(BranchTarget, FileOffset), Error> {
        if !slot.get().is_multiple_of(4) {
            return Err(analysis_error(
                "ARM literal pointer slot is not word-aligned",
            ));
        }
        let (endian, value) = if let Some(image) = &self.executable {
            let value = match (image.format, image.machine) {
                (BinaryFormat::Elf32, Machine::Arm) => {
                    match (elf_file_type(image), image.elf_dynamic.is_some()) {
                        (Some(2 | 3), true) => {
                            self.elf_branch_pointer_value(image, slot, 4, resolve_loader)?
                        }
                        (Some(2), false) => RelocatedValue::Stored,
                        _ => {
                            return Err(analysis_error(
                                "ARM literal pointer requires a resolved loader value",
                            ));
                        }
                    }
                }
                (BinaryFormat::MachO32, Machine::Arm) if image.mach_o_dyld.pointer_fixups => {
                    self.macho_branch_pointer(image, start, 4)?
                }
                _ if image.is_arm_coff_image() => coff_branch_pointer(
                    image,
                    source,
                    None,
                    FileRange {
                        offset: start,
                        len: 4,
                    },
                    false,
                )?,
                _ => {
                    return Err(analysis_error(
                        "ARM literal pointer requires a resolved loader value",
                    ));
                }
            };
            (image.endian, value)
        } else {
            (self.context().endian, RelocatedValue::Stored)
        };
        let pointer = match value {
            RelocatedValue::Stored => {
                let mut bytes = [0; 4];
                if document.read_at(start, &mut bytes)? != bytes.len() {
                    return Err(analysis_error("ARM literal pointer is truncated"));
                }
                match endian {
                    Endian::Little => u32::from_le_bytes(bytes),
                    Endian::Big => u32::from_be_bytes(bytes),
                }
            }
            RelocatedValue::Preferred(address) => u32::try_from(address.get())
                .map_err(|_| analysis_error("ARM literal pointer exceeds 32 bits"))?,
            RelocatedValue::AuthenticatedPreferred(_)
            | RelocatedValue::RelativePreferred(_)
            | RelocatedValue::File(_)
            | RelocatedValue::RuntimeDependent => {
                return Err(analysis_error(
                    "ARM literal pointer destination requires runtime loader state",
                ));
            }
        };
        if pointer & 1 == 0
            && self
                .executable
                .as_ref()
                .is_some_and(|image| image.is_arm_coff_image() && image.machine == Machine::Thumb)
        {
            return Err(analysis_error(
                "the ARM COFF code pointer lacks its required Thumb state bit",
            ));
        }
        let (mode, address) = match pointer & 3 {
            0 => (DecodeMode::Arm, pointer),
            1 | 3 => (DecodeMode::Thumb, pointer & !1),
            _ => {
                return Err(analysis_error(
                    "ARM literal pointer has a misaligned ARM target",
                ));
            }
        };
        let address = VirtualAddress::new(u64::from(address));
        let offset = self.arm_code_offset(document, address, mode)?;
        if self.executable.as_ref().is_some_and(|image| {
            image.is_arm_coff_image()
                && !image
                    .regions
                    .iter()
                    .any(|region| region.executable && region.file.contains(offset))
        }) {
            return Err(analysis_error(
                "ARM COFF literal pointer has a non-executable target",
            ));
        }
        Ok((BranchTarget { address, mode }, offset))
    }

    fn elf_branch_pointer_value(
        &self,
        image: &Executable,
        slot: VirtualAddress,
        width: usize,
        resolve_loader: bool,
    ) -> Result<RelocatedValue, Error> {
        if !resolve_loader {
            return Err(analysis_error(
                "ELF pointer relocation is checked on follow",
            ));
        }
        let pointers = self
            .elf_branch_pointers
            .as_ref()
            .ok_or_else(|| analysis_error("ELF pointer relocation metadata is unavailable"))?
            .as_ref()
            .map_err(analysis_error)?;
        match pointers.at(slot, width).map_err(analysis_error)? {
            Some(relocation) => Ok(relocation),
            None if elf_file_type(image) == Some(2) => Ok(RelocatedValue::Stored),
            None => Err(analysis_error(
                "indirect branch requires a proven ELF pointer relocation",
            )),
        }
    }

    fn macho_branch_pointer(
        &self,
        image: &Executable,
        slot: FileOffset,
        width: usize,
    ) -> Result<RelocatedValue, Error> {
        if !self.loader_relocations_loaded {
            return Err(analysis_error(
                "Mach-O pointer relocation is checked on follow",
            ));
        }
        if image.pointer_relocations_incomplete {
            return Err(analysis_error(
                "Mach-O pointer relocation metadata is incomplete or conflicting",
            ));
        }
        let relocations = &image.pointer_relocations;
        let index = relocations.partition_point(|entry| entry.source.offset < slot);
        relocations
            .get(index)
            .filter(|entry| entry.source.offset == slot && entry.source.len == width as u64)
            .map(|entry| entry.value)
            .ok_or_else(|| {
                analysis_error(
                    "Mach-O pointer lacks a checked rebase or requires runtime loader state",
                )
            })
    }

    pub(crate) fn arm_code_offset<S: ByteSource>(
        &self,
        document: &mut Document<S>,
        address: VirtualAddress,
        mode: DecodeMode,
    ) -> Result<FileOffset, Error> {
        let len = document.len();
        let start = self.arm_code_span(address, mode, mode.alignment(), len)?;
        if mode == DecodeMode::Thumb {
            let mut first = [0; 2];
            if document.read_at(start, &mut first)? != first.len() {
                return Err(analysis_error(
                    "Thumb code destination halfword is truncated",
                ));
            }
            let halfword = match self.context().endian {
                Endian::Little => u16::from_le_bytes(first),
                Endian::Big => u16::from_be_bytes(first),
            };
            let width = thumb_encoded_width(halfword, self.arm_revision_for(mode));
            if width == 4 {
                self.arm_code_span(address, mode, width, len)?;
            }
        }
        Ok(start)
    }

    pub(crate) fn arm_code_span(
        &self,
        address: VirtualAddress,
        mode: DecodeMode,
        width: usize,
        len: u64,
    ) -> Result<FileOffset, Error> {
        let label = if mode == DecodeMode::Thumb {
            "Thumb"
        } else {
            "ARM"
        };
        if !address.get().is_multiple_of(mode.alignment() as u64) {
            return Err(analysis_error(format!(
                "{label} code destination is misaligned"
            )));
        }
        if !arm32_span_fits(address, width) {
            return Err(analysis_error(format!(
                "{label} code destination exceeds the 32-bit address space"
            )));
        }
        let offset = self
            .contiguous_virtual_span(address, width, len)
            .map_err(|error| analysis_error(format!("{label} code destination: {error}")))?;
        let mapping = self.instruction_window(offset);
        if mapping.data.is_some()
            || mapping.mode.is_some_and(|hint| hint != mode)
            || mapping
                .end
                .is_some_and(|end| end.get() - offset.get() < width as u64)
        {
            return Err(analysis_error(format!(
                "{label} code destination disagrees with the code mapping"
            )));
        }
        Ok(offset)
    }

    pub(crate) fn branch_pointer_span(
        &self,
        slot: VirtualAddress,
        width: usize,
        mode: DecodeMode,
        len: u64,
    ) -> Result<FileOffset, Error> {
        if mode == DecodeMode::X86_32 && !x86_flat_span_fits(mode, slot, width) {
            return Err(analysis_error(
                "indirect pointer exceeds the 32-bit address space",
            ));
        }
        if matches!(mode, DecodeMode::Arm | DecodeMode::Thumb) && !arm32_span_fits(slot, width) {
            return Err(analysis_error(
                "ARM literal pointer exceeds the 32-bit address space",
            ));
        }
        self.contiguous_virtual_span(slot, width, len)
    }

    fn contiguous_virtual_span(
        &self,
        address: VirtualAddress,
        width: usize,
        len: u64,
    ) -> Result<FileOffset, Error> {
        let start = self.operand_offset(address, len)?;
        for index in 1..width as u64 {
            let byte_address = address
                .get()
                .checked_add(index)
                .map(VirtualAddress::new)
                .ok_or_else(|| analysis_error("virtual span address overflow"))?;
            let offset = self.operand_offset(byte_address, len)?;
            if start.get().checked_add(index) != Some(offset.get()) {
                return Err(analysis_error(
                    "virtual span has a noncontiguous file mapping",
                ));
            }
        }
        Ok(start)
    }

    pub fn entry_offset(&self, len: u64) -> Result<FileOffset, Error> {
        if let Some(active) = self.active_map() {
            let entry = active.map.entry().ok_or_else(|| {
                analysis_error(format!(
                    "the address map of {} names no entry vector",
                    active.space.label()
                ))
            })?;
            return self.map_offset(active, VirtualAddress::new(entry.address), len);
        }
        let image = self
            .executable
            .as_ref()
            .ok_or_else(|| Error::Analysis("no executable entry point is available".into()))?;
        let mut entry = image.entry.ok_or_else(|| {
            Error::Analysis("this image declares no supported entry point".into())
        })?;
        // A thread PC is a register value, with its mode supplied separately
        // by CPSR. Do not silently turn a malformed register into another VA.
        if let Some(mode) = image.entry_mode {
            let mask = match mode {
                EntryMode::Arm => 3,
                EntryMode::Thumb => 1,
            };
            if entry.get() & mask != 0 {
                return Err(analysis_error(
                    "thread entry PC is misaligned for its execution state",
                ));
            }
        } else if matches!(image.machine, Machine::Arm | Machine::Thumb) {
            // ARM ELF/PE/TE entry pointers may carry the Thumb-state bit. This
            // is not a byte to skip, nor a rule for user-entered arbitrary VAs.
            entry = VirtualAddress::new(entry.get() & !1);
        } else if matches!(image.machine, Machine::Other(_))
            && let Some((address, _)) = self.contributed.code_pointer(entry)
        {
            entry = address;
        }
        let offset = image.unique_va_to_file(entry).map_err(analysis_error)?;
        check_target_offset(offset, len)
    }

    pub fn select_slice<S: ByteSource>(
        &mut self,
        document: &mut Document<S>,
        index: usize,
    ) -> Result<FileOffset, Error> {
        let image = formats::inspect(document, Some(index))
            .map_err(analysis_error)?
            .ok_or_else(|| {
                Error::Analysis("the document is not a universal Mach-O container".into())
            })?;
        let offset = image.slice.offset;
        self.interpretation.slice = Some(index);
        self.interpretation.raw = false;
        self.interpretation.dos_com = false;
        self.interpretation.base = None;
        self.invalidate();
        self.executable = Some(image);
        self.bind_machine();
        self.revision = document.revision().ok();
        Ok(offset)
    }

    pub fn rows<S: ByteSource>(
        &mut self,
        document: &mut Document<S>,
        start: FileOffset,
        limit: usize,
        group_padding: bool,
        file_view: bool,
        end: Option<RowEnd<'_>>,
    ) -> Result<Vec<CodeRow>, Error> {
        let stop_before = end.map(|bound| bound.offset);
        if limit > MAX_CODE_ROWS {
            return Err(Error::LimitExceeded {
                resource: "code viewport rows",
                limit: MAX_CODE_ROWS,
            });
        }
        self.refresh_code(document);
        let start = if end.is_none() {
            self.header_row_start(start).unwrap_or(start)
        } else {
            start
        };
        if start.get() >= document.len() || limit == 0 {
            return Ok(Vec::new());
        }
        if let Some(DecodeMode::Contributed(name)) = self.context().mode {
            return self.contributed_rows(document, start, limit, stop_before, name, file_view);
        }
        let context = self.context();
        let default_mode = context.mode.ok_or_else(|| {
            Error::Analysis(
                "select an instruction architecture; no supported ISA was inferred".into(),
            )
        })?;
        let netware = self
            .executable
            .as_ref()
            .is_some_and(|image| image.netware.is_some());
        let mut rows = Vec::with_capacity(limit);
        let mut offset = start;
        let target_count = self.jump_table.target_keys().len();
        let mut keys = Vec::with_capacity(target_count);
        // The rows of x86 branches with a known destination, with their slots.
        let mut slots = Vec::new();
        let map_address = Executable::file_view_va;
        let raw_end = (self.executable.is_none() && self.active_map().is_none())
            .then(|| self.raw_addressable_end());
        let mut previous_mapping = None;
        let mut thumb_state = None;
        let mut next_thumb_address = None;
        let mut reported_unknown_thumb_it = false;
        let mut rows_without_it = 0_u8;
        let mut it_free = None;
        for _ in 0..limit {
            let mapping = self.instruction_window(offset);
            let mode = mapping.mode.unwrap_or(default_mode);
            let profile = self.instruction_profile(mode);
            let raw_overflow = raw_end.is_some_and(|end| offset.get() >= end);
            let data_reason = mapping
                .data
                .or(raw_overflow.then_some(RAW_ADDRESS_OVERFLOW));
            // An extension's map shows bytes outside it as data.
            let unmapped = self
                .active_map()
                .filter(|active| self.map_address(active, offset).is_none())
                .map(|active| Self::unmapped_reason(active, offset));
            let data = data_reason.is_some() || unmapped.is_some();
            let thumb = !data
                && mode == DecodeMode::Thumb
                && !ArmRevision::lacks(profile.arm_revision, ArmRevision::V6T2);
            if previous_mapping != Some(mapping) {
                thumb_state = if thumb {
                    self.thumb_it_at(document, offset, map_address, context.endian, mapping)?
                } else {
                    None
                };
                next_thumb_address = None;
                reported_unknown_thumb_it = false;
                previous_mapping = Some(mapping);
            }
            let (address, mapped) = if raw_overflow {
                (VirtualAddress::new(offset.get()), false)
            } else {
                self.address_at_with(offset, map_address)?
            };
            let mut ambiguous_source = false;
            let mut ambiguous_continuation = false;
            let mut buffer = [0u8; MAX_ROW_BYTES];
            let header_room = if data { self.header_room(offset) } else { None };
            let default_len = if data { 4 } else { mode.max_instruction_len() };
            let mut read_len = header_room
                .unwrap_or(default_len.min(MAX_INSTRUCTION_BYTES))
                .min(buffer.len());
            if let Some(end) = mapping.end {
                read_len = read_len.min((end.get() - offset.get()).min(read_len as u64) as usize);
            }
            if let Some(active) = self.active_map().filter(|_| header_room.is_none()) {
                // A row stays inside one range of the map, or outside all.
                let room = if unmapped.is_some() {
                    active
                        .map
                        .next_mapped_offset(offset.get())
                        .map(|next| next - offset.get())
                } else {
                    active.map.room(address.get())
                };
                if let Some(room) = room {
                    read_len = read_len.min(room.min(read_len as u64) as usize).max(1);
                }
            } else if let Some(image) = self.executable.as_ref().filter(|_| header_room.is_none()) {
                ambiguous_source =
                    !mapped && map_address(image, offset) == Err(formats::AddressError::Ambiguous);
                // Decode only a contiguous VA span. File-adjacent regions can
                // describe unrelated virtual memory or ambiguous mappings.
                for byte in 1..read_len {
                    let contiguous = offset.get().checked_add(byte as u64).is_some_and(|file| {
                        let next = map_address(image, FileOffset::new(file));
                        if mapped {
                            ambiguous_continuation = next == Err(formats::AddressError::Ambiguous);
                            address
                                .get()
                                .checked_add(byte as u64)
                                .is_some_and(|va| next == Ok(VirtualAddress::new(va)))
                        } else {
                            next.is_err()
                        }
                    });
                    if !contiguous {
                        read_len = byte;
                        break;
                    }
                }
            }
            let segmented = self.executable.as_ref().filter(|image| {
                image.dos.is_some()
                    || image.ne.is_some()
                    || image.format == BinaryFormat::Com && mode == DecodeMode::X86_16
            });
            let is_segmented = segmented.is_some();
            let dos_segment = self.active_dos_code_segment(document.generation());
            let segment_ip = segmented
                .filter(|_| mapped && mode == DecodeMode::X86_16)
                .and_then(|_| {
                    // A resolved DOS far jump establishes CS for its revision.
                    // NE instead supplies the ordinal for every mapped byte.
                    let base = if let Some(segment) = dos_segment {
                        u64::from(segment) * 16
                    } else {
                        let ne = NeAddress::from_packed(address)?;
                        NeAddress { offset: 0, ..ne }.packed().get()
                    };
                    let ip = u16::try_from(address.get().checked_sub(base)?).ok()?;
                    Some((base, u64::from(ip)))
                });
            if let Some((_, ip)) = segment_ip {
                read_len = read_len.min((0x10000 - ip) as usize);
            }
            // A row can span the old top. In that case the decoder still
            // needs its usual full input, subject to the mapping limits above.
            let count = if let Some(bytes) = end.and_then(|bound| bound.bytes_at(offset, read_len))
            {
                buffer[..read_len].copy_from_slice(bytes);
                read_len
            } else {
                document.read_at(offset, &mut buffer[..read_len])?
            };
            let decode_address = segment_ip.map_or(address, |(_, ip)| VirtualAddress::new(ip));
            if count == 0 {
                break;
            }
            let thumb_boundary = thumb && mapping.thumb_aligned(offset, address, mapped);
            if !thumb_boundary || next_thumb_address.is_some_and(|next| next != address.get()) {
                thumb_state = None;
            }
            if thumb_boundary
                && thumb_state.is_none()
                && let Some(&(cached_address, state)) = self.thumb_boundaries.get(&offset)
                && cached_address == address
            {
                thumb_state = Some(state);
            }
            if thumb_boundary
                && it_free
                    .get_or_insert_with(|| {
                        let end = (limit as u64).saturating_mul(buffer.len() as u64);
                        let end = FileOffset::new(start.get().saturating_add(end));
                        self.it_free_starts(document.len(), start, end)
                    })
                    .contains(offset)
            {
                thumb_state = Some(ThumbItState::default());
            }
            let state_at_row = thumb_state;
            let place = match mode {
                DecodeMode::Arm | DecodeMode::Thumb => {
                    CodePlace::new(address, self.code_origin(address))
                }
                _ => decode_address.into(),
            };
            let mut instruction = if header_room.is_some()
                && let Some((image, headers)) = self.decode_headers()
                && let Some(description) = headers.row_description(image, offset)
            {
                crate::instructions::structured_data(&buffer[..count], address, &description)
            } else if let Some(reason) = data_reason {
                mapped_data(&buffer[..count], address, reason)
            } else if let Some(reason) = &unmapped {
                mapped_data(&buffer[..count], address, reason)
            } else if thumb_boundary {
                decode_thumb_with_it(
                    &buffer[..count],
                    place,
                    context.endian,
                    profile.arm_revision,
                    profile.cpu,
                    &mut thumb_state,
                )
            } else if let Some(instruction) =
                decode_in_profile(&buffer[..count], place, profile, context.endian)
            {
                instruction
            } else {
                break;
            };
            if instruction.length == 0 || instruction.length > count {
                return Err(Error::Analysis(
                    "decoder returned a non-progressing or out-of-range instruction".into(),
                ));
            }
            let thumb_it_unknown = thumb
                && !reported_unknown_thumb_it
                && thumb_state.is_none()
                && instruction.status == DecodeStatus::Decoded;
            if thumb {
                // An IT block covers at most four instructions, so four decoded
                // rows without an IT end any block that began before them. The
                // next row then follows these rows instead of a cached state
                // from another instruction boundary.
                rows_without_it = match thumb_state {
                    None if instruction.status == DecodeStatus::Decoded => {
                        rows_without_it.saturating_add(1)
                    }
                    _ => 0,
                };
                if rows_without_it >= 4 {
                    thumb_state = Some(ThumbItState::default());
                    rows_without_it = 0;
                }
                reported_unknown_thumb_it =
                    thumb_state.is_none() && (reported_unknown_thumb_it || thumb_it_unknown);
                next_thumb_address = address.get().checked_add(instruction.length as u64);
                if next_thumb_address.is_none() {
                    thumb_state = None;
                }
            }
            // HIEW 8.63 marks a far address in 16-bit code of a raw file.
            let raw_far_branch = mode == DecodeMode::X86_16
                && instruction.x86_far_branch.is_some()
                && self.executable.is_none()
                && self.active_map().is_none()
                && !self.interpretation.dos_com;
            if instruction.x86_branch16.is_some() {
                instruction.direct_branch = None;
            }
            let mut unmapped_branch = false;
            let mut unlinked_branch = false;
            let mut external_branch = None;
            if is_segmented {
                instruction.address = address;
                instruction.clear_flat_addresses();
                instruction.direct_branch = instruction.direct_branch.and_then(|mut target| {
                    let (base, _) = segment_ip?;
                    let ip = u16::try_from(target.address.get()).ok()?;
                    target.address = VirtualAddress::new(base + u64::from(ip));
                    if let Some(image) = segmented.filter(|image| image.ne.is_some()) {
                        image.ne_near_target(
                            NeAddress::from_packed(target.address)?,
                            FileRange {
                                offset,
                                len: instruction.length as u64,
                            },
                        )?;
                    } else {
                        self.operand_offset(target.address, document.len()).ok()?;
                    }
                    Some(target)
                });
            } else if !data
                && let Some(link) = self.link_row(document, &mut instruction, (offset, address))?
            {
                match link {
                    ObjectLink::Target(_) => {}
                    ObjectLink::External(name) => {
                        unlinked_branch = true;
                        external_branch = Some(name.into_boxed_str());
                    }
                    ObjectLink::Unknown => unlinked_branch = true,
                }
            } else if !mapped {
                unmapped_branch =
                    instruction.direct_branch.is_some() && self.shows_unmapped_branches();
                if !unmapped_branch {
                    instruction.direct_branch = None;
                }
            }
            if self.interpretation.dos_com && mode.is_x86() && !is_segmented {
                // The program segment supplies an instruction address.
                // Other segment registers may depend on executed code.
                instruction.clear_flat_addresses();
                instruction.direct_branch = instruction
                    .direct_branch
                    .filter(|target| self.operand_offset(target.address, document.len()).is_ok());
            }
            let mut map_branch = None;
            if let Some(active) = self.active_map()
                && let Some(target) = instruction.direct_branch
                && self
                    .map_offset(active, target.address, document.len())
                    .is_err()
            {
                // Only a target with file bytes in the map gets a key.
                instruction.direct_branch = None;
                map_branch = Some(target.address);
            }
            if netware {
                instruction.clear_flat_addresses();
                instruction.direct_branch = instruction.direct_branch.filter(|target| {
                    self.executable.as_ref().is_some_and(|image| {
                        image
                            .netware_direct_target(
                                FileRange {
                                    offset,
                                    len: instruction.length as u64,
                                },
                                target.address,
                            )
                            .is_some()
                    })
                });
            }
            if group_padding && !data && context.endian == Endian::Little && mode.is_x86() {
                instruction.group_x86_padding(&buffer[..count]);
            }
            let raw_x86_slot = self.interpretation.base.is_some()
                && x86_flat_span_fits(mode, address, instruction.length);
            let mut operand = instruction.address_operand.filter(|operand| {
                mapped
                    && (self.executable.is_some()
                        || !mode.is_x86()
                        || (raw_x86_slot && matches!(operand, AddressOperand::Indirect { .. })))
                    && self
                        .operand_offset(operand.address(), document.len())
                        .is_ok()
            });
            if mapped
                && let Some(image) = self
                    .executable
                    .as_ref()
                    .filter(|image| image.is_linear_image())
            {
                let source = BranchInstruction::decoded(&instruction, offset);
                if let Some(raw @ AddressOperand::Indirect { .. }) = instruction.address_operand {
                    operand =
                        self.linear_indirect_operand(image, raw, mode, source, document.len());
                } else {
                    instruction.direct_branch = instruction.direct_branch.and_then(|mut branch| {
                        branch.address = image.linear_direct_target(
                            source.range,
                            branch.address,
                            instruction.x86_trailing_rel32,
                        )?;
                        Some(branch)
                    });
                    if !image.linear_code_unchanged(source.range) {
                        operand = None;
                        instruction.x86_address_immediate = None;
                        instruction.x86_address_displacement = None;
                    }
                }
            }
            let loader_operand = self
                .executable
                .as_ref()
                .filter(|image| mapped && image.is_linear_image())
                .filter(|_| instruction.address_operand.is_some() && mode.is_x86())
                .map_or(LoaderOperand::Stored, |image| {
                    Self::loader_operand(image, &instruction, offset)
                });
            let mut ne_indirect = None;
            let (dos_target, branch_problem) = if let Some(branch) = instruction.x86_far_branch {
                if mapped
                    && mode == DecodeMode::X86_16
                    && let Some(image) = self.executable.as_ref().filter(|image| image.ne.is_some())
                    && let Some(source) = NeAddress::from_packed(address)
                {
                    instruction.direct_branch =
                        ne_far_destination(image, source, offset, &instruction);
                    let problem = instruction
                        .direct_branch
                        .is_none()
                        .then_some("NE far branch has no unique file-backed internal fixup");
                    (None, problem)
                } else {
                    let result = if mapped && mode == DecodeMode::X86_16 {
                        self.dos_far_destination(offset, instruction.length, branch, document.len())
                    } else {
                        Err("far branch requires a known segment mapping")
                    };
                    match result {
                        Ok(target) => (Some(target), None),
                        Err(problem) => (None, Some(problem)),
                    }
                }
            } else if mapped
                && let Some(slot) = instruction.x86_cs_branch_slot
                && let Some(image) = self.executable.as_ref().filter(|image| image.ne.is_some())
                && let Some(source) = NeAddress::from_packed(address)
            {
                let range = FileRange {
                    offset,
                    len: instruction.length as u64,
                };
                match Self::ne_branch_slot(image, document, range, source.segment, slot) {
                    Ok(slot) => {
                        operand = Some(slot.operand);
                        match slot.target {
                            Ok(address) => {
                                ne_indirect = Some(BranchTarget { address, mode });
                                (None, None)
                            }
                            Err(Error::Unavailable(problem)) => (None, Some(problem)),
                            Err(_) => (None, Some("could not read the NE branch pointer")),
                        }
                    }
                    Err(problem) => (None, Some(problem)),
                }
            } else if segment_ip.is_some()
                && let (Some(slot), Some(segment)) = (instruction.x86_cs_branch_slot, dos_segment)
            {
                match self.dos_branch_slot(document, offset, instruction.length, segment, slot) {
                    Ok(slot) => {
                        operand = Some(slot.operand);
                        match slot.target {
                            Ok(target) => (Some(target), None),
                            Err(Error::Unavailable(problem)) => (None, Some(problem)),
                            Err(_) => (None, Some("could not read the DOS branch pointer")),
                        }
                    }
                    Err(problem) => (None, Some(problem)),
                }
            } else {
                let problem = match (
                    instruction.indirect_branch,
                    instruction.address_operand,
                    operand,
                ) {
                    (false, _, _) | (_, _, Some(AddressOperand::Indirect { .. })) => None,
                    (true, Some(AddressOperand::Indirect { .. }), _) => {
                        Some("indirect pointer slot has no checked file mapping")
                    }
                    (true, _, _) if mode.is_x86() => {
                        Some("indirect branch requires runtime register or segment state")
                    }
                    (true, _, _) => Some("indirect branch requires runtime register state"),
                };
                (None, instruction.branch_unavailable.or(problem))
            };
            let elf_branch_problem = instruction
                .direct_branch
                .filter(|_| mode == DecodeMode::Aarch64 && self.uses_arm_instruction_mappings())
                .and_then(|branch| {
                    if mapped {
                        self.operand_offset(branch.address, document.len()).ok()
                    } else {
                        let offset = FileOffset::new(branch.address.get());
                        (self.shows_object_file() && !unlinked_branch).then_some(offset)
                    }
                })
                .and_then(|target| self.aarch64_destination_problem(target));
            if elf_branch_problem.is_some() {
                instruction.direct_branch = None;
            }
            let branch_problem = if ambiguous_source
                || ambiguous_continuation && instruction.status == DecodeStatus::Truncated
            {
                Some("instruction source belongs to overlapping mappings")
            } else {
                elf_branch_problem.or(branch_problem)
            };
            let branch = dos_target
                .map(dos_branch_target)
                .or(instruction.direct_branch)
                .map(|branch| (branch, dos_target.map(|target| target.segment)));
            // The operand of a branch through a slot names the slot, not the
            // destination.
            let shared_branch =
                branch.filter(|_| !matches!(operand, Some(AddressOperand::Indirect { .. })));
            let branch_outside_file = unmapped_branch
                || unlinked_branch
                || raw_far_branch
                || dos_target.is_none()
                    && ne_indirect.is_none()
                    && shared_branch.is_some_and(|(target, _)| {
                        target.mode.is_x86()
                            && (self
                                .raw_x86_destination_outside_file(target.address, document.len())
                                || (mapped && self.image_has_no_byte_at(target)))
                    });
            let branch_virtual_address = instruction
                .direct_branch
                .filter(|_| unmapped_branch)
                .and_then(|target| self.unmapped_target(target, map_address));
            let shared_branch = shared_branch.filter(|_| !branch_outside_file);
            let arm = matches!(mode, DecodeMode::Arm | DecodeMode::Thumb);
            // An x86 immediate that holds an image address is an operand like
            // a memory address. It comes second when the row has both.
            let immediate = instruction.x86_address_immediate.filter(|&address| {
                !self.encoded_immediates
                    && mapped
                    && mode != DecodeMode::X86_16
                    && self.executable.is_some()
                    && self.operand_offset(address, document.len()).is_ok()
            });
            let second_immediate =
                immediate.filter(|_| matches!(operand, Some(AddressOperand::Memory(_))));
            let operand = operand
                .filter(|operand| {
                    !(self.encoded_immediates
                        && mode.is_x86()
                        && matches!(operand, AddressOperand::Literal(_)))
                })
                .or(immediate.map(AddressOperand::Literal));
            let mut cell_problem = None;
            let resolved_indirect =
                ne_indirect.or_else(|| match (operand, dos_target, branch_problem) {
                    (Some(AddressOperand::Indirect { slot, width }), None, None)
                        if target_count != 0 =>
                    {
                        // The mark of an x86 key says whether it leads to code,
                        // so the loader records are read on first use. A row in
                        // edit has no key.
                        let destination = if arm || !file_view {
                            let source = BranchInstruction::decoded(&instruction, offset);
                            self.indirect_destination(document, slot, width, mode, false, source)
                        } else {
                            let source = (&instruction, offset);
                            self.follow_indirect_destination(document, slot, width, mode, source)
                        };
                        match destination {
                            Ok((target, _)) => Some(target),
                            Err(error) => {
                                cell_problem = (!arm && file_view).then(|| error.to_string());
                                None
                            }
                        }
                    }
                    _ => None,
                });
            // HIEW 8.63 reuses one key for each branch target and for each
            // data address, an ARM literal slot included. A direct branch and
            // an x86 branch through a slot share the key of their target.
            let key = match (shared_branch, operand) {
                (Some((target, segment)), _) => Some(LabelKey::Branch(target, segment)),
                (None, Some(AddressOperand::Indirect { slot, .. })) if arm => {
                    Some(LabelKey::Data(slot))
                }
                (None, Some(AddressOperand::Indirect { .. })) => Some(
                    branch
                        .or(resolved_indirect.map(|target| (target, None)))
                        .map_or(LabelKey::Own, |(target, segment)| {
                            LabelKey::Branch(target, segment)
                        }),
                ),
                (None, Some(operand)) => Some(LabelKey::Data(operand.address())),
                (None, None) => None,
            };
            let header_target = if file_view && header_room.is_some() {
                self.header_target(offset, document.len())
            } else {
                None
            };
            let numbered = key
                .or(header_target.map(LabelKey::Header))
                .and_then(|key| label_number(&mut keys, key, target_count));
            let indirect_branch_target = ne_indirect;
            let next = offset
                .get()
                .checked_add(instruction.length as u64)
                .ok_or_else(|| Error::Analysis("instruction file offset overflow".into()))?;
            if let Some(state) = state_at_row {
                self.remember_thumb_it(offset, address, state);
            }
            if rows.len() + 1 == limit
                && let (Some(state), Some(va)) = (thumb_state, next_thumb_address)
                && next < document.len()
            {
                let next_offset = FileOffset::new(next);
                let next_address = VirtualAddress::new(va);
                if self.instruction_window(next_offset) == mapping
                    && self.address_at_with(next_offset, map_address).ok()
                        == Some((next_address, mapped))
                {
                    self.remember_thumb_it(next_offset, next_address, state);
                }
            }
            let loaded_value = match operand {
                Some(
                    AddressOperand::Memory(address)
                    | AddressOperand::Indirect { slot: address, .. },
                ) if !data => literal_load_width(instruction.bytes(), mode, context.endian)
                    .and_then(|width| {
                        let endian = self.data_endian(context.endian);
                        self.loaded_value(document, address, width, endian)
                    }),
                _ => None,
            };
            // HIEW 8.63 gives the word a second key when it is an address in
            // the file. LDR PC drops the Thumb state bit and follows only a
            // destination that the loader checks prove. ELF dynamic records
            // and Mach-O fixups are read on first use; they can supply a
            // destination that the stored word does not hold.
            let indirect = matches!(operand, Some(AddressOperand::Indirect { .. }));
            let on_demand = self.executable.as_ref().is_some_and(|image| {
                image.elf_dynamic.is_some() || image.mach_o_dyld.pointer_fixups
            });
            let checked = match operand {
                Some(AddressOperand::Indirect { slot, width })
                    if arm && on_demand && numbered.is_some() && branch_problem.is_none() =>
                {
                    self.follow_indirect_destination(
                        document,
                        slot,
                        width,
                        mode,
                        (&instruction, offset),
                    )
                    .ok()
                    .map(|(target, _)| target)
                }
                _ => resolved_indirect.filter(|_| arm && indirect),
            };
            // Of the A64 forms only `LDR Xt` reads an address.
            let reads_address = match mode {
                DecodeMode::Aarch64 => instruction.bytes().get(3) == Some(&0x58),
                _ => arm && loaded_value.is_some_and(|value| value.width == 4),
            };
            let raw = loaded_value
                .filter(|_| reads_address)
                .map(|value| match (indirect, value.value & 1) {
                    (true, 1) => (VirtualAddress::new(value.value & !1), DecodeMode::Thumb),
                    (true, _) => (VirtualAddress::new(value.value), DecodeMode::Arm),
                    (false, _) => (VirtualAddress::new(value.value), mode),
                })
                .filter(|&(address, _)| self.operand_offset(address, document.len()).is_ok())
                .map(|(address, mode)| BranchTarget { address, mode });
            // The key of an x86 branch through a slot leads to the code when it
            // is known, and a second one to the slot.
            let known_branch = branch.is_some() || resolved_indirect.is_some();
            if let Some(AddressOperand::Indirect { slot: address, .. }) = operand
                && file_view
                && mode.is_x86()
                && known_branch
                && numbered.is_some()
            {
                slots.push((rows.len(), BranchTarget { address, mode }));
            }
            let second = checked
                .or(raw)
                .map(|target| (target, LabelKey::Pointer(target.address)))
                .or(second_immediate
                    .map(|address| (BranchTarget { address, mode }, LabelKey::Data(address))));
            let pointer = second
                .filter(|_| numbered.is_some())
                .and_then(|(target, key)| {
                    let number = label_number(&mut keys, key, target_count)?;
                    Some(PointerKey {
                        number,
                        label: self.jump_table.label(number),
                        target,
                        checked: !indirect || checked.is_some(),
                    })
                });
            rows.push(CodeRow {
                offset,
                instruction,
                mode: (!data).then_some(mode),
                mapped,
                branch_number: numbered,
                branch_label: numbered.and_then(|number| self.jump_table.label(number)),
                header_target,
                operand,
                loader_operand,
                indirect_target: resolved_indirect.map(|target| target.address),
                thumb_it_unknown,
                loaded_value,
                branch_outside_file,
                branch_virtual_address,
                map_branch,
                external_branch,
                dos_target,
                indirect_branch_target,
                branch_problem,
                cell_problem,
                address_cell: file_view
                    && mode.is_x86()
                    && indirect
                    && shared_branch.is_none()
                    && resolved_indirect.is_none()
                    && dos_target.is_none(),
                pointer,
            });
            if next >= document.len() || stop_before.is_some_and(|stop| next >= stop.get()) {
                break;
            }
            offset = FileOffset::new(next);
        }
        // HIEW 8.63 has no key for these slots. They get their numbers last, so
        // they do not move the numbers of the other keys.
        for (row, target) in slots {
            let key = LabelKey::Data(target.address);
            if let Some(number) = label_number(&mut keys, key, target_count) {
                rows[row].pointer = Some(PointerKey {
                    number,
                    label: self.jump_table.label(number),
                    target,
                    checked: false,
                });
            }
        }
        Ok(rows)
    }

    pub fn remember(&mut self, location: Location) {
        if self.history.len() == MAX_NAVIGATION_HISTORY {
            self.history.pop_front();
        }
        self.history.push_back(location);
    }

    pub fn remember_step(&mut self, from: FileOffset, to: FileOffset) {
        if self.walk.len() == MAX_NAVIGATION_HISTORY {
            self.walk.pop_front();
        }
        self.walk.push_back((from, to));
    }
}

fn ne_far_destination(
    image: &Executable,
    source: NeAddress,
    start: FileOffset,
    decoded: &DecodedInstruction,
) -> Option<BranchTarget> {
    let far = decoded.x86_far_branch?;
    let address = image.ne_immediate_far_target(
        source.segment,
        start,
        decoded.length,
        far.segment_byte,
        decoded.x86_immediate_bytes,
    )?;
    Some(BranchTarget {
        address,
        mode: DecodeMode::X86_16,
    })
}

fn dos_branch_target(address: DosAddress) -> BranchTarget {
    BranchTarget {
        address: address.linear(),
        mode: DecodeMode::X86_16,
    }
}

/// An address of a byte after the end of the file has no byte, like an address
/// outside the mapping.
fn beyond_the_file(error: Error) -> Error {
    match error {
        Error::OutOfBounds { .. } => analysis_error(formats::AddressError::Unmapped),
        error => error,
    }
}

fn check_target_offset(offset: FileOffset, len: u64) -> Result<FileOffset, Error> {
    if offset.get() >= len {
        return Err(Error::OutOfBounds {
            offset: offset.get(),
            length: 1,
            document_len: len,
        });
    }
    Ok(offset)
}

fn elf_file_type(image: &Executable) -> Option<u64> {
    image
        .fields
        .iter()
        .find(|field| field.name == "ELF.Type")
        .map(|field| field.value)
}

fn add_loaded_relocations(
    image: &mut Executable,
    mut pointers: Vec<formats::PointerRelocation>,
    incomplete: bool,
) {
    let sort_required = !pointers.is_empty();
    image.pointer_relocations.append(&mut pointers);
    let overlaps =
        sort_required && formats::finalize_pointer_relocations(&mut image.pointer_relocations);
    image.pointer_relocations_incomplete |= incomplete || overlaps;
}

fn incomplete_pe_imports(error: formats::FormatError) -> String {
    format!("cannot resolve PE pointer with incomplete import metadata: {error}")
}

fn pe_import_overlaps(spans: &[(u64, u64)], image_start: FileOffset, source: FileRange) -> bool {
    let Some(start) = source.offset.get().checked_sub(image_start.get()) else {
        return true;
    };
    let index = spans.partition_point(|&(_, end)| end <= start);
    spans
        .get(index)
        .is_some_and(|&(first, _)| first.saturating_sub(start) < source.len)
}

fn coff_branch_pointer(
    image: &Executable,
    mut instruction: FileRange,
    address_field: Option<FileRange>,
    slot: FileRange,
    allow_unchanged_slot: bool,
) -> Result<RelocatedValue, Error> {
    if !image.base_relocations_available() {
        return Err(analysis_error(
            "COFF base relocation metadata is incomplete",
        ));
    }
    // A flat x86-32 near call or jump may rebase its trailing absolute
    // address field. The checked full-width write cannot change its opcode.
    if let Some(field) = address_field.filter(|field| image.checked_coff_pointer(*field).is_some())
    {
        instruction.len = field.offset.get() - instruction.offset.get();
    }
    if image
        .base_relocation_overlaps(instruction)
        .map_err(analysis_error)?
    {
        return Err(analysis_error(
            "COFF base relocation overlaps the branch instruction",
        ));
    }
    if image.pe_relocations_stripped() {
        return Ok(RelocatedValue::Stored);
    }
    if let Some(value) = image.checked_coff_pointer(slot) {
        return Ok(value);
    }
    if !allow_unchanged_slot {
        return Err(analysis_error(
            "ARM COFF literal pointer lacks a checked HIGHLOW relocation",
        ));
    }
    if image
        .base_relocation_overlaps(slot)
        .map_err(analysis_error)?
    {
        return Err(analysis_error(
            "COFF branch slot lacks a checked full-width base relocation",
        ));
    }
    Ok(RelocatedValue::Stored)
}

pub(crate) fn analysis_error(error: impl std::fmt::Display) -> Error {
    Error::Analysis(error.to_string())
}
