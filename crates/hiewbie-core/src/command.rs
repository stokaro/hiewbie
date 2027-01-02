use std::{
    borrow::Cow,
    collections::VecDeque,
    fmt,
    num::NonZeroU16,
    sync::{Arc, atomic::AtomicBool},
};

use crate::address_map::{AddressMap, ContributedAddressSpace, MapChoice};
use crate::analysis::{
    Analysis, BranchLink, CodeWindow, Interpretation, Location, LocationKind, MapOffsets, MapView,
    PreparedAnalysis, RowEnd, analysis_error,
};

use crate::annotations::{
    AnnotationDialog, AnnotationDomain, AnnotationText, Annotations, MarkColor, SavedColor,
    TextAnnotation,
};
use crate::assembly::{self, Addresses, AssemblyError, CompiledInstruction, DataAddress, Value};
use crate::block::{
    BlockBoundary, BlockMark, BlockPattern, BlockPlacement, BlockSelection, BlockTransfer,
};
use crate::bookmark::{
    BOOKMARK_SLOTS, Bookmark, BookmarkCommand, BookmarkMark, BookmarkViewport, Bookmarks,
};
use crate::calculator::{self, CalculationError};
use crate::document::OlderValue;
use crate::extensions::{
    AnalysisManifest, EditCapability, ExtensionCommand, ExtensionCommandContext, Input,
    MAX_EXTENSION_BYTES, Operation, ProposedEdit, RowCommand,
};
use crate::formats::{
    AddressError, BinaryFormat, DosAddress, Endian, Executable, FileLayout, FileRange, FormatError,
    NeAddress, PeSymbolRows, Rva, StructureKind, StructureRef, VirtualAddress,
};
use crate::instructions::{
    AddressOperand, ArmRevision, AssemblyReply, BundleLayout, BundleRow, CodePlace, Configuration,
    ContributedName, CpuProfile, DecodeMode, MAX_INSTRUCTION_BYTES, ThumbItState,
};
use crate::listing::{CodeOffsets, FieldSite};
use crate::navigation::{ForwardStep, NavigationHistory, NavigationKind, NavigationPosition};
use crate::raw_detection::RawDetection;
use crate::reference_list::{ReferenceList, ReferenceListProgress};
use crate::references::{
    PeQuery, ReferenceDomain, ReferenceHit, ReferenceRelocation, ReferenceScan, ReferenceScope,
    ReferenceSearch,
};
use crate::search::{
    ByteSearchVisit, InstructionPatternPlan, InstructionSearchContext, InstructionSearchData,
    InstructionSearchMapping, InstructionSearchRevision, SearchSession,
};
use crate::strings::{StringProgress, StringRequest, StringScan, StringScope};
use crate::symbols::{PeRawImport, SymbolKind, SymbolTable, SymbolTarget, inspect_pe_raw_imports};
use crate::{
    ByteSource, DisplayBase, DisplayBaseRequest, Document, DocumentRevision, Error, FileOffset,
    InstructionSearchPart, InstructionSearchStep, JumpTable, LiteralReplacement,
    MAX_SEARCH_PATTERN_BYTES, SearchDirection, SearchProgress, SearchRepeat, SearchRequest,
    SelectedInstructionSearchPart,
};
use crate::{
    CodeRow, DecodeContext, MAX_CODE_ROWS, parse_dos_address, parse_goto, parse_virtual_address,
};

/// HIEW 8.63 reads a missing number in the F5 prompt as zero.
fn numbered(entry: &str) -> &str {
    match entry.trim() {
        "" => "0",
        "+" => "+0",
        "-" => "-0",
        entry => entry,
    }
}

/// The number of `rva 1020` or `rva:1020`. `.1020` means the same in a PE file
/// without an address 1020h, and it depends on the image.
fn explicit_rva(input: &str) -> Option<&str> {
    let (name, number) = input.trim().split_at_checked(3)?;
    let number = number.strip_prefix([' ', ':'])?;
    name.eq_ignore_ascii_case("rva").then(|| number.trim())
}

fn normalize_goto_address(input: &str) -> Result<Cow<'_, str>, Error> {
    let input = input.trim();
    if !input.contains('`') {
        return Ok(Cow::Borrowed(input));
    }
    let (prefix, digits) = if let Some(digits) = input.strip_prefix("..") {
        ("..", digits)
    } else if let Some(digits) = input.strip_prefix(['.', '+', '-']) {
        (&input[..1], digits)
    } else {
        ("", input)
    };
    let (high, low) = digits.split_once('`').ok_or(Error::InvalidGoto(
        "expected a grouped 64-bit hexadecimal address",
    ))?;
    if high.len() != 8
        || low.len() != 8
        || !high
            .bytes()
            .chain(low.bytes())
            .all(|byte| byte.is_ascii_hexdigit())
    {
        return Err(Error::InvalidGoto(
            "expected a grouped 64-bit hexadecimal address",
        ));
    }
    Ok(Cow::Owned(format!("{prefix}{high}{low}")))
}

/// A range map captured for one open document revision and image selection.
#[derive(Debug)]
pub struct FileLayoutSnapshot {
    revision: crate::DocumentRevision,
    layout: FileLayout,
}

/// A complete private analysis result for one document revision. Frontends
/// publish it only after their final cancellation/event drain.
pub struct AnalysisPreparation {
    prepared: PreparedAnalysis,
}

impl FileLayoutSnapshot {
    pub fn layout(&self) -> &FileLayout {
        &self.layout
    }

    pub fn is_current<S: ByteSource>(&self, editor: &Editor<S>) -> bool {
        self.revision.matches(editor.document())
            && editor
                .executable()
                .is_some_and(|image| self.layout.is_current(image))
    }

    /// Resolve a physical row without changing the cursor, block, or history.
    pub fn checked_file_range<S: ByteSource>(
        &self,
        editor: &Editor<S>,
        index: usize,
    ) -> Result<FileRange, Error> {
        if !self.is_current(editor) {
            return Err(analysis_error(
                "file ranges are stale; reopen the range map",
            ));
        }
        self.layout.file_range(index).map_err(|error| match error {
            AddressError::Unmapped => analysis_error("no such row in the image range map"),
            _ => analysis_error(error),
        })
    }
}

/// Views sharing one logical document and file cursor.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ViewMode {
    Hex,
    Text,
    Code,
}

impl fmt::Display for ViewMode {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(match self {
            Self::Hex => "Hex",
            Self::Text => "Text",
            Self::Code => "Code",
        })
    }
}

mod assembly_patch;
mod block_fill;
mod dos_assembly;
mod transform;
pub use transform::TransformAction;
mod addresses;
mod annotations;
mod block_import;
mod block_transfer;
mod catalog;
mod code_names;
mod cursor_offsets;
mod extension_marks;
mod file_names;
mod goto_name;
mod header_field_edit;
mod hex_word;
mod inspector;
pub use inspector::{Inspector, InspectorSpace};
mod image_lines;
mod instruction_relocations;
pub use instruction_relocations::{InstructionRelocation, InstructionRelocations};
mod integer_edit;
mod member;
pub use member::MemberOrigin;
#[cfg(test)]
mod macho_names_tests;
mod object_branch;
mod passes;
mod pe_checksum;
mod pe_edit;
mod pointer_names;
mod rows;
mod script;
mod task_search;
mod xor;

use block_fill::BlockFill;
use block_transfer::PendingTransfer;
pub use extension_marks::ExtensionMark;
use extension_marks::{ExtensionMarks, MAX_EXTENSION_MARKS};

/// Availability and current state of the generic finding actions for one
/// extension result. Frontends use this shared state for buttons, keys, help,
/// and dispatch so an empty report cannot expose a no-op action.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct ExtensionFindingActions {
    /// The current visible mark layer belongs to this extension.
    pub marked: bool,
    /// Names or comments from an earlier run still belong to this extension.
    pub kept: bool,
    /// A mark action can add findings or clear this extension's prior marks.
    pub can_mark: bool,
    /// A keep action can add findings or remove this extension's prior entries.
    pub can_keep: bool,
}

impl ExtensionFindingActions {
    /// Recompute availability after an interactive result replaces its
    /// findings. Existing owned marks and annotations remain removable.
    #[must_use]
    pub const fn with_findings(self, has_findings: bool) -> Self {
        Self {
            can_mark: has_findings || self.marked,
            can_keep: has_findings || self.kept,
            ..self
        }
    }
}

pub use assembly_patch::{AssemblyPadding, AssemblyPatch, AssemblyReplay, AssemblySpan};
pub use block_import::BlockImportPlan;
pub use catalog::{
    ArgumentInfo, COMMAND_SCHEMA_VERSION, COMMANDS, CommandExecution, CommandInfo, CommandRequest,
    CommandRequestError, NamedCommandError, command_info, resolve_command,
};
pub use code_names::{CodeComment, CodeName, CodeNameSource, CodeNames};
pub use cursor_offsets::{CursorOffsetMenu, CursorOffsetTarget};
pub use file_names::{FileName, FileNameKind};
pub use goto_name::{NO_SUCH_NAME, STALE_NAME};
pub use header_field_edit::HeaderFieldTarget;
pub use integer_edit::{IntegerEditor, IntegerTarget, IntegerWidth};
pub use passes::{LastPass, MacroPasses};
pub use pe_checksum::{PeChecksumProgress, PeChecksumProposal, PeChecksumRun};
pub use pointer_names::{PointerName, PointerNameSource};
pub use rows::{CodePage, PausedRecording, RowKey};
pub use script::{
    CommandScript, MAX_SCRIPT_BYTES, PlaybackOptions, PlaybackStart, ScriptPlayback, ScriptStep,
    SlotOnly, TextEntry,
};
pub use task_search::{
    CommandExample, ExampleStep, TaskMatch, TaskText, command_example, order_answers,
};

enum AssemblyPurpose {
    Instruction,
    FillPattern,
    XorPattern,
}

/// The names of the file and the numbers of the rows in an assembler source.
struct RowNumbers<'a, S: ByteSource> {
    editor: &'a mut Editor<S>,
    mode: DecodeMode,
    site: Option<FieldSite>,
    dos_base: Option<u64>,
}

impl<S: ByteSource> Addresses for RowNumbers<'_, S> {
    fn symbol(&mut self, name: &str) -> Option<VirtualAddress> {
        self.editor.resolve_assembly_symbol(name)
    }

    fn mark(&mut self, name: &str) -> Option<Result<VirtualAddress, AssemblyError>> {
        let slot = match name.as_bytes() {
            [b'$', digit @ b'1'..=b'8'] => digit - b'0',
            _ => return None,
        };
        Some(self.editor.bookmark_address(slot))
    }

    fn target(&mut self, number: i128) -> Result<i128, AssemblyError> {
        let Some(site) = self.site else {
            return Ok(number);
        };
        let rows = CodeOffsets::of(self.editor);
        site.target(rows, self.editor.display_base(), number)
    }

    fn branch_address(&mut self, address: i128) -> Result<i128, AssemblyError> {
        if let Some(base) = self.dos_base {
            return u16::try_from(address - i128::from(base))
                .map(i128::from)
                .map_err(|_| {
                    AssemblyError::OutOfRange(
                        "DOS near branch destination is outside the active code segment",
                    )
                });
        }
        Ok(address)
    }

    fn wraps_words(&self) -> bool {
        self.dos_base.is_some() || self.editor.analysis.has_flat_words()
    }

    fn data(&mut self, value: Value) -> Result<DataAddress, AssemblyError> {
        let number = value.number;
        match self.site {
            Some(site) if value.plain => {
                let rows = CodeOffsets::of(self.editor);
                site.data(rows, self.editor.display_base(), number)
            }
            _ => Ok(DataAddress {
                absolute: number,
                relative: (self.mode == DecodeMode::X86_64).then_some(number),
            }),
        }
    }
}

/// One source-encoded character, at most four bytes in the supported profiles.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct EncodedCharacter {
    bytes: [u8; 4],
    len: u8,
}

impl EncodedCharacter {
    #[must_use]
    pub fn new(bytes: &[u8]) -> Option<Self> {
        if !(1..=4).contains(&bytes.len()) {
            return None;
        }
        let mut encoded = Self {
            bytes: [0; 4],
            len: bytes.len() as u8,
        };
        encoded.bytes[..bytes.len()].copy_from_slice(bytes);
        Some(encoded)
    }

    #[must_use]
    pub fn bytes(&self) -> &[u8] {
        &self.bytes[..usize::from(self.len)]
    }
}

/// Stable semantic commands shared by interactive and headless adapters.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Command {
    BeginEdit,
    DiscardEdit,
    WriteByte(u8),
    AppendHexByte(u8),
    WriteHexWord {
        odd: bool,
        value: u16,
    },
    RestoreHexWord {
        odd: bool,
        previous: bool,
    },
    XorPattern {
        pattern: BlockPattern,
        high_digit: Option<u8>,
    },
    WriteCharacter {
        encoded: EncodedCharacter,
        replaced: u8,
    },
    ToggleInsert,
    InsertFill {
        length: u64,
        byte: u8,
    },
    DeleteBytes(u64),
    Truncate,
    DeleteBlock,
    TransferBlock {
        transfer: BlockTransfer,
        placement: BlockPlacement,
    },
    RestoreByte,
    /// Give the byte at the cursor the value from before all saved edits.
    RestoreFirstValue,
    RestorePreviousByte,
    RestorePreviousByteWithHighDigit(u8),
    Undo,
    Redo,
    ToggleBlock,
    ClearBlock,
    SelectWholeBlock,
    SelectFileBlock(FileRange),
    ResizeBlock,
    /// Move a finished block mark by a signed byte count. No byte changes.
    ShiftBlock(i64),
    GotoBlockBoundary(BlockBoundary),
    FillBlock(BlockPattern),
    /// Fill the block with the random bytes of a seed. A replay of the command
    /// gives the same bytes.
    FillBlockRandom {
        seed: u64,
    },
    ExportBlock,
    PrintBlock,
    OpenBlockImport,
    ExportScreen,
    ReviewPatches,
    /// Show the file offset, the address, the RVA and the section of the cursor.
    ShowAddresses,
    PreviewPeChecksum,
    ExportPatch,
    ImportPatch,
    OpenCalculator,
    OpenIntegerEdit(IntegerEditor),
    WriteInteger {
        target: IntegerTarget,
        value: u64,
    },
    /// Overwrite the integer at the cursor and move behind it.
    PutInteger {
        width: IntegerWidth,
        order: Endian,
        value: u64,
    },
    WriteHeaderField {
        target: HeaderFieldTarget,
        value: u64,
    },
    OpenAssembly,
    ReplayAssembly(AssemblyReplay),
    NopInstruction,
    OpenStrings,
    OpenExtensions,
    RunExtension(Operation),
    GotoString(usize),
    FindStringReferences(usize),
    Bookmark(BookmarkCommand),
    OpenAnnotations(AnnotationDialog),
    SetAnnotationText {
        kind: TextAnnotation,
        domain: AnnotationDomain,
        text: AnnotationText,
        id: Option<u64>,
    },
    SetAnnotationColor(SavedColor),
    RemoveAnnotation(u64),
    RetargetAnnotation(u64),
    GotoAnnotation(u64),
    NextColorMark,
    Move(i64),
    Goto(FileOffset),
    /// Move by rows of a width in bytes and keep the column.
    MoveRows {
        rows: i64,
        width: NonZeroU16,
    },
    /// The first byte of a row that starts at `phase` plus a multiple of `width`.
    GotoRowStart {
        width: NonZeroU16,
        phase: u8,
    },
    /// The last byte of such a row, or with `eof` the empty cell after the file.
    GotoRowEnd {
        width: NonZeroU16,
        phase: u8,
        eof: bool,
    },
    /// Move by rows of the Text view. They depend on its window and encoding.
    MoveTextRows(i64),
    /// A key that depends on the window, together with what it did there. A
    /// playback with a window at the cursor presses `key` again. Any other one
    /// makes the same movement: back by `inside` bytes to the start of the
    /// instruction, then by `rows`, of `width` bytes each or of instructions.
    MoveOnScreen {
        key: RowKey,
        rows: i32,
        width: Option<NonZeroU16>,
        inside: u64,
    },
    GotoHexEof,
    GotoTextEof,
    GotoVirtual(VirtualAddress),
    GotoDotted(u64),
    GotoPeSectionOffset(u64),
    GotoDos(DosAddress),
    GotoEntry,
    GotoRegion(usize),
    GotoFileTarget(FileOffset),
    OpenCursorOffsets(CursorOffsetMenu),
    FollowCursorOffset {
        source: FileOffset,
        target: CursorOffsetTarget,
    },
    GotoLastSearchHit,
    GotoInterruptedSearch,
    GotoSymbol(usize),
    GotoSymbolRecord(usize),
    GotoStructure(StructureRef),
    GotoStructureInCode(StructureRef),
    GotoStructureInHex(StructureRef),
    GotoStructureRecord(StructureRef),
    OpenInstructionRelocations,
    GotoInstructionRelocation(StructureRef),
    SelectSlice(usize),
    SetDecodeMode(Option<DecodeMode>),
    /// Choose the address map of an extension, or the automatic choice.
    SetAddressMap(MapChoice),
    /// Show a bank in a slot of the extension's address map.
    SelectBank {
        slot: usize,
        bank: usize,
    },
    /// Choose the F8 view of an extension, or the automatic choice.
    SetFormatView(crate::format_view::ViewChoice),
    /// Choose which extensions' pixel views open.
    SetPixelView(crate::pixels::PixelChoice),
    SetCpuProfile(Option<CpuProfile>),
    SetArmRevision(Option<ArmRevision>),
    SetEndian(Option<Endian>),
    SetRawBase(VirtualAddress),
    SetDosCom(bool),
    OpenDisplayBase,
    SetDisplayBase(DisplayBaseRequest),
    ToggleFileOffsets,
    SetRaw(bool),
    FollowBranch(usize),
    OpenBranchSlot(usize),
    ReturnBranch,
    /// Go to the place that the last return left.
    GoForward,
    ReturnNavigation,
    OpenReferenceList {
        scope: Option<ReferenceScope>,
        raw_pointers: Option<bool>,
    },
    ChangeReferencePage(bool),
    FollowReferenceHit(usize),
    CloseReferenceList,
    FindReferences,
    NextReference,
    ToggleReferenceAlignment,
    MoveCode(i32),
    ResyncCode,
    SetMode(ViewMode),
    CycleMode,
    ViewControl(ViewControl),
    BrowseFiles,
    FileNavigation(FileNavigation),
    Save,
    SaveCopy,
}

/// How many bytes at the cursor fill the Search pattern. Hiew 8.79 uses these
/// two lengths for Alt+S and Alt+Shift+S.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum SearchSeed {
    Short,
    Long,
}

impl SearchSeed {
    #[must_use]
    pub const fn byte_count(self) -> usize {
        match self {
            Self::Short => 16,
            Self::Long => 48,
        }
    }
}

/// Interactive view controls whose presentation is owned by the frontend.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ViewControl {
    SearchFiles,
    ReplaceCurrent,
    Help,
    Mode,
    Goto,
    CopyAddress,
    /// Put the marked block on the clipboard as pairs of hex digits.
    CopyBlockBytes,
    /// Put the characters of the marked block on the clipboard.
    CopyBlockText,
    /// Review a hex dump on the clipboard, and paste its bytes.
    PasteDump,
    /// Review the numbers on the clipboard, and paste them as bytes.
    PasteNumbers,
    Search,
    /// Open Search in Hex with the bytes at the cursor as the pattern.
    SearchBytes(SearchSeed),
    RepeatSearch,
    /// Count the matches of the last pattern in its area.
    CountMatches,
    Crypt(TransformAction),
    ReverseSearch,
    FindDifferentByte,
    Header,
    Profiles,
    Bitness,
    /// Switch Decode between the x86 and ARM decoders of the same width,
    /// as HIEW 8.63 Shift+F1 does.
    ToggleDisassembler,
    NarrowOpcodeColumn,
    WidenOpcodeColumn,
    /// Show the complete text of the current Decode row.
    CodeRow,
    /// Compare the document with another file.
    CompareFile,
    /// Let one program of the user work in this session.
    ShareSession,
    /// Ask for a text to highlight in the rows of Decode.
    HighlightCode,
    ToggleCodeImportNames,
    ToggleNeOrdinalNames,
    Insert,
    Quit,
    TextWrap,
    TextLineFeed,
    TextTables,
    TextEncoding,
    TextTabs,
    /// Show the information panel with the column ruler of Text.
    TextRuler,
    /// The same ruler, counted from the left edge of the screen.
    TextScreenRuler,
    /// Switch Hex between the adaptive and the fixed row width.
    HexRowWidth,
    /// Start a Hex row at the cursor, or return to the former rows.
    AlignHexRow,
    ShiftBlockBack,
    ShiftBlockForward,
    FileInformation,
    /// Start recording the commands of the user, or stop it.
    RecordMacro,
    Macros,
    /// List the slots, banks and vectors of an extension's address map.
    AddressMap,
    /// Switch the sound that goes with a red window.
    AlertSound,
    /// Forget the values that saved edits of this file replaced.
    ForgetSavedEdits,
    /// List the differences from HIEW 8.63 in Help.
    Differences,
}

/// View-mode actions for documents retained by a frontend session.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum FileNavigation {
    History,
    NextRecent,
    Arguments,
    PreviousArgument,
    NextArgument,
    SaveState,
    Reload,
    Reread,
    Close,
}

/// Platform work requested by a command. The core never writes files itself.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Effect {
    None,
    RestoreBookmark(BookmarkViewport),
    RestoreNavigation(BookmarkViewport),
    PositionViewport(FileOffset),
    MoveTextRows(i64),
    BrowseFiles,
    FileNavigation(FileNavigation),
    Save,
    SaveCopy,
    ExportBlock(FileRange),
    PrintBlock(FileRange),
    OpenBlockImport,
    OpenCursorOffsets(CursorOffsetMenu),
    ExportScreen,
    ReviewPatches,
    /// Show the file offset, the address, the RVA and the section of the cursor.
    ShowAddresses,
    PreviewPeChecksum,
    ExportPatch,
    ImportPatch,
    OpenCalculator,
    OpenAssembly,
    OpenIntegerEdit {
        kind: IntegerEditor,
        target: IntegerTarget,
        value: u64,
    },
    OpenReferenceList,
    OpenInstructionRelocations(InstructionRelocations),
    OpenStrings,
    OpenExtensions,
    OpenAnnotations(AnnotationDialog),
    OpenDisplayBase,
    ViewControl(ViewControl),
}

/// The refusal of Ctrl+F6 NextRf before an F6 reference search. Native
/// Decode reports it as HIEW 8.63's "No target" window.
pub const NO_REFERENCE_SEARCH: &str = "No current reference search; use F6 first";

/// See `Editor::edited_listing`.
struct EditedListing {
    mode: DecodeMode,
    /// No IT block is open here, whatever the bytes before it are.
    function: Option<FileOffset>,
    revision: DocumentRevision,
    len: u64,
}

/// Shared view, cursor, and edit-state semantics around a document.
#[derive(Debug)]
pub struct Editor<S: ByteSource> {
    document: Document<S>,
    member: Option<MemberOrigin>,
    /// For an extension that asks about the open file. The views have their
    /// own titles.
    file_name: String,
    cursor: FileOffset,
    mode: ViewMode,
    edit_session: Option<Arc<()>>,
    /// The cursor and the instruction set of the listing where a Hex or Decode
    /// edit began. Discarding the edit returns there.
    edit_start: Option<(FileOffset, Option<DecodeMode>)>,
    insert_mode: bool,
    read_only: bool,
    analysis: Analysis,
    search: SearchSession,
    strings: Option<(StringScope, StringScan)>,
    references: ReferenceSearch,
    reference_list: Option<ReferenceList>,
    block: Option<BlockMark>,
    block_fill: Option<BlockFill>,
    transform: Option<transform::TransformJob>,
    transform_registers: [u64; 16],
    /// The zero-based instruction where the next Crypt run or Trace starts.
    transform_start: usize,
    block_transfer: Option<PendingTransfer>,
    bookmarks: Bookmarks,
    persist_bookmarks: bool,
    annotations: Annotations,
    /// Ranges an extension reported, shown in the views until the document
    /// changes. They are not user annotations and are never saved.
    extension_marks: Option<ExtensionMarks>,
    /// The same for an extension that follows the cursor. A separate layer
    /// keeps the marks of a finished run while this one is replaced.
    followed_marks: Option<ExtensionMarks>,
    navigation: NavigationHistory,
    display_base: DisplayBase,
    show_file_offsets: bool,
    recording: Option<script::Recording>,
}

/// In-memory state for revisiting an unchanged document through file history.
#[derive(Debug)]
pub struct FileVisitState {
    len: u64,
    interpretation: Interpretation,
    display_base: DisplayBase,
    show_file_offsets: bool,
    symbol_mode: Option<DecodeMode>,
    /// The files that the user gave to decoders, with their first record.
    configurations: Vec<Configuration>,
    /// The banks and the mirror of an extension's address map.
    map_view: Option<(ContributedName, MapView)>,
    bookmarks: Bookmarks,
    search: Option<ByteSearchVisit>,
}

impl<S: ByteSource> Editor<S> {
    #[must_use]
    pub fn new(document: Document<S>, read_only: bool) -> Self {
        Self {
            document,
            member: None,
            file_name: String::new(),
            cursor: FileOffset::new(0),
            mode: ViewMode::Hex,
            edit_session: None,
            edit_start: None,
            insert_mode: false,
            read_only,
            analysis: Analysis::default(),
            search: SearchSession::default(),
            strings: None,
            references: ReferenceSearch::default(),
            reference_list: None,
            block: None,
            block_fill: None,
            transform: None,
            transform_registers: [0; 16],
            transform_start: 0,
            block_transfer: None,
            bookmarks: Bookmarks::default(),
            persist_bookmarks: false,
            annotations: Annotations::default(),
            extension_marks: None,
            followed_marks: None,
            navigation: NavigationHistory::default(),
            display_base: DisplayBase::default(),
            show_file_offsets: false,
            recording: None,
        }
    }

    /// Use HIEW 8.63's x86 instruction boundaries for views and reference scans.
    #[must_use]
    pub fn with_hiew_x86_decode(mut self) -> Self {
        self.analysis.hiew_x86 = true;
        self.analysis.reset_code_window();
        self.references.cancel();
        self.references.resume = None;
        self
    }

    #[must_use]
    pub const fn document(&self) -> &Document<S> {
        &self.document
    }

    /// Configure Decode navigation without changing the current position or history.
    pub fn set_jump_table(&mut self, table: JumpTable) {
        self.analysis.jump_table = table;
        self.analysis.mask_labels = crate::search::MaskLabels::new(table);
    }

    #[must_use]
    pub const fn jump_table(&self) -> JumpTable {
        self.analysis.jump_table
    }

    /// Current instruction-aligned (`false`) or byte-aligned (`true`) reference policy.
    #[must_use]
    pub const fn reference_bytewise(&self) -> bool {
        self.references.bytewise
    }

    /// Open a reference list with an explicit alignment selected by a frontend.
    /// A rejected query restores the prior alignment and leaves navigation untouched.
    pub fn open_reference_list_with_alignment(
        &mut self,
        scope: ReferenceScope,
        raw_pointers: bool,
        bytewise: bool,
    ) -> Result<Effect, Error> {
        let previous = self.references.bytewise;
        self.references.bytewise = bytewise;
        match self.start_reference_list(scope, raw_pointers) {
            Ok(()) => Ok(Effect::OpenReferenceList),
            Err(error) => {
                self.references.bytewise = previous;
                Err(error)
            }
        }
    }

    pub fn document_mut(&mut self) -> &mut Document<S> {
        &mut self.document
    }

    /// Give up the views, and keep the document with its pending changes.
    pub fn into_document(self) -> Document<S> {
        self.document
    }

    /// Apply one reviewed replacement plan through the active edit transaction.
    /// The plan becomes one undoable command; a rejected plan changes neither
    /// the document nor the frontend-owned transaction state.
    pub fn replace_many_literal(
        &mut self,
        replacements: &[LiteralReplacement],
    ) -> Result<bool, Error> {
        self.require_editing()?;
        let changes_layout = replacements
            .iter()
            .any(|replacement| replacement.removed != replacement.bytes.len() as u64);
        let changed = self.document.replace_many_literal(replacements)?;
        if changed && changes_layout {
            self.structure_changed();
        }
        Ok(changed)
    }

    /// Enter edit mode keeping the pending overwrites that a bulk operation
    /// left outside it, such as a replacement run whose bytes are partly on
    /// disk ([`Document::overwrite_bulk`]). A save then writes them and
    /// discarding the edit drops them. The run stays undoable until saved.
    pub fn begin_edit_with_pending(&mut self) -> Result<(), Error> {
        if self.read_only {
            return Err(Error::ReadOnly);
        }
        if self.is_editing() {
            return Ok(());
        }
        if self.document.has_structural_edits() {
            return Err(Error::Unavailable(
                "Pending edits that move bytes need their own edit transaction",
            ));
        }
        self.document.finish_bulk();
        self.references.cancel();
        self.finish_block();
        if self.mode == ViewMode::Code {
            self.insert_mode = false;
        }
        self.edit_session = Some(Arc::new(()));
        Ok(())
    }

    /// Begin an edit with a verified crash journal. The recovered document
    /// is one undoable command, and only a separate save changes the file.
    pub fn resume_pending(
        &mut self,
        snapshot: Arc<dyn crate::EditSnapshot>,
        base_len: u64,
        expected_len: u64,
    ) -> Result<(), Error> {
        if self.read_only {
            return Err(Error::ReadOnly);
        }
        if self.is_editing() {
            return Err(Error::EditingInProgress);
        }
        self.document
            .restore_pending(snapshot, base_len, expected_len)?;
        self.resume_edit();
        Ok(())
    }

    /// Begin an edit with the changes of a save that did not finish. They
    /// are one undoable command, and only a separate save changes the file.
    pub fn resume_edits(&mut self, edits: &[LiteralReplacement]) -> Result<(), Error> {
        if self.read_only {
            return Err(Error::ReadOnly);
        }
        if self.is_editing() {
            return Err(Error::EditingInProgress);
        }
        self.document.replace_many_literal(edits)?;
        self.resume_edit();
        Ok(())
    }

    fn resume_edit(&mut self) {
        self.references.cancel();
        self.finish_block();
        self.set_mode(ViewMode::Hex);
        self.insert_mode = false;
        self.edit_session = Some(Arc::new(()));
        self.structure_changed();
    }

    /// Allow or refuse edits from now on, as when a question about an earlier
    /// edit of the file is settled. An open edit keeps its state.
    pub const fn set_read_only(&mut self, read_only: bool) {
        self.read_only = read_only || self.member.is_some();
    }

    /// Stage a reviewed ISO-2022-JP patch. Start an edit transaction when
    /// necessary and leave it open only after a successful change.
    pub fn stage_iso_text_patch(
        &mut self,
        preview: &crate::encoding::IsoPatchPreview,
    ) -> Result<bool, Error> {
        let replacement = preview.checked_replacement(&self.document)?;
        if self.is_editing() {
            return self.replace_many_literal(&[replacement]);
        }
        if self.document.is_dirty() {
            return Err(Error::Unavailable(
                "Resolve pending edits before opening Text edit mode",
            ));
        }
        // Validate the review before BeginEdit creates a fresh layout. This
        // transition leaves clean source bytes intact, so the checked splice
        // can be staged within the same exclusive editor borrow.
        self.dispatch(Command::BeginEdit)?;
        let result = self.replace_many_literal(&[replacement]);
        if !matches!(result, Ok(true)) {
            self.dispatch(Command::DiscardEdit)?;
        }
        result
    }

    #[must_use]
    pub const fn cursor(&self) -> FileOffset {
        self.cursor
    }

    #[must_use]
    pub const fn mode(&self) -> ViewMode {
        self.mode
    }

    #[must_use]
    pub const fn is_editing(&self) -> bool {
        self.edit_session.is_some()
    }

    /// A Hex edit in this mode accepts insertion positions through EOF.
    #[must_use]
    pub const fn is_inserting(&self) -> bool {
        self.insert_mode
    }

    #[must_use]
    pub const fn is_read_only(&self) -> bool {
        self.read_only
    }

    #[must_use]
    pub fn block_selection(&self) -> Option<BlockSelection> {
        self.block?
            .selection(self.block_cursor(), self.document.len())
    }

    #[must_use]
    pub fn bookmark_marks(&self) -> [BookmarkMark; BOOKMARK_SLOTS] {
        self.bookmarks.marks(self.mode)
    }

    /// Inspect the current logical generation; parser failures preserve raw access.
    pub fn refresh_analysis(&mut self) {
        if self.mode == ViewMode::Code {
            self.analysis.refresh_code(&mut self.document);
        } else {
            self.analysis.refresh(&mut self.document);
        }
    }

    /// Prepare format metadata privately and publish it only if the operation
    /// remains current and uncanceled. Symbol rows are included on request.
    pub fn prepare_analysis(
        &mut self,
        include_symbols: bool,
        canceled: &AtomicBool,
    ) -> Result<AnalysisPreparation, Error> {
        self.analysis
            .prepare_cancellable(&mut self.document, include_symbols, canceled)
            .map(|prepared| AnalysisPreparation { prepared })
    }

    /// Adopt a complete preparation only if its captured document revision is
    /// still current. A stale completion leaves the active analysis untouched.
    pub fn apply_analysis(&mut self, preparation: AnalysisPreparation) -> Result<(), Error> {
        self.analysis.apply_prepared(
            &self.document,
            preparation.prepared,
            self.mode == ViewMode::Code,
        )
    }

    #[must_use]
    pub fn analysis_preparation_needed(&self, include_symbols: bool) -> bool {
        self.analysis
            .needs_preparation(&self.document, include_symbols)
    }

    /// Inspect a bounded range map for the current executable interpretation.
    pub fn file_layout_snapshot(&mut self) -> Result<FileLayoutSnapshot, Error> {
        self.refresh_analysis();
        let image = self.executable().ok_or_else(|| {
            analysis_error(
                self.analysis_problem()
                    .unwrap_or("no executable layout is available"),
            )
        })?;
        Ok(FileLayoutSnapshot {
            revision: self.document.revision()?,
            layout: image.file_layout().map_err(analysis_error)?,
        })
    }

    pub fn start_compressed_section(
        &mut self,
        reference: crate::formats::compressed::CompressedSectionRef,
    ) -> Result<crate::formats::compressed::DecodeSection, crate::formats::FormatError> {
        self.refresh_analysis();
        let image = self
            .executable()
            .ok_or(crate::formats::FormatError::Unsupported(
                "compressed bytes without a selected image",
            ))?;
        crate::formats::compressed::DecodeSection::start(image, reference)
    }

    pub fn step_compressed_section(
        &mut self,
        job: &mut crate::formats::compressed::DecodeSection,
    ) -> Result<Option<crate::formats::compressed::DecodedSection>, crate::formats::FormatError>
    {
        if !self
            .executable()
            .is_some_and(|image| job.is_current(self.document.generation(), image))
        {
            return Err(crate::formats::FormatError::Unsupported(
                "stale compressed byte selection",
            ));
        }
        job.step(&mut self.document)
    }

    pub fn start_linear_range(
        &mut self,
        reference: crate::formats::LinearRangeRef,
    ) -> Result<crate::formats::DecodeLinearRange, crate::formats::FormatError> {
        self.refresh_analysis();
        let image = self
            .executable()
            .ok_or(crate::formats::FormatError::Unsupported(
                "logical page range without a selected image",
            ))?;
        crate::formats::DecodeLinearRange::start(image, reference)
    }

    pub fn step_linear_range(
        &mut self,
        job: &mut crate::formats::DecodeLinearRange,
    ) -> Result<Option<crate::formats::DecodedLinearRange>, crate::formats::FormatError> {
        if !self
            .executable()
            .is_some_and(|image| job.is_current(self.document.generation(), image))
        {
            return Err(crate::formats::FormatError::Unsupported(
                "stale logical page range",
            ));
        }
        job.step(&mut self.document)
    }

    /// Read bounded symbol tables explicitly for symbol navigation.
    pub fn refresh_symbols(&mut self) {
        self.analysis.refresh_symbols(&mut self.document);
    }

    /// Check the PE header's F7 and F9 keys once per analysis revision.
    /// This does not load names, follow targets, or replace a symbol table.
    pub fn prepare_pe_summary(
        &mut self,
        canceled: &AtomicBool,
    ) -> Result<AnalysisPreparation, Error> {
        self.analysis
            .prepare_pe_summary(&mut self.document, canceled)
            .map(|prepared| AnalysisPreparation { prepared })
    }

    /// Synchronous equivalent for frontends without an input worker.
    pub fn refresh_pe_summary(&mut self) -> Result<(), Error> {
        let prepared = self.prepare_pe_summary(&AtomicBool::new(false))?;
        self.apply_analysis(prepared)
    }

    /// Stored row availability or the error from this revision's F8 probe.
    #[must_use]
    pub fn pe_summary_rows(&self) -> Option<Result<PeSymbolRows, &str>> {
        self.analysis
            .pe_summary
            .as_ref()
            .filter(|_| self.analysis.is_current(&self.document))
            .map(|result| result.as_ref().copied().map_err(String::as_str))
    }

    /// Read the stored PE import tables without resolving bound values. A
    /// damaged table keeps its rows and says where the reading stopped.
    pub fn pe_raw_imports(&mut self) -> Result<Vec<PeRawImport>, FormatError> {
        let image = self
            .analysis
            .executable
            .as_ref()
            .filter(|_| self.analysis.is_current(&self.document))
            .ok_or(FormatError::Unsupported("import tables without an image"))?;
        inspect_pe_raw_imports(&mut self.document, image)
    }

    /// Prepare names for checked PE import operands in the visible Code rows.
    pub fn prepare_code_imports(&mut self, rows: &[CodeRow]) {
        self.analysis.prepare_code_imports(&mut self.document, rows);
    }

    /// Look up the current image's unique import slot without resolving its target.
    #[must_use]
    pub fn code_import_name(&self, address: VirtualAddress) -> Option<&crate::symbols::Symbol> {
        self.analysis
            .pe_code_imports
            .as_ref()
            .filter(|_| self.analysis.is_current(&self.document))?
            .get(&address)?
            .as_ref()
    }

    #[must_use]
    pub fn symbols(&self) -> Option<&SymbolTable> {
        self.analysis
            .symbols
            .as_ref()
            .filter(|_| self.analysis.is_current(&self.document))
    }

    #[must_use]
    pub fn symbol_problem(&self) -> Option<&str> {
        self.analysis
            .symbol_problem
            .as_deref()
            .filter(|_| self.analysis.is_current(&self.document))
    }

    #[must_use]
    pub fn executable(&self) -> Option<&Executable> {
        self.analysis
            .executable
            .as_ref()
            .filter(|_| self.analysis.is_current(&self.document))
    }

    /// Why Entry stands on a function descriptor in Hex and not on the code:
    /// the descriptor leads to no code of the file.
    #[must_use]
    pub fn entry_problem(&self) -> Option<&'static str> {
        let problem = self.executable()?.entry_descriptor()?.err()?;
        let entry = self.analysis.entry_offset(self.document.len()).ok()?;
        (self.mode == ViewMode::Hex && self.cursor == entry).then_some(problem)
    }

    /// HIEW 8.63's MZ reading of the first bytes when the document has no
    /// executable (UX register FK-19). It is never an executable for Hex,
    /// Decode or addressing.
    /// [`Self::refresh_raw_dos_header`] reads it; until then it is absent.
    #[must_use]
    pub fn raw_dos_header(&self) -> Option<&Executable> {
        if self.executable().is_some() || self.analysis_problem().is_some() {
            return None;
        }
        self.analysis.raw_dos.as_ref().filter(|image| {
            self.analysis.is_current(&self.document)
                && image.generation == self.document.generation()
        })
    }

    /// Read the first 40h bytes for HIEW's MZ window when the current
    /// analysis found no executable format. A recognized but malformed file
    /// keeps its explanation instead. Only F8 needs the reading, so other
    /// views never read these bytes.
    pub fn refresh_raw_dos_header(&mut self) {
        if self.executable().is_some()
            || self.analysis_problem().is_some()
            || !self.analysis.is_current(&self.document)
            || self.raw_dos_header().is_some()
        {
            return;
        }
        self.analysis.raw_dos = crate::formats::raw_dos_header(&mut self.document).ok();
    }

    /// The tolerant reading of a recognized header that strict parsing
    /// refused (UX register HDR-05): the whole file, or the newer header
    /// that `e_lfanew` names behind a DOS program that strict parsing kept
    /// instead. It is never an executable for Hex, Decode or addressing.
    /// [`Self::refresh_header_inspection`] reads it; until then it is absent.
    #[must_use]
    pub fn header_inspection(&self) -> Option<&Executable> {
        self.inspection_problem()?;
        self.analysis.inspected.as_ref().filter(|image| {
            self.analysis.is_current(&self.document)
                && image.generation == self.document.generation()
        })
    }

    /// Read the stored header when strict parsing refused a recognized
    /// format. Only F8 needs the reading, so other views never read it.
    pub fn refresh_header_inspection(&mut self) {
        if !self.analysis.is_current(&self.document) || self.header_inspection().is_some() {
            return;
        }
        let Some(problem) = self.inspection_problem().map(str::to_owned) else {
            return;
        };
        // Behind a DOS program, only a reading of the rejected newer header
        // takes the place of the program's MZ window.
        let program = self.executable().is_some();
        let member = self.analysis.interpretation.slice;
        self.analysis.inspected =
            crate::formats::inspect_header_member(&mut self.document, &problem, member)
                .ok()
                .flatten()
                .filter(|image| !(program && image.is_raw_dos_header()));
    }

    /// Read member `index` of a universal Mach-O file whose header strict
    /// parsing refused (UX register HDR-05), and move to its first byte.
    /// The current member stays when that member has no stored thin header
    /// whose directory row passes its checks.
    pub fn select_inspected_member(&mut self, index: usize) -> Result<(), Error> {
        let previous = self.analysis.interpretation.slice;
        let read = |editor: &mut Self, member| {
            editor.analysis.interpretation.slice = member;
            editor.analysis.invalidate();
            editor.refresh_analysis();
            editor.refresh_header_inspection();
            editor
                .executable()
                .or_else(|| editor.header_inspection())
                .filter(|image| image.selected_slice == Some(index))
                .map(|image| image.slice.offset)
        };
        if let Some(start) = read(self, Some(index)) {
            self.cursor = start;
            self.clear_navigation_history();
            return Ok(());
        }
        read(self, previous);
        Err(analysis_error(format!(
            "universal member {index} has no thin Mach-O header to read"
        )))
    }

    /// The alerts that HIEW 8.63 shows, in order, when it opens this file
    /// (UX register HDR-08 and the open alerts after it). They read header
    /// bytes and a few tables and do not need the analysis.
    pub fn open_alerts(&mut self) -> Vec<crate::formats::OpenAlert> {
        crate::formats::open_alerts(&mut self.document).unwrap_or_default()
    }

    /// HIEW 8.63's alert when Enter picks member `index` of a universal
    /// Mach-O (UX register MACHO-04 and MACHO-05).
    pub fn universal_member_alert(&mut self, index: usize) -> Option<String> {
        crate::formats::universal_member_alert(&mut self.document, index)
            .ok()
            .flatten()
            .map(|alert| alert.message)
    }

    /// The parser's own message for the status row after HIEW's open alerts
    /// close: why strict parsing refused the header, else the first problem
    /// that hiewbie's parser reports about a table an alert names. An
    /// unusual ELF stride has a note even when the table remains readable.
    pub fn open_alert_problem(&mut self) -> Option<String> {
        use crate::formats::{OpenAlertSubject, StructureKind, StructureStatus};

        self.refresh_analysis();
        if let Some(problem) = self.inspection_problem() {
            return Some(problem.to_owned());
        }
        for subject in self.open_alerts().into_iter().map(|alert| alert.subject) {
            let directory = match subject {
                OpenAlertSubject::Header => {
                    if let Some(note) = self
                        .executable()
                        .and_then(|image| image.elf_header_note("ELF.ProgramHeaderEntrySize"))
                    {
                        return Some(note);
                    }
                    continue;
                }
                OpenAlertSubject::Symbols => {
                    self.refresh_symbols();
                    match self.symbol_problem() {
                        Some(problem) => return Some(problem.to_owned()),
                        None => continue,
                    }
                }
                OpenAlertSubject::Sections => {
                    let problem = self.executable().and_then(|image| {
                        if let Some(note) = image.elf_header_note("ELF.SectionHeaderEntrySize") {
                            return Some(note);
                        }
                        image.records.iter().find_map(|record| {
                            (record.name == "ELF.SectionTable"
                                && record.status == StructureStatus::Unsupported)
                                .then(|| record.detail.clone())
                        })
                    });
                    match problem {
                        Some(problem) => return Some(problem),
                        None => continue,
                    }
                }
                OpenAlertSubject::Import => 1,
                OpenAlertSubject::Resource => 2,
                OpenAlertSubject::Tls => 9,
            };
            // A directory that maps to no file bytes, or a resource or TLS
            // directory that its parser refused. Those parsers mark the
            // directory interpreted when they read it whole and append their
            // error to the row otherwise; the import directory row stays
            // unsupported either way.
            let problem = self.executable().and_then(|image| {
                image.records.iter().find_map(|record| {
                    if !matches!(record.kind, StructureKind::PeDirectory { index, .. } if index == directory)
                        || record.status != StructureStatus::Unsupported
                    {
                        return None;
                    }
                    match record.target {
                        None => Some(format!("{}: {}", record.name, record.detail)),
                        Some(_) if directory != 1 => record
                            .detail
                            .rsplit_once("; ")
                            .map(|(_, error)| format!("{}: {error}", record.name)),
                        Some(_) => None,
                    }
                })
            });
            if problem.is_some() {
                return problem;
            }
        }
        None
    }

    /// Why strict parsing refused the header that F8 reads tolerantly: the
    /// whole image, or the newer header behind a checked DOS program.
    #[must_use]
    pub fn inspection_problem(&self) -> Option<&str> {
        match self.executable() {
            Some(image) => image.rejected_header.as_deref(),
            None => self.analysis_problem(),
        }
    }

    #[must_use]
    pub fn analysis_problem(&self) -> Option<&str> {
        self.analysis
            .problem
            .as_deref()
            .filter(|_| self.analysis.is_current(&self.document))
    }

    /// Explicit architecture selection. An absent value uses automatic inference.
    #[must_use]
    pub const fn decode_mode_override(&self) -> Option<DecodeMode> {
        self.analysis.interpretation.mode
    }

    /// Give Code the decoders of the loaded extensions (ADR 0015). Without
    /// them, an architecture that they declared shows its bytes as data.
    pub fn set_decoders(
        &mut self,
        decoders: Option<std::sync::Arc<dyn crate::instructions::Decoders>>,
    ) {
        self.analysis.set_decoders(decoders);
        self.analysis.reset_code_window();
    }

    /// Give a decoder with a `config=` line the file that the user chose, and
    /// decode with it. Record 0 is at the cursor. When the plugin does not
    /// take the file, everything stays as it was.
    pub fn configure_decoder(
        &mut self,
        name: crate::instructions::ContributedName,
        file: &[u8],
    ) -> Result<Effect, Error> {
        self.refresh_analysis();
        self.analysis
            .configure_decoder(name, file, self.cursor)
            .map_err(Error::Analysis)?;
        self.interrupt_recording("The file of a decoder has no portable command");
        self.dispatch(Command::SetDecodeMode(Some(DecodeMode::Contributed(name))))
    }

    /// Whether the decoder has a `config=` line.
    fn decoder_takes_file(&self, name: crate::instructions::ContributedName) -> bool {
        self.analysis
            .contributed
            .architecture(name)
            .is_some_and(|architecture| architecture.config.is_some())
    }

    /// What a configured decoder made of the user's file, and the offset of
    /// record 0. `None` until the decoder has a file.
    #[must_use]
    pub fn decoder_setup(
        &self,
        name: crate::instructions::ContributedName,
    ) -> Option<(&crate::instructions::DecoderSetup, FileOffset)> {
        let (known, setup) = self.analysis.contributed.configured(name)?;
        Some((setup, known.origin))
    }

    /// The architectures of the loaded extensions, `<plugin>.<decoder>`.
    #[must_use]
    pub fn contributed_architectures(&self) -> &[crate::instructions::ContributedArchitecture] {
        self.analysis.contributed.architectures()
    }

    /// The file range a headless decoder may read, or None for a raw input or
    /// an unrestricted decoder. Apply the same ELF checks as the Code view.
    pub fn decoder_code_range(
        &mut self,
        architecture: &crate::instructions::ContributedArchitecture,
        offset: FileOffset,
    ) -> Result<Option<std::ops::Range<u64>>, Error> {
        let Some(required) = architecture.elf_code.as_ref() else {
            return Ok(None);
        };
        self.refresh_analysis();
        self.analysis
            .elf_decoder_range(&mut self.document, required, offset)
    }

    /// The loaded architecture whose `machine=` line claims the open file, or
    /// the instruction set that the detectors found in raw bytes. The first
    /// loaded plugin wins, and an odd entry point selects its decoder of odd
    /// code addresses. Call `refresh_analysis` first.
    #[must_use]
    pub fn machine_decoder(&self) -> Option<&crate::instructions::ContributedArchitecture> {
        let declared = match self.executable() {
            Some(image) => image.machine_facts().is_some(),
            None => self.analysis.automatic_raw(),
        };
        if !declared {
            return None;
        }
        let name = self.analysis.machine_decoder()?;
        self.analysis.contributed.architecture(name)
    }

    /// The machine that the header names or that the detectors found in raw
    /// bytes, when hiewbie has no decoder of its own for it. An open file has
    /// none before `refresh_analysis` or its prepared form has read the header.
    #[must_use]
    pub fn machine_facts(&self) -> Option<crate::instructions::MachineFacts> {
        self.analysis.machine_facts()
    }

    /// Whether the extension supports the open file: a `format=` signature of
    /// its manifest matches the bytes, or a `machine=` line names the machine
    /// of [`Self::machine_facts`].
    pub fn is_claimed_by(&mut self, manifest: &AnalysisManifest) -> bool {
        let facts = self.machine_facts();
        facts.is_some_and(|facts| manifest.contributions.claims(&facts))
            || manifest.recognizes(&mut self.document)
    }

    /// The CPU profile that the file's header selects for its decoder.
    #[must_use]
    pub fn machine_profile(&self) -> Option<&crate::instructions::ContributedProfile> {
        self.header_profile(self.machine_decoder()?.name)
    }

    /// The CPU profile that the file's header selects for the decoder `name`:
    /// the one of the file, or one for its other instruction state. For the
    /// decoder of an extension's address map, the map names it.
    #[must_use]
    pub fn header_profile(
        &self,
        name: crate::instructions::ContributedName,
    ) -> Option<&crate::instructions::ContributedProfile> {
        let architecture = self.analysis.contributed.architecture(name)?;
        let mode = DecodeMode::Contributed(name);
        match self.analysis.file_profile(mode)? {
            CpuProfile::Contributed(name) => architecture
                .profiles
                .iter()
                .find(|profile| profile.name == name),
            _ => None,
        }
    }

    /// The decoder at a code target of `name` when it is another one, because
    /// the target has the other instruction state.
    #[must_use]
    pub fn exchange_decoder(
        &self,
        name: crate::instructions::ContributedName,
        target: &crate::instructions::StaticTarget,
    ) -> Option<crate::instructions::ContributedName> {
        let states = self
            .analysis
            .contributed
            .architecture(name)
            .is_some_and(crate::instructions::ContributedArchitecture::has_states);
        let decoder = (states && target.kind.is_code())
            .then(|| self.analysis.contributed.state_decoder(name, target.odd))?;
        (decoder != name).then_some(decoder)
    }

    /// Whether the rows of Code are those of an ELF or COFF object, which
    /// have file offsets in place of addresses.
    #[must_use]
    pub fn shows_object_file(&self) -> bool {
        self.analysis.shows_object_file()
    }

    /// Whether relocations of an object file can change the branches in the
    /// rows of Code. A Mach-O object counts too.
    #[must_use]
    pub fn has_object_links(&self) -> bool {
        self.analysis.has_object_links()
    }

    /// Give `instruction`, which the decoder `name` read from `bytes` at
    /// `offset`, the text and the target of its row in Code. A relocation of
    /// an object file can change the ones that the bytes hold. A target that
    /// the file does not have goes away.
    pub fn link_instruction(
        &mut self,
        name: crate::instructions::ContributedName,
        place: (FileOffset, VirtualAddress),
        bytes: &[u8],
        instruction: &mut crate::instructions::ContributedInstruction,
    ) -> Result<BranchLink, Error> {
        self.analysis
            .link_contributed(&mut self.document, name, place, bytes, instruction)
    }

    /// Why Code cannot decode a contributed architecture now: its extension
    /// is not loaded, or it stopped for this document.
    #[must_use]
    pub fn contributed_problem(
        &self,
        name: crate::instructions::ContributedName,
    ) -> Option<String> {
        self.analysis.contributed.problem(name)
    }

    /// Put the changes of a checked patch into the edit, as one step of Undo.
    pub fn apply_patch(&mut self, patch: &crate::patch::PatchFile) -> Result<(), Error> {
        if !self.is_editing() {
            self.dispatch(Command::BeginEdit)?;
        }
        self.document.apply_patch(patch)?;
        self.interrupt_recording("A patch file has no portable command");
        self.structure_changed();
        self.cursor = self.clamp(self.cursor.get());
        Ok(())
    }

    /// Switch a group of changes on or off, as one step of Undo. Returns false when
    /// the document has that state already.
    pub fn switch_patch_group(
        &mut self,
        group: &crate::patch::PatchGroup,
        on: bool,
    ) -> Result<bool, Error> {
        if !self.is_editing() {
            self.dispatch(Command::BeginEdit)?;
        }
        let changed = self.document.switch_group(group, on)?;
        if changed {
            self.interrupt_recording("A patch group has no portable command");
        }
        Ok(changed)
    }

    /// Switch all groups as their `enabled` says, as one step of Undo. One group that
    /// cannot be switched stops all.
    pub fn choose_patch_groups(
        &mut self,
        groups: &[crate::patch::PatchGroup],
    ) -> Result<bool, Error> {
        if !self.is_editing() {
            self.dispatch(Command::BeginEdit)?;
        }
        let changed = self.document.choose_groups(groups)?;
        if changed {
            self.interrupt_recording("A patch group has no portable command");
        }
        Ok(changed)
    }

    /// Take back the changes of `plan` with these indexes. One Undo brings them
    /// again.
    pub fn take_back_changes(
        &mut self,
        plan: &crate::patch::PatchPlan,
        chosen: &std::collections::BTreeSet<usize>,
    ) -> Result<bool, Error> {
        self.require_editing()?;
        let moved = chosen
            .iter()
            .filter_map(|&at| plan.ranges().get(at))
            .any(|change| change.original.len != change.current.len);
        let changed = self.document.take_back(plan, chosen)?;
        if changed {
            self.interrupt_recording("The list of changes has no portable command");
            if moved {
                self.structure_changed();
            }
            self.cursor = self.clamp(self.cursor.get());
        }
        Ok(changed)
    }

    /// Bytes from one instruction of `mode` to the next one that can start,
    /// which for a contributed architecture is its declared alignment.
    #[must_use]
    pub fn instruction_alignment(&self, mode: DecodeMode) -> usize {
        self.analysis.step_alignment(mode)
    }

    /// Give the analysis the address maps of the loaded extensions (ADR 0015).
    /// Without them, the document uses its built-in or raw mapping.
    pub fn set_address_maps(
        &mut self,
        maps: Option<std::sync::Arc<dyn crate::address_map::AddressMaps>>,
    ) {
        self.analysis.set_address_maps(maps);
    }

    /// Apply the address map of a loaded extension to the document.
    /// `refresh_analysis` does this too. [`Self::apply_analysis`] does not,
    /// because it calls no extension. Without a change since the last call
    /// this one costs a comparison.
    pub fn refresh_address_map(&mut self) {
        self.analysis.refresh_map(&mut self.document);
    }

    /// The address spaces of the loaded extensions, `<plugin>.<space>`.
    #[must_use]
    pub fn address_spaces(&self) -> &[ContributedAddressSpace] {
        self.analysis.maps.spaces()
    }

    /// Which extension map the user chose.
    #[must_use]
    pub const fn address_map_choice(&self) -> MapChoice {
        self.analysis.interpretation.map
    }

    /// The extension's address map that applies to the document as of the
    /// last refresh, with its space.
    #[must_use]
    pub fn address_map(&self) -> Option<(&ContributedAddressSpace, &AddressMap)> {
        self.analysis
            .active_map()
            .map(|active| (&active.space, active.map.as_ref()))
    }

    /// The active address map as a view with file offsets needs it.
    pub(crate) fn map_offsets(&self) -> Option<MapOffsets<'_>> {
        self.analysis.map_offsets(self.document.len())
    }

    /// The bank the user selected for a slot, `None` for the plugin's choice.
    #[must_use]
    pub fn selected_bank(&self, slot: usize) -> Option<usize> {
        self.analysis
            .map_view
            .banks
            .get(slot)
            .copied()
            .flatten()
            .map(usize::from)
    }

    /// The banks that the user selected in the map of `plugin`, for the
    /// calls of its other contributions. None while another map applies.
    #[must_use]
    pub fn selected_banks(&self, plugin: &str) -> crate::address_map::BankSelection {
        self.analysis
            .active_map()
            .filter(|active| active.space.name.plugin() == plugin)
            .map(|_| self.analysis.map_view.banks)
            .unwrap_or_default()
    }

    /// Whether the editor can do what a format view of `plugin` asks for. A
    /// view uses the address map of its own plugin only.
    ///
    /// # Errors
    ///
    /// Says what is in the way.
    pub fn check_screen_action(
        &self,
        plugin: &str,
        action: crate::extension_screen::ScreenAction,
    ) -> Result<(), Error> {
        use crate::extension_screen::ScreenAction;
        let mapped = matches!(
            action,
            ScreenAction::Bank { .. } | ScreenAction::Address(..)
        );
        let own = |(space, _): (&ContributedAddressSpace, _)| space.name.plugin() == plugin;
        if mapped && !self.address_map().is_some_and(own) {
            return Err(Error::Unavailable(
                "The address map of this extension does not apply to the file",
            ));
        }
        let marks = matches!(action, ScreenAction::Bank { .. } | ScreenAction::Mark(_));
        if marks && self.is_editing() {
            return Err(Error::Unavailable("Save or undo the open edit first"));
        }
        Ok(())
    }

    /// Why the extension's map that would apply does not, such as a plugin
    /// that stopped for this document.
    #[must_use]
    pub fn address_map_problem(&self) -> Option<&str> {
        self.analysis.maps.problem()
    }

    /// Whether the map of a plugin failed for the document. A plugin without a
    /// map for the file did not.
    #[must_use]
    pub fn address_map_failed(&self) -> bool {
        self.analysis.maps.failed()
    }

    /// Give the editor the format views of the loaded extensions (ADR 0015).
    /// A choice of a view that is no longer loaded stays, and F8 says why it
    /// does not apply.
    pub fn set_format_views(&mut self, views: Vec<crate::format_view::ContributedFormatView>) {
        self.analysis.format_views.views = views;
    }

    /// The format views of the loaded extensions.
    #[must_use]
    pub fn format_views(&self) -> &[crate::format_view::ContributedFormatView] {
        &self.analysis.format_views.views
    }

    /// Which extension's view the user chose for F8.
    #[must_use]
    pub const fn format_view_choice(&self) -> crate::format_view::ViewChoice {
        self.analysis.format_views.choice
    }

    /// The extension's view that F8 opens now, or why the one the user chose
    /// cannot open. With the automatic choice a view applies by the rule of
    /// address maps: to a file that no built-in format claims, without raw
    /// addressing, a raw base or a DOS `.COM` choice, whose bytes match one of
    /// the plugin's `format=` signatures. While the automatically chosen map
    /// of a plugin stays through edits of those bytes, its view stays with it.
    pub fn format_view(
        &mut self,
    ) -> Result<Option<crate::format_view::ContributedFormatView>, String> {
        use crate::format_view::ViewChoice;
        self.refresh_analysis();
        let views = &self.analysis.format_views;
        match views.choice {
            ViewChoice::Off => Ok(None),
            ViewChoice::Selected(plugin) => views
                .views
                .iter()
                .find(|view| view.plugin == plugin)
                .cloned()
                .map(Some)
                .ok_or_else(|| format!("No loaded extension shows the format view {plugin}")),
            ViewChoice::Auto => {
                let interpretation = &self.analysis.interpretation;
                if !self.analysis.automatic_raw()
                    || interpretation.base.is_some()
                    || interpretation.dos_com
                {
                    return Ok(None);
                }
                let kept = self.analysis.kept_map_plugin(&mut self.document);
                let document = &mut self.document;
                Ok(views
                    .views
                    .iter()
                    .find(|view| kept == Some(view.plugin.plugin()))
                    .or_else(|| {
                        views.views.iter().find(|view| {
                            view.signatures
                                .iter()
                                .any(|signature| signature.matches(document))
                        })
                    })
                    .cloned())
            }
        }
    }

    /// Give the editor the pixel views of the loaded extensions (ADR 0015).
    /// A choice of a view that is no longer loaded stays, and opening the
    /// view says why it does not apply. A view that stopped for this
    /// document stays stopped while it is loaded.
    pub fn set_pixel_views(&mut self, views: Vec<crate::pixels::ContributedPixelView>) {
        let state = &mut self.analysis.pixel_views;
        state
            .stopped
            .retain(|(name, _)| views.iter().any(|view| view.name == *name));
        state.views = views;
    }

    /// The plugin of the pixel view `name` failed: the view does not open
    /// again for this document until the plugin loads again.
    pub fn stop_pixel_view(&mut self, name: crate::instructions::ContributedName, reason: String) {
        let stopped = &mut self.analysis.pixel_views.stopped;
        if !stopped.iter().any(|(stopped, _)| *stopped == name) {
            stopped.push((name, reason));
        }
    }

    /// The pixel views of the loaded extensions.
    #[must_use]
    pub fn pixel_views(&self) -> &[crate::pixels::ContributedPixelView] {
        &self.analysis.pixel_views.views
    }

    /// Which extensions' pixel views the user lets open.
    #[must_use]
    pub const fn pixel_view_choice(&self) -> crate::pixels::PixelChoice {
        self.analysis.pixel_views.choice
    }

    /// Whether the pixel view `name` opens for this document, or why not.
    /// The view the user chose by name opens for any file. With the
    /// automatic choice a view applies by the rule of address maps and
    /// format views: to a file that no built-in format claims, without raw
    /// addressing, a raw base or a DOS `.COM` choice, whose bytes match one
    /// of the plugin's `format=` signatures.
    pub fn pixel_view_applies(
        &mut self,
        name: crate::instructions::ContributedName,
    ) -> Result<(), String> {
        use crate::pixels::PixelChoice;
        self.refresh_analysis();
        let views = &self.analysis.pixel_views;
        let view = views
            .views
            .iter()
            .find(|view| view.name == name)
            .ok_or_else(|| format!("No loaded extension shows the pixel view {name}"))?;
        if let Some((_, reason)) = views.stopped.iter().find(|(stopped, _)| *stopped == name) {
            return Err(format!("{name} stopped for this document: {reason}"));
        }
        match views.choice {
            PixelChoice::Off => {
                return Err(
                    "Pixel views of extensions are off; see analysis.set-pixel-view".into(),
                );
            }
            PixelChoice::Selected(chosen) if chosen == name => return Ok(()),
            PixelChoice::Selected(_) | PixelChoice::Auto => {}
        }
        let interpretation = &self.analysis.interpretation;
        let raw = self.analysis.automatic_raw()
            && interpretation.base.is_none()
            && !interpretation.dos_com;
        let document = &mut self.document;
        if raw
            && view
                .signatures
                .iter()
                .any(|signature| signature.matches(document))
        {
            return Ok(());
        }
        // The view is for files of its format that no built-in format
        // claims; the user can name it for any other.
        Err(format!(
            "{} does not apply to this file; see analysis.set-pixel-view",
            view.title
        ))
    }

    /// Retained while another ISA is selected. DecodeContext reports only active profiles.
    #[must_use]
    pub const fn cpu_profile_override(&self) -> Option<CpuProfile> {
        self.analysis.interpretation.cpu
    }

    /// Explicit ARM revision profile, kept across ARM/Thumb state exchanges.
    #[must_use]
    pub const fn arm_revision_override(&self) -> Option<ArmRevision> {
        self.analysis.interpretation.arm_revision
    }

    /// Set a decoder preference for unrecognized bytes. Image metadata retains
    /// precedence, and explicit decoder overrides remain independent.
    pub fn set_raw_decode_default(&mut self, mode: Option<crate::instructions::DecodeMode>) {
        if self.analysis.raw_decode_default != mode {
            self.analysis.raw_decode_default = mode;
            self.analysis.reset_code_window();
            self.references.cancel();
            self.references.resume = None;
            self.reference_list = None;
            self.clear_navigation_history();
        }
    }

    /// Detect the instruction set of unrecognized bytes (UX register RAW-01).
    /// As in HIEW, the file start is read once, when the file opens. Image
    /// metadata and explicit decoder choices keep precedence.
    pub fn set_raw_detection(&mut self, detection: RawDetection) -> Result<(), Error> {
        let mut prefix = [0; crate::raw_detection::PREFIX];
        let read = if detection == RawDetection::default() {
            0
        } else {
            self.document.read_at(FileOffset::new(0), &mut prefix)?
        };
        let prefix = &prefix[..read];
        let hiew_arm =
            detection.hiew_arm && crate::raw_detection::hiew_arm_code(prefix, self.document.len());
        let candidate = (detection.detectors && !hiew_arm)
            .then(|| crate::raw_detection::detect(prefix))
            .flatten();
        let detected = if hiew_arm {
            Some(crate::instructions::DecodeMode::Arm)
        } else {
            candidate.and_then(|found| found.architecture.decode_mode())
        };
        let bound = self.analysis.contributed.bound();
        self.analysis.raw_candidate = candidate;
        self.analysis.bind_machine();
        if self.analysis.raw_detected != detected || self.analysis.contributed.bound() != bound {
            self.analysis.raw_detected = detected;
            self.analysis.reset_code_window();
            self.references.cancel();
            self.references.resume = None;
            self.reference_list = None;
            self.clear_navigation_history();
        }
        Ok(())
    }

    /// What hiewbie's detectors found in raw bytes, also when no decoder exists
    /// for it. Absent for a recognized image. Call `refresh_analysis` first.
    #[must_use]
    pub fn raw_candidate(&self) -> Option<crate::raw_detection::Candidate> {
        self.analysis
            .raw_candidate
            .filter(|_| self.analysis.automatic_raw())
    }

    /// Explicit instruction byte order. An absent value uses format metadata.
    #[must_use]
    pub const fn endian_override(&self) -> Option<Endian> {
        self.analysis.interpretation.endian
    }

    /// The decoder Code uses when none is chosen. Call `refresh_analysis` first.
    #[must_use]
    pub fn automatic_decode_mode(&self) -> Option<crate::instructions::DecodeMode> {
        self.analysis.inferred_mode()
    }

    /// Call `refresh_analysis` first when asking for inferred metadata directly.
    #[must_use]
    pub fn decode_context(&self) -> DecodeContext {
        self.analysis.context_at(&self.document, self.cursor)
    }

    /// Show `bank` in `slot` of the extension's map. The cursor keeps its
    /// address when the slot shows it, so the same window shows the new bank.
    fn select_bank(&mut self, slot: usize, bank: usize) -> Result<Effect, Error> {
        if self.is_editing() {
            return Err(Error::EditingInProgress);
        }
        self.refresh_analysis();
        let origin = self.navigation_position();
        let address = self.analysis.active_map().and_then(|active| {
            let address = self.analysis.map_address(active, self.cursor)?;
            let shown = active.map.window_slot(address) == Some(slot);
            shown.then_some(address)
        });
        let decoder = self.analysis.map_decoder();
        self.analysis.select_bank(slot, bank)?;
        self.analysis.reference_revision = self.analysis.reference_revision.saturating_add(1);
        self.refresh_analysis();
        // The instruction mode of a followed branch belongs to the decoder of the
        // other bank.
        if self.analysis.map_decoder() != decoder {
            self.analysis.symbol_mode = None;
        }
        let active = self.analysis.active_map().ok_or_else(|| {
            analysis_error(
                self.analysis
                    .maps
                    .problem()
                    .unwrap_or("the extension's address map no longer applies"),
            )
        })?;
        if let Some(address) = address
            && let Ok(offset) =
                self.analysis
                    .map_offset(active, VirtualAddress::new(address), self.document.len())
        {
            self.cursor = offset;
        }
        self.analysis.reset_code_window();
        self.remember_navigation(origin);
        Ok(Effect::PositionViewport(self.cursor))
    }

    /// Reason an interactive control is unavailable in the current editor state.
    #[must_use]
    pub fn view_control_unavailable(&self, control: ViewControl) -> Option<&'static str> {
        use ViewControl::*;

        match control {
            Crypt(_) if self.mode == ViewMode::Text => Some("Use Hex or Code mode for Crypt"),
            Crypt(TransformAction::Block) if self.is_editing() => {
                Some("Finish the edit transaction first")
            }
            Crypt(TransformAction::Block)
                if self.block_selection().is_none_or(|block| block.is_marking) =>
            {
                Some("Finish marking a block before opening CryBlk")
            }
            Crypt(TransformAction::Value | TransformAction::Settings) if !self.is_editing() => {
                Some("Begin an edit transaction first")
            }
            Insert if self.mode == ViewMode::Text => Some("Available in Hex or Decode"),
            Insert if self.is_read_only() => Some("The document is read-only"),
            TextWrap | TextLineFeed | TextTables | TextEncoding | TextTabs | TextRuler
            | TextScreenRuler
                if self.mode != ViewMode::Text || self.is_editing() =>
            {
                Some("Available in Text view")
            }
            HexRowWidth | AlignHexRow | ShiftBlockBack | ShiftBlockForward
                if self.mode != ViewMode::Hex || self.is_editing() =>
            {
                Some("Available in Hex view")
            }
            ShiftBlockBack | ShiftBlockForward
                if self.block_selection().is_none_or(|block| block.is_marking) =>
            {
                Some("Finish marking a block first")
            }
            CopyBlockBytes | CopyBlockText if self.mode == ViewMode::Text => {
                Some("Available in Hex or Decode")
            }
            CopyBlockBytes | CopyBlockText if self.is_editing() => {
                Some("Finish the edit transaction first")
            }
            CopyBlockBytes | CopyBlockText
                if self.block_selection().is_none_or(|block| block.is_marking) =>
            {
                Some("Finish marking a block first")
            }
            PasteDump | PasteNumbers if self.mode != ViewMode::Hex || !self.is_editing() => {
                Some("Available in Hex edit")
            }
            AddressMap if self.mode == ViewMode::Text => Some("Available in Hex or Decode"),
            AddressMap if self.analysis.active_map().is_none() => {
                Some("No extension address map applies to this document")
            }
            Mode | Goto | CopyAddress | Search | RepeatSearch | CountMatches | ReverseSearch
            | FindDifferentByte | Header | Profiles | Bitness | ToggleDisassembler | Quit
            | FileInformation | AddressMap
                if self.is_editing() =>
            {
                Some("Finish the edit transaction first")
            }
            NarrowOpcodeColumn
            | WidenOpcodeColumn
            | CodeRow
            | HighlightCode
            | ToggleCodeImportNames
            | ToggleNeOrdinalNames
                if self.mode != ViewMode::Code || self.is_editing() =>
            {
                Some("Available in Decode view")
            }
            Bitness if self.mode != ViewMode::Code => Some("Available in Code view"),
            Bitness
                if !self.decode_context().mode.is_some_and(|mode| {
                    mode.is_x86()
                        || matches!(
                            mode,
                            DecodeMode::Arm | DecodeMode::Thumb | DecodeMode::Aarch64
                        )
                }) =>
            {
                Some("Available for x86 and ARM")
            }
            ToggleDisassembler if self.mode != ViewMode::Code => Some("Available in Decode view"),
            ToggleDisassembler
                if !self.decode_context().mode.is_some_and(|mode| {
                    mode.is_x86()
                        || matches!(
                            mode,
                            DecodeMode::Arm | DecodeMode::Thumb | DecodeMode::Aarch64
                        )
                }) =>
            {
                Some("Available for x86 and ARM")
            }
            _ => None,
        }
    }

    /// Report known restrictions on starting reference scans or instruction edits.
    /// Refresh metadata before presenting analysis commands. This check reads no file bytes.
    #[must_use]
    pub fn analysis_command_unavailable(&self, command: Command) -> Option<&'static str> {
        let current = self.analysis.is_current(&self.document);
        let result = match command {
            Command::OpenInstructionRelocations => self.instruction_relocation_image().map(|_| ()),
            Command::FindReferences | Command::NextReference => {
                let resume = command == Command::NextReference;
                self.check_reference_view(resume, None).and_then(|()| {
                    if current {
                        self.prepare_reference_scan(resume, None).map(|_| ())
                    } else {
                        Ok(())
                    }
                })
            }
            Command::OpenAssembly | Command::NopInstruction => {
                let block = if command == Command::NopInstruction {
                    self.check_nop_block()
                } else {
                    Ok(())
                };
                block
                    .and_then(|()| self.require_code_edit())
                    .and_then(|()| {
                        if current {
                            self.check_assembly_site().map(|_| ())
                        } else {
                            Ok(())
                        }
                    })
            }
            _ => return None,
        };
        match result {
            Ok(()) => None,
            Err(Error::Unavailable(reason) | Error::Block(reason)) => Some(reason),
            Err(Error::Assembly(AssemblyError::UnsupportedProfile)) => {
                Some(assembly::UNSUPPORTED_PROFILE_REASON)
            }
            Err(Error::ReadOnly) => Some("the document is open read-only"),
            Err(Error::NotEditing) => Some("begin an edit transaction first"),
            Err(_) => Some("The current address cannot be analyzed"),
        }
    }

    /// Return the displacement used in the current address presentation.
    /// Virtual display hides a saved Base until file offsets are shown again.
    #[must_use]
    pub fn display_base(&self) -> DisplayBase {
        if self.show_file_offsets || !self.has_address_mapping() {
            self.display_base
        } else {
            DisplayBase::default()
        }
    }

    /// Whether the viewer is presenting file offsets for the interpreted image.
    #[must_use]
    pub fn shows_file_offsets(&self) -> bool {
        self.show_file_offsets && self.has_address_mapping()
    }

    /// Whether `mode` belongs to a loaded architecture with addresses of 32
    /// bits or more. A smaller one counts in banks or pages of its own.
    #[must_use]
    pub fn wide_contributed_addresses(&self, mode: Option<DecodeMode>) -> bool {
        matches!(mode, Some(DecodeMode::Contributed(name)) if self
            .contributed_architectures()
            .iter()
            .any(|loaded| loaded.name == name && loaded.address_bits >= 32))
    }

    /// Whether current analysis found no virtual addresses, so Global has
    /// nothing to switch.
    #[must_use]
    pub fn lacks_address_mapping(&self) -> bool {
        self.analysis.is_current(&self.document) && !self.has_address_mapping()
    }

    /// A built-in format or an extension's map gives the file addresses.
    fn has_address_mapping(&self) -> bool {
        self.executable().is_some() || self.analysis.active_map().is_some()
    }

    /// Return the underlying coordinate and whether the active viewport uses
    /// mapped addressing. Call `refresh_analysis` before rendering parsed data.
    #[must_use]
    pub fn view_address(&self, offset: FileOffset) -> (u64, bool) {
        if self.is_editing() || self.mode == ViewMode::Text || self.shows_file_offsets() {
            return (offset.get(), false);
        }
        if self.analysis.active_map().is_some()
            && let Ok((address, true)) = self.analysis.address_at(offset)
        {
            return (address.get(), true);
        }
        if let Some(image) = self.addressed_image() {
            return image
                .file_view_va(offset)
                .map_or((offset.get(), false), |va| (va.get(), true));
        }
        let context = self.decode_context();
        if self.mode == ViewMode::Code
            && context.raw
            && context.base.get() != 0
            && let Some(address) = context.base.get().checked_add(offset.get())
        {
            return (address, true);
        }
        (offset.get(), false)
    }

    /// The image whose addresses the view shows. Hex shows file offsets for
    /// the formats that are not in the list.
    fn addressed_image(&self) -> Option<&Executable> {
        self.executable().filter(|image| {
            self.mode == ViewMode::Code
                || matches!(
                    image.format,
                    BinaryFormat::Pe32
                        | BinaryFormat::Pe64
                        | BinaryFormat::Com
                        | BinaryFormat::Ne
                        | BinaryFormat::Le
                        | BinaryFormat::Lx
                        | BinaryFormat::Elf32
                        | BinaryFormat::Elf64
                        | BinaryFormat::MachO32
                        | BinaryFormat::MachO64
                        | BinaryFormat::Te32
                        | BinaryFormat::Te64
                        | BinaryFormat::TeUnknown
                )
        })
    }

    /// Whether the numbers of the view are addresses of the file and not file
    /// offsets, apart from places without an address.
    fn view_has_addresses(&self) -> bool {
        if self.is_editing() || self.mode == ViewMode::Text || self.shows_file_offsets() {
            return false;
        }
        if self.address_map().is_some() {
            return true;
        }
        if self.executable().is_some() {
            return self.addressed_image().is_some() && !self.shows_object_file();
        }
        self.mode == ViewMode::Code
            && (self.decode_context().base.get() != 0 || self.address_unit() > 1)
    }

    /// Return the visible address and whether it is mapped. An active Base
    /// projects physical positions into a signed display coordinate.
    #[must_use]
    pub fn presentation_address(&self, offset: FileOffset) -> (i128, bool) {
        let base = self.display_base();
        if base.delta() != 0 {
            (base.apply(offset.get()), false)
        } else {
            let (address, mapped) = self.view_address(offset);
            if let Some(address) = self.unit_address(address, mapped) {
                return (i128::from(address), true);
            }
            let bundle = self.bundle_layout().filter(|_| mapped);
            let address = bundle.map_or(address, |bundle| bundle.slot_address(address));
            (i128::from(address), mapped)
        }
    }

    /// Bytes of one address of the current decoder as Code shows it and Goto
    /// and the raw base read it, 1 for all but a decoder with a `unit=` line.
    #[must_use]
    pub fn address_unit(&self) -> u64 {
        self.analysis.address_unit()
    }

    /// Bytes of one address that the user types: that of the decoder, except
    /// in Hex and Text of an image or of a map, which show byte addresses.
    fn typed_unit(&self) -> u64 {
        let shows_bytes = self.mode != ViewMode::Code
            && (self.executable().is_some() || self.address_map().is_some());
        if shows_bytes { 1 } else { self.address_unit() }
    }

    /// The number that Code shows for the byte address of `view_address`, when
    /// the decoder counts addresses in units of several bytes. A raw file
    /// without a base has the offset for its address.
    #[must_use]
    pub fn unit_address(&self, address: u64, mapped: bool) -> Option<u64> {
        let unit = self.address_unit();
        let shown = self.mode == ViewMode::Code
            && !self.is_editing()
            && !self.shows_file_offsets()
            && (mapped || self.decode_context().raw && self.address_map().is_none());
        (unit > 1 && shown).then(|| address / unit)
    }

    /// The bundles of the code in Code, if the instruction set has any.
    #[must_use]
    pub fn bundle_layout(&self) -> Option<&BundleLayout> {
        if self.mode != ViewMode::Code {
            return None;
        }
        self.analysis.bundle_layout(self.decode_context().mode)
    }

    /// The place of a row in its bundle, if its instruction set has bundles.
    #[must_use]
    pub fn bundle_row(&self, row: &CodeRow) -> Option<BundleRow> {
        // A row of data has no slot.
        self.analysis
            .bundle_layout(row.mode)?
            .row(row.instruction.address, row.instruction.length)
    }

    /// Whether Code can start only at the bundles or the records of its
    /// instruction set.
    #[must_use]
    pub fn has_fixed_rows(&self) -> bool {
        self.bundle_layout().is_some() || self.record_start(self.cursor).is_some()
    }

    /// The start of the record with `offset`, in Code with a configured
    /// decoder.
    fn record_start(&self, offset: FileOffset) -> Option<FileOffset> {
        if self.mode != ViewMode::Code {
            return None;
        }
        let records = self.analysis.records(self.decode_context().mode)?;
        Some(records.row_start(offset))
    }

    /// The start of the slot when one starts at `offset`, otherwise the start
    /// of the bundle. The start of the record with a configured decoder.
    #[must_use]
    pub fn bundle_row_start(&self, offset: FileOffset) -> FileOffset {
        if let Some(start) = self.analysis.header_row_start(offset) {
            return start;
        }
        if let Some(start) = self.record_start(offset) {
            return start;
        }
        let start = self.bundle_start(offset);
        let at = (offset.get() - start.get()) as usize;
        let starts = self
            .bundle_layout()
            .is_none_or(|bundle| bundle.slots.iter().any(|slot| slot.byte() == at));
        if starts { offset } else { start }
    }

    /// Where the bundle or the record with the instruction at `offset` starts,
    /// for a screen that begins there. `offset` without them.
    #[must_use]
    pub fn bundle_start(&self, offset: FileOffset) -> FileOffset {
        if let Some(start) = self.record_start(offset) {
            return start;
        }
        let Some(bundle) = self.bundle_layout() else {
            return offset;
        };
        let Ok((address, _)) = self.analysis.address_at(offset) else {
            return offset;
        };
        let at = address.get() % u64::from(bundle.bytes);
        let start = offset.get().checked_sub(at).map(FileOffset::new);
        start
            .filter(|start| {
                self.analysis
                    .address_at(*start)
                    .is_ok_and(|(first, _)| first.get() == address.get() - at)
            })
            .unwrap_or(offset)
    }

    /// Copy the current displayed coordinate without title padding.
    /// Mapped addresses keep their dot; positive Base coordinates omit the
    /// title's `+` marker, which Goto interprets as relative.
    pub fn address_for_copy(&self) -> Result<String, Error> {
        let cursor = if self.mode == ViewMode::Code {
            self.analysis
                .numbered_window
                .filter(|window| {
                    window.generation == self.document.generation() && window.group_padding
                })
                .and_then(|window| window.selected_row)
                .filter(|(start, end)| *start <= self.cursor && self.cursor.get() < *end)
                .map_or(self.cursor, |(start, _)| start)
        } else {
            self.cursor
        };
        let (address, mapped) = self.presentation_address(cursor);
        let magnitude = u64::try_from(address.unsigned_abs())
            .map_err(|_| Error::GotoOutside("display address exceeds 64 bits"))?;
        let wide = self.document.len().saturating_sub(1) > u64::from(u32::MAX)
            || magnitude > u64::from(u32::MAX)
            || self.executable().is_some_and(|image| {
                matches!(
                    image.format,
                    BinaryFormat::Pe64
                        | BinaryFormat::Coff64
                        | BinaryFormat::Elf64
                        | BinaryFormat::MachO64
                        | BinaryFormat::Te64
                )
            });
        let prefix = if address < 0 {
            "-"
        } else if mapped {
            "."
        } else {
            ""
        };
        if wide {
            Ok(format!(
                "{prefix}{:08X}`{:08X}",
                magnitude >> 32,
                magnitude as u32
            ))
        } else {
            Ok(format!("{prefix}{magnitude:08X}"))
        }
    }

    fn refresh_flat_assembly(&mut self) -> Result<(), Error> {
        self.refresh_analysis();
        self.check_flat_assembly()
    }

    fn check_flat_assembly(&self) -> Result<(), Error> {
        self.check_instruction_assembly()?;
        if self.executable().is_some_and(|image| image.dos.is_some()) {
            return Err(Error::Unavailable(
                "DOS segment-relative assembly is unavailable; use Hex byte editing or explicit raw addressing",
            ));
        }
        Ok(())
    }

    fn check_instruction_assembly(&self) -> Result<(), Error> {
        if self.executable().is_some_and(|image| image.ne.is_some()) {
            return Err(Error::Unavailable(
                "NE segment-relative assembly is unavailable; use Hex byte editing or explicit raw addressing",
            ));
        }
        Ok(())
    }

    /// Assemble at the current checked mapped or raw address without creating an edit.
    /// Executable symbol tables are consulted on demand for names in the source.
    pub fn assemble_at_cursor(&mut self, source: &str) -> Result<Vec<Vec<u8>>, Error> {
        self.assemble_at_offset(source, self.cursor, AssemblyPurpose::Instruction)
    }

    /// Assemble a search pattern at its template address with a local instruction mode.
    pub fn assemble_search_instruction(
        &mut self,
        source: &str,
        mode: DecodeMode,
    ) -> Result<Vec<Vec<u8>>, Error> {
        self.refresh_flat_assembly()?;
        let address =
            self.search_template_address(mode, false, &self.instruction_search_mappings())?;
        self.assemble_source(source, mode, address, None, None)
    }

    /// Enumerate encodings at the address after the selected search prefix.
    pub fn assemble_search_instruction_after(
        &mut self,
        prefix: &[InstructionSearchPart],
        source: &str,
        mode: DecodeMode,
    ) -> Result<Vec<Vec<u8>>, Error> {
        self.assemble_search_after(prefix.iter().map(|part| (part, None)), source, mode)
    }

    /// Enumerate encodings after a search prefix with retained branch forms.
    pub fn assemble_search_instruction_after_selected(
        &mut self,
        prefix: &[SelectedInstructionSearchPart],
        source: &str,
        mode: DecodeMode,
    ) -> Result<Vec<Vec<u8>>, Error> {
        self.assemble_search_after(
            prefix.iter().map(SelectedInstructionSearchPart::selection),
            source,
            mode,
        )
    }

    fn assemble_search_after<'a>(
        &mut self,
        prefix: impl ExactSizeIterator<
            Item = (
                &'a InstructionSearchPart,
                Option<&'a assembly::X86BranchTemplate>,
            ),
        >,
        source: &str,
        mode: DecodeMode,
    ) -> Result<Vec<Vec<u8>>, Error> {
        if prefix.len() == 0 {
            return self.assemble_search_instruction(source, mode);
        }
        let (_, _, address) =
            self.compile_instruction_search(prefix, mode, InstructionSearchStep::Command, false)?;
        self.assemble_source(source, mode, address, None, None)
    }

    /// Search the H19 spelling of decoded instructions without assembling a
    /// wildcard as machine code. A slash separates adjacent instructions.
    pub fn instruction_mask_request(
        &mut self,
        source: &str,
        mode: DecodeMode,
        step: InstructionSearchStep,
    ) -> Result<SearchRequest, Error> {
        self.refresh_flat_assembly()?;
        if matches!(mode, DecodeMode::Contributed(_)) {
            return Err(Error::InvalidPattern(
                "a plugin decoder has no instruction search",
            ));
        }
        if source.len() > MAX_SEARCH_PATTERN_BYTES {
            return Err(Error::InvalidPattern(
                "instruction search source is too large",
            ));
        }
        let source = source.trim();
        // H19 treats *literal* as a single substring even when it contains
        // a slash. A third wildcard or a final slash enables sequences.
        let literal = source
            .strip_prefix('*')
            .and_then(|tail| tail.strip_suffix('*'))
            .is_some_and(|inner| !inner.contains(['*', '?', '{']));
        let parts = if literal {
            vec![crate::wildcard::CharacterMask::new(source)]
        } else {
            // A trailing slash terminates the sequence. Interior empty
            // items must not silently join their neighbors.
            source
                .split_terminator('/')
                .map(crate::wildcard::CharacterMask::new)
                .collect()
        };
        let mappings = self.instruction_search_mappings();
        self.search_template_address(mode, true, &mappings)?;
        let labels = if mode.is_x86()
            && self.decode_context().mode == Some(mode)
            && self.analysis.numbered_window.is_some_and(|window| {
                window.generation == self.document.generation() && window.selected_row.is_some()
            }) {
            self.analysis.mask_labels.clone()
        } else {
            crate::search::MaskLabels::new(self.jump_table())
        };
        SearchRequest::instruction_masks(
            self.instruction_search_plan(parts, mode, step, mappings)?,
            labels,
        )
    }

    /// Accept an instruction pattern from a source-only frontend. Retain the
    /// encoding semantics of valid assembly, including scaled addressing.
    pub fn instruction_pattern_request(
        &mut self,
        source: &str,
        mode: DecodeMode,
        step: InstructionSearchStep,
    ) -> Result<SearchRequest, Error> {
        let compiled = InstructionSearchPart::parse_sequence(source)
            .and_then(|parts| self.instruction_search_request(&parts, mode, step));
        match compiled {
            Err(Error::Assembly(_) | Error::InvalidPattern(_))
                if InstructionSearchPart::is_mask(source, mode) =>
            {
                self.instruction_mask_request(source, mode, step)
            }
            result => result,
        }
    }

    /// Compile a forced-assembly search that keeps instruction semantics.
    ///
    /// Static encodings compare directly. PC-relative encodings are regenerated
    /// at each checked file-backed instruction address, so a branch or literal
    /// reference does not silently become a stale displacement-byte query.
    /// Recompile the request after editing the document or changing interpretation.
    pub fn instruction_search_request(
        &mut self,
        parts: &[InstructionSearchPart],
        mode: DecodeMode,
        step: InstructionSearchStep,
    ) -> Result<SearchRequest, Error> {
        let (plan, _, _) = self.compile_instruction_search(
            parts.iter().map(|part| (part, None)),
            mode,
            step,
            true,
        )?;
        SearchRequest::instructions(plan)
    }

    /// Compile a search using branch forms retained by the dialog preview.
    pub fn selected_instruction_search_request(
        &mut self,
        parts: &[SelectedInstructionSearchPart],
        mode: DecodeMode,
        step: InstructionSearchStep,
    ) -> Result<SearchRequest, Error> {
        let (plan, _, _) = self.compile_instruction_search(
            parts.iter().map(SelectedInstructionSearchPart::selection),
            mode,
            step,
            true,
        )?;
        SearchRequest::instructions(plan)
    }

    /// Assemble the selected instruction sequence at its template address for
    /// a search-dialog preview. This performs the same validation and candidate
    /// selection as [`Self::instruction_search_request`].
    pub fn instruction_search_preview(
        &mut self,
        parts: &[InstructionSearchPart],
        mode: DecodeMode,
    ) -> Result<Vec<u8>, Error> {
        let (plan, _, _) = self.compile_instruction_search(
            parts.iter().map(|part| (part, None)),
            mode,
            InstructionSearchStep::Command,
            false,
        )?;
        Ok(plan
            .parts
            .iter()
            .flat_map(|part| part.bytes())
            .copied()
            .collect())
    }

    /// Preview and retain the selected x86 branch forms. An unavailable
    /// displacement at the template address is represented by missing bytes.
    pub fn preview_selected_instruction_search(
        &mut self,
        parts: &mut [SelectedInstructionSearchPart],
        mode: DecodeMode,
    ) -> Result<Vec<Option<u8>>, Error> {
        let (plan, preview, _) = self.compile_instruction_search(
            parts.iter().map(SelectedInstructionSearchPart::selection),
            mode,
            InstructionSearchStep::Command,
            false,
        )?;
        for (part, encoding) in parts.iter_mut().zip(plan.parts) {
            if part.branch.is_none() {
                part.branch = encoding.branch_template(mode);
            }
        }
        Ok(preview)
    }

    fn compile_instruction_search<'a>(
        &mut self,
        parts: impl ExactSizeIterator<
            Item = (
                &'a InstructionSearchPart,
                Option<&'a assembly::X86BranchTemplate>,
            ),
        >,
        mode: DecodeMode,
        step: InstructionSearchStep,
        align_template: bool,
    ) -> Result<(InstructionPatternPlan, Vec<Option<u8>>, VirtualAddress), Error> {
        self.refresh_flat_assembly()?;
        if !assembly::supports(mode, self.decode_context().endian) {
            return Err(Error::Assembly(AssemblyError::UnsupportedProfile));
        }
        if parts.len() == 0 {
            return Err(Error::InvalidPattern("the instruction pattern is empty"));
        }
        if parts.len() > MAX_SEARCH_PATTERN_BYTES {
            return Err(Error::InvalidPattern(
                "instruction search pattern is too large",
            ));
        }

        let context = self.decode_context();
        let mappings = self.instruction_search_mappings();
        let mut address = self.search_template_address(mode, align_template, &mappings)?;
        let mut compiled_parts = Vec::with_capacity(parts.len());
        let mut preview = Vec::new();
        for (part, branch) in parts {
            let source = part.source.trim();
            let origin = self.analysis.code_origin(address);
            let place = CodePlace::new(address, origin);
            assembly::check_alignment(mode, address, origin).map_err(Error::Assembly)?;
            // The same meaning of the source as in the list of encodings.
            let resolve = RowNumbers {
                editor: self,
                mode,
                site: None,
                dos_base: None,
            };
            let encoding = if let Some(template) = branch {
                assembly::SelectedInstructionEncoding::bind_x86_branch(
                    source,
                    mode,
                    context.endian,
                    template,
                    resolve,
                )
            } else {
                let (instruction, candidates) = CompiledInstruction::new(
                    source,
                    mode,
                    context.endian,
                    context.arm_revision,
                    place,
                    resolve,
                )
                .map_err(Error::Assembly)?;
                let bytes = candidates
                    .into_iter()
                    .nth(part.candidate)
                    .ok_or_else(|| analysis_error("No such assembly candidate"))?;
                instruction.select_encoding(place, bytes)
            }
            .map_err(Error::Assembly)?;
            let len = encoding.bytes().len();
            if len > MAX_SEARCH_PATTERN_BYTES - preview.len() {
                return Err(Error::InvalidPattern(
                    "instruction search pattern is too large",
                ));
            }
            if branch.is_some() {
                encoding.append_branch_preview(address, &mut preview);
            } else {
                preview.extend(encoding.bytes().iter().copied().map(Some));
            }
            address = address
                .get()
                .checked_add(len as u64)
                .map(VirtualAddress::new)
                .ok_or(Error::Assembly(AssemblyError::OutOfRange(
                    "Instruction pattern address overflows",
                )))?;
            compiled_parts.push(encoding);
        }

        Ok((
            self.instruction_search_plan(compiled_parts, mode, step, mappings)?,
            preview,
            address,
        ))
    }

    fn instruction_search_plan<T>(
        &self,
        parts: Vec<T>,
        mode: DecodeMode,
        step: InstructionSearchStep,
        mappings: Vec<InstructionSearchMapping>,
    ) -> Result<InstructionPatternPlan<T>, Error> {
        let context = self.decode_context();
        let (raw_base, data) = if let Some(image) = self.executable() {
            let data = if !mode.is_x86() && self.analysis.uses_arm_instruction_mappings() {
                InstructionSearchData::ElfMappingsPending
            } else {
                InstructionSearchData::checked(
                    image.macho_code_data.clone(),
                    image.macho_code_data_incomplete,
                )
            };
            (None, data)
        } else {
            (
                Some(context.base),
                InstructionSearchData::checked(Vec::new(), false),
            )
        };

        Ok(InstructionPatternPlan {
            parts,
            revision: InstructionSearchRevision {
                document: self.document.revision()?,
                context: self.instruction_search_context(),
            },
            mode,
            endian: context.endian,
            cpu: context.cpu,
            arm_revision: context.arm_revision,
            mappings,
            data,
            raw_base,
            object: self
                .analysis
                .has_object_links()
                .then_some(self.analysis.interpretation),
            step,
        })
    }

    fn instruction_search_mappings(&self) -> Vec<InstructionSearchMapping> {
        let document_len = self.document.len();
        if self.analysis.shows_object_file() {
            return self
                .analysis
                .object_code()
                .map(|file| InstructionSearchMapping {
                    file: FileRange {
                        offset: FileOffset::new(file.start),
                        len: file.end.min(document_len).saturating_sub(file.start),
                    },
                    address: VirtualAddress::new(file.start),
                    executable: true,
                    origin: file.start,
                })
                .filter(|mapping| mapping.file.len != 0)
                .collect();
        }
        self.executable()
            .into_iter()
            .flat_map(|image| &image.regions)
            .filter_map(|region| {
                let available = document_len.saturating_sub(region.file.offset.get());
                let len = region.file.len.min(region.memory_size).min(available);
                (len != 0).then_some(InstructionSearchMapping {
                    file: FileRange {
                        offset: region.file.offset,
                        len,
                    },
                    address: region.address,
                    executable: region.executable,
                    origin: 0,
                })
            })
            .collect()
    }

    fn search_template_address(
        &self,
        mode: DecodeMode,
        align_template: bool,
        mappings: &[InstructionSearchMapping],
    ) -> Result<VirtualAddress, Error> {
        let address = if self.analysis.shows_object_file() {
            // Another section of the object has no code to search.
            let cursor = VirtualAddress::new(self.cursor.get());
            Some(cursor).filter(|cursor| self.analysis.code_origin(*cursor) != 0)
        } else if let Some(image) = self.executable() {
            image.unique_file_to_va(self.cursor).ok()
        } else {
            Some(self.analysis.address_at(self.cursor)?.0)
        };
        if self.cursor.get() < self.document.len()
            && let Some(address) = address
        {
            // A reverse scan may start at the last byte of an instruction. Align
            // the assembly template without changing that physical scan origin.
            let origin = self.analysis.code_origin(address);
            let distance = address.get().wrapping_sub(origin) % mode.alignment() as u64;
            return Ok(if align_template {
                VirtualAddress::new(address.get() - distance)
            } else {
                address
            });
        }
        InstructionSearchMapping::first_template_address(mappings, mode.alignment()).ok_or_else(
            || analysis_error("No checked file-backed instruction address for the search template"),
        )
    }

    fn assemble_at_offset(
        &mut self,
        source: &str,
        offset: FileOffset,
        purpose: AssemblyPurpose,
    ) -> Result<Vec<Vec<u8>>, Error> {
        let instruction = matches!(purpose, AssemblyPurpose::Instruction);
        if instruction {
            self.refresh_analysis();
            self.check_instruction_assembly()?;
        } else {
            self.refresh_flat_assembly()?;
        }
        let context = self.decode_context();
        let mode = match purpose {
            AssemblyPurpose::Instruction => self.assembly_mode_at(offset),
            AssemblyPurpose::FillPattern => self.block_assembly_mode(),
            AssemblyPurpose::XorPattern => self.xor_assembly_mode(),
        }
        .ok_or(Error::Assembly(AssemblyError::UnsupportedProfile))?;
        let raw_pattern = context.raw && !instruction;
        let address = self
            .analysis
            .assembly_address(offset)?
            .filter(|_| offset.get() < self.document.len() || raw_pattern)
            .ok_or_else(|| {
                analysis_error("Current offset has no file-backed instruction address")
            })?;
        // Object sections can share a virtual range while owning distinct file bytes.
        if self.analysis.executable.is_some()
            && !self.analysis.shows_object_file()
            && self.analysis.operand_offset(address, self.document.len())? != offset
        {
            return Err(analysis_error(
                "Instruction address does not map back to the current offset",
            ));
        }
        let dos_site = self.dos_assembly_site(mode, address)?;
        if let DecodeMode::Contributed(name) = mode {
            let site = FieldSite {
                mode,
                offset,
                address,
            };
            return self.assemble_contributed(source, name, site);
        }
        let it = if mode == DecodeMode::Thumb && instruction {
            self.analysis.thumb_it_before(&mut self.document, offset)?
        } else {
            None
        };
        let site = FieldSite {
            mode,
            offset,
            address,
        };
        let encodings = self.assemble_source(source, mode, address, it, Some(site))?;
        if let Some(dos_site) = dos_site {
            self.dos_assembly_candidates(offset, dos_site, encodings)
        } else if instruction {
            self.linked_encodings(mode, (offset, address), encodings)
        } else {
            Ok(encodings)
        }
    }

    /// Give one instruction to the assembler of a plugin, which resolves no
    /// symbol of the file. A plain number of a destination means what it means
    /// in the rows, as for the built-in assemblers.
    fn assemble_contributed(
        &mut self,
        source: &str,
        name: crate::instructions::ContributedName,
        site: FieldSite,
    ) -> Result<Vec<Vec<u8>>, Error> {
        if source.len() > assembly::MAX_SOURCE_BYTES {
            return Err(Error::Assembly(AssemblyError::SourceLimit));
        }
        let source = source.trim();
        if source.is_empty() || !source.bytes().all(|byte| (b' '..=b'~').contains(&byte)) {
            return Err(Error::Assembly(AssemblyError::Syntax(
                "Type one instruction",
            )));
        }
        let refused = |reason| Error::Assembly(AssemblyError::Refused(reason));
        let mut reply = self
            .analysis
            .assemble_contributed(name, site.address, source, None)
            .map_err(refused)?;
        let plain = matches!(reply, AssemblyReply::Number(_));
        if let AssemblyReply::Number(number) = reply {
            // The rows of a plugin with short addresses keep its own
            // numbers in every view.
            let destination = if self.wide_contributed_addresses(Some(site.mode)) {
                site.target(
                    CodeOffsets::of(self),
                    self.display_base(),
                    i128::from(number),
                )
                .map_err(Error::Assembly)?
            } else {
                i128::from(number)
            };
            let destination = i64::try_from(destination)
                .ok()
                .filter(|destination| *destination != i64::MIN)
                .ok_or_else(|| refused("The destination does not fit 64 bits".to_owned()))?;
            reply = self
                .analysis
                .assemble_contributed(name, site.address, source, Some(destination))
                .map_err(refused)?;
        }
        if let AssemblyReply::Candidates(candidates) = &mut reply {
            let place = (site.offset, site.address);
            self.keep_unlinked(name, place, plain, candidates)?;
        }
        match reply {
            AssemblyReply::Candidates(candidates) => Ok(candidates),
            // The analysis refuses a second question and a refusal.
            AssemblyReply::Number(_) | AssemblyReply::Refused(_) => Err(Error::Assembly(
                AssemblyError::Syntax("Type one instruction"),
            )),
        }
    }

    /// Assemble for the selected processor. `it` is the state before a Thumb
    /// instruction, if it is known. With a `site` in the file, a plain number
    /// means what the rows of the view show there.
    fn assemble_source(
        &mut self,
        source: &str,
        mode: DecodeMode,
        address: VirtualAddress,
        it: Option<ThumbItState>,
        site: Option<FieldSite>,
    ) -> Result<Vec<Vec<u8>>, Error> {
        let context = self.decode_context();
        let origin = self.analysis.code_origin(address);
        assembly::check_alignment(mode, address, origin).map_err(Error::Assembly)?;
        let dos_base = if site.is_some() {
            self.dos_assembly_site(mode, address)?
                .and_then(dos_assembly::DosAssemblySite::segment_base)
        } else {
            None
        };
        let mut resolve = RowNumbers {
            editor: self,
            mode,
            site,
            dos_base,
        };
        if matches!(mode, DecodeMode::Arm | DecodeMode::Thumb) {
            let site = assembly::ArmSite {
                thumb: mode == DecodeMode::Thumb,
                endian: context.endian,
                place: CodePlace::new(address, origin),
                revision: context.arm_revision,
                it,
            };
            assembly::assemble_arm(source, site, &mut resolve)
        } else {
            assembly::assemble_with(source, mode, context.endian, address, &mut resolve)
        }
        .map_err(Error::Assembly)
    }

    /// The address of a numbered bookmark of this view in the selected part of
    /// the file.
    fn bookmark_address(&mut self, slot: u8) -> Result<VirtualAddress, AssemblyError> {
        let refused = |reason| AssemblyError::Bookmark(slot, reason);
        let bookmark = self
            .bookmarks
            .get(self.mode, slot)
            .ok_or(refused("is empty"))?;
        // The offsets of the saved bookmarks change with the save.
        if self.document.has_structural_edits() {
            return Err(refused("has no address before you save the file"));
        }
        self.refresh_analysis();
        let selected = self.executable().and_then(|image| image.selected_slice);
        if bookmark.slice.is_some() && bookmark.slice != selected {
            return Err(refused("is in another part of the file"));
        }
        let offset = bookmark.offset;
        let unmapped = refused("has no address");
        if offset.get() >= self.document.len() {
            return Err(unmapped);
        }
        let address = self
            .analysis
            .assembly_address(offset)
            .ok()
            .flatten()
            .ok_or(unmapped)?;
        if !self.analysis.shows_object_file()
            && self
                .analysis
                .operand_offset(address, self.document.len())
                .ok()
                != Some(offset)
        {
            return Err(refused("has an address that is not unique"));
        }
        Ok(address)
    }

    fn resolve_assembly_symbol(&mut self, name: &str) -> Option<VirtualAddress> {
        self.refresh_symbols();
        let mut resolved = None;
        for entry in self
            .symbols()?
            .entries
            .iter()
            .filter(|entry| entry.name == name)
        {
            let address = match entry.target {
                SymbolTarget::Virtual(address)
                | SymbolTarget::State { address, .. }
                | SymbolTarget::ImportSlot(address) => address,
                SymbolTarget::File(offset)
                | SymbolTarget::StateFile { offset, .. }
                | SymbolTarget::ArmFile(offset)
                | SymbolTarget::ThumbFile(offset) => {
                    let Some(address) = self.analysis.assembly_address(offset).ok()? else {
                        continue;
                    };
                    if !self.analysis.shows_object_file()
                        && self
                            .analysis
                            .operand_offset(address, self.document.len())
                            .ok()
                            != Some(offset)
                    {
                        return None;
                    }
                    address
                }
                _ => continue,
            };
            if resolved
                .replace(address)
                .is_some_and(|previous| previous != address)
            {
                return None;
            }
        }
        resolved
    }

    pub fn code_rows(&mut self, limit: usize) -> Result<Vec<CodeRow>, Error> {
        self.decode_window(self.cursor, limit, false)
    }

    /// Show verified format headers as data rows in the wide Decode layout.
    pub fn set_decode_headers(&mut self, enabled: bool) {
        if self.analysis.structured_decode != enabled {
            self.analysis.structured_decode = enabled;
            self.analysis.reset_code_window();
        }
    }

    pub(crate) fn is_decode_header(&self, offset: FileOffset) -> bool {
        self.analysis.header_row_start(offset).is_some()
    }

    /// The checked file-backed Mach-O section at this position in wide Decode.
    #[must_use]
    pub fn code_section(
        &self,
        offset: FileOffset,
    ) -> Option<(FileRange, &crate::formats::MachOSection)> {
        if self.mode != ViewMode::Code || !self.analysis.is_current(&self.document) {
            return None;
        }
        self.analysis.code_section(offset)
    }

    /// Read bounded rows for text export without replacing the active viewport.
    pub fn block_code_rows(
        &mut self,
        start: FileOffset,
        end: FileOffset,
        limit: usize,
    ) -> Result<Vec<CodeRow>, Error> {
        if start >= end || end.get() > self.document.len() {
            return Err(Error::Block("Invalid disassembly export range"));
        }
        self.analysis.rows(
            &mut self.document,
            start,
            limit,
            true,
            true,
            Some(RowEnd::at(end)),
        )
    }

    /// Decode the displayed window, including compact x86 padding rows, and
    /// bind its branch labels and instruction boundaries to subsequent keys.
    pub fn code_viewport(
        &mut self,
        start: FileOffset,
        limit: usize,
    ) -> Result<Vec<CodeRow>, Error> {
        self.decode_window(start, limit, true)
    }

    /// Decode from a bounded lookbehind for this viewport and retain the requested rows
    /// whose first byte precedes the cursor. An x86 target may select a later byte
    /// of its containing row. ARM and Thumb rows step back from the target as HIEW
    /// does, so the target starts a row; without such rows it stays at the top.
    /// `None` leaves the page in its place, for a decoder whose earlier rows are
    /// not known. Without preceding rows every decoder starts at the target.
    pub fn code_context_origin(
        &mut self,
        preceding: usize,
        viewport_rows: usize,
    ) -> Result<Option<FileOffset>, Error> {
        if viewport_rows > MAX_CODE_ROWS || preceding >= viewport_rows {
            return Err(Error::LimitExceeded {
                resource: "code viewport rows",
                limit: MAX_CODE_ROWS,
            });
        }
        self.refresh_analysis();
        let target = self.cursor;
        if preceding == 0 {
            return self.code_row_start(target).map(Some);
        }
        let Some(mode) = self
            .decode_context()
            .mode
            .filter(|mode| mode.is_x86() || matches!(mode, DecodeMode::Arm | DecodeMode::Thumb))
        else {
            return Ok(None);
        };
        // Decode from a full page of context even for a centered target.
        let lookbehind = (viewport_rows * mode.max_instruction_len()) as u64;
        if mode.is_x86() {
            let start = target.get().saturating_sub(lookbehind);
            let (offsets, _) = self.rows_before(start, RowEnd::at(target), preceding)?;
            return Ok(Some(offsets.front().copied().unwrap_or(target)));
        }
        // Whole words keep A32 rows on the target. A Thumb run that ends in
        // a 32-bit instruction holding the target leaves the target at the top.
        let start = target.get() - lookbehind.min(target.get()) / 4 * 4;
        let (offsets, end) = self.rows_before(start, RowEnd::at(target), preceding)?;
        Ok(Some(if end == target.get() {
            offsets.front().copied().unwrap_or(target)
        } else {
            target
        }))
    }

    // Up at the top of an x86 screen and Page Up during an edit can repeat
    // this walk on every keystroke. Buffer only the bounded lookbehind.
    fn previous_x86_rows(
        &mut self,
        top: FileOffset,
        viewport_rows: usize,
        count: usize,
    ) -> Result<VecDeque<FileOffset>, Error> {
        let lookbehind = (viewport_rows * MAX_INSTRUCTION_BYTES) as u64;
        let start = top.get().saturating_sub(lookbehind);
        // Share the logical bytes across batches for this command only.
        let mut before = vec![0; (top.get() - start) as usize];
        if !before.is_empty()
            && self.document.read_at(FileOffset::new(start), &mut before)? != before.len()
        {
            before.clear();
        }
        let end = RowEnd {
            offset: top,
            before: &before,
        };
        Ok(self.rows_before(start, end, count)?.0)
    }

    /// The row of a contributed decoder that ends at `origin`. Instructions
    /// of version 2 may have any length, so decoding starts a few of the
    /// longest ones earlier and has to arrive exactly at `origin`. When no
    /// start does, or the decoder has version 1, this steps by the declared
    /// alignment.
    fn previous_contributed_row(
        &mut self,
        origin: FileOffset,
        name: crate::instructions::ContributedName,
    ) -> Result<FileOffset, Error> {
        const LOOKBEHIND_ROWS: u64 = 8;
        // A byte inside a row of a bundle or a record steps back from there.
        let origin = match self.fixed_row(origin)? {
            Some((_, Some(previous))) => return Ok(previous),
            Some((start, None)) => start,
            None => origin,
        };
        // The bundle of the byte before has a known start.
        if let Some(before) = origin.get().checked_sub(1) {
            let start = self.bundle_start(FileOffset::new(before)).get();
            if start < before {
                let (offsets, end) = self.rows_before(start, RowEnd::at(origin), 1)?;
                if end == origin.get()
                    && let Some(row) = offsets.back()
                {
                    return Ok(*row);
                }
            }
        }
        let mode = DecodeMode::Contributed(name);
        let alignment = self.analysis.step_alignment(mode) as u64;
        // A position inside a unit of address, or between two places where an
        // instruction can start, steps back to the place before it.
        let start = self.aligned_start(origin, alignment.max(self.analysis.address_unit()));
        if start < origin {
            return Ok(start);
        }
        let longest = self.longest_contributed(name, alignment);
        let previous = origin.get().saturating_sub(alignment);
        if longest > alignment {
            let room = origin.get().min(LOOKBEHIND_ROWS * longest);
            let first = origin.get() - room / alignment * alignment;
            let starts = (first..origin.get())
                .step_by(alignment as usize)
                .take(longest.div_ceil(alignment) as usize);
            for start in starts {
                let (offsets, end) = self.rows_before(start, RowEnd::at(origin), 1)?;
                if end == origin.get()
                    && let Some(row) = offsets.back()
                {
                    return Ok(*row);
                }
            }
        }
        Ok(FileOffset::new(previous))
    }

    /// The start of the row of a bundle or a record that holds `offset`, and
    /// the row before it when the same bundle has one. `None` for a decoder
    /// without either, whose rows can start anywhere.
    fn fixed_row(
        &mut self,
        offset: FileOffset,
    ) -> Result<Option<(FileOffset, Option<FileOffset>)>, Error> {
        if !self.has_fixed_rows() {
            return Ok(None);
        }
        let start = self.bundle_start(offset);
        // The row of the next byte would start there.
        let Some(next) = offset.get().checked_add(1).map(FileOffset::new) else {
            return Ok(None);
        };
        let (offsets, _) = self.rows_before(start.get(), RowEnd::at(next), 2)?;
        let mut last = offsets.into_iter().rev();
        Ok(last.next().map(|row| (row, last.next())))
    }

    /// Return the last `count` row offsets decoded from `start` toward
    /// `target` and the end of the last row, which passes the target when
    /// a row contains it.
    fn rows_before(
        &mut self,
        mut start: u64,
        end: RowEnd<'_>,
        count: usize,
    ) -> Result<(VecDeque<FileOffset>, u64), Error> {
        let target = end.offset;
        let file_view = !self.is_editing();
        let mut offsets = VecDeque::with_capacity(count);
        while start < target.get() {
            let limit = ((target.get() - start) as usize).min(MAX_CODE_ROWS);
            let rows = self.analysis.rows(
                &mut self.document,
                FileOffset::new(start),
                limit,
                true,
                file_view,
                Some(end),
            )?;
            let Some(last) = rows.last() else {
                break;
            };
            start = last.offset.get() + last.instruction.length as u64;
            for row in rows {
                if offsets.len() == count {
                    offsets.pop_front();
                }
                offsets.push_back(row.offset);
            }
        }
        Ok((offsets, start))
    }

    fn decode_window(
        &mut self,
        start: FileOffset,
        limit: usize,
        group_padding: bool,
    ) -> Result<Vec<CodeRow>, Error> {
        let file_view = !self.is_editing();
        let rows = self.analysis.rows(
            &mut self.document,
            start,
            limit,
            group_padding,
            file_view,
            None,
        )?;
        let mut previous_row = None;
        let selected_row = rows.iter().find_map(|row| {
            let end = row.offset.get() + row.instruction.length as u64;
            if row.offset <= self.cursor && self.cursor.get() < end {
                return Some((row.offset, end));
            }
            previous_row = Some(row.offset);
            None
        });
        self.analysis
            .mask_labels
            .capture(self.analysis.jump_table, &rows);
        self.analysis.numbered_window = Some(CodeWindow {
            start,
            limit,
            group_padding,
            generation: self.document.generation(),
            selected_row,
            previous_row: selected_row.and(previous_row),
        });
        Ok(rows)
    }

    /// Evaluate with wrapping arithmetic and the same mapped or raw address used for Code rows.
    /// Value tags default to little endian; `:le` and `:be` select an explicit read order.
    /// `last` is the last successful result, the value of `$`.
    pub fn calculate(&mut self, expression: &str, last: u64) -> Result<u64, CalculationError> {
        let local = self.calculator_local(expression);
        calculator::evaluate(expression, &mut self.document, self.cursor, local, last)
    }

    /// Evaluate with checked signed arithmetic and the same endian-aware cursor tags.
    pub fn calculate_checked(
        &mut self,
        expression: &str,
        last: u64,
    ) -> Result<u64, CalculationError> {
        let local = self.calculator_local(expression);
        calculator::evaluate_checked(expression, &mut self.document, self.cursor, local, last)
    }

    fn calculator_local(&mut self, expression: &str) -> Option<u64> {
        // Only @o needs executable metadata. Plain arithmetic and file-byte
        // reads work independently of the current interpretation.
        if expression.contains("@o") && expression.len() <= calculator::MAX_EXPRESSION_BYTES {
            self.refresh_analysis();
            let unit = self.typed_unit();
            // A position without an address gives its file offset.
            self.analysis
                .address_at(self.cursor)
                .ok()
                .map(|(address, mapped)| address.get() / if mapped { unit } else { 1 })
        } else {
            None
        }
    }

    /// The entry of the F5 prompt: an address or a name.
    pub fn goto_entry(&mut self, entry: &str) -> Result<Effect, Error> {
        self.goto_display_expression(numbered(entry))
    }

    /// The entry of the F5 prompt as an address only. This does not read the
    /// symbol tables, which `goto_entry` needs for a name.
    pub fn goto_entry_address(&mut self, entry: &str) -> Result<Effect, Error> {
        self.goto_display_address(numbered(entry))
    }

    /// Resolve raw, dotted, or segmented navigation without changing search
    /// continuation. Input that is no address can be a name.
    pub fn goto_expression(&mut self, expression: &str) -> Result<Effect, Error> {
        let result = self.goto_address(expression);
        self.or_goto_name(expression, result)
    }

    fn goto_address(&mut self, expression: &str) -> Result<Effect, Error> {
        let normalized = normalize_goto_address(expression)?;
        let expression = normalized.as_ref();
        if let Some(offset) =
            crate::offset::parse_goto_percent(expression, self.cursor, self.document.len())
        {
            self.dispatch(Command::GotoFileTarget(offset?))?;
        } else if let Some(rva) = explicit_rva(expression) {
            let rva = Rva::new(crate::offset::parse_number(rva)?);
            self.refresh_analysis();
            let address = self
                .executable()
                .filter(|image| addresses::has_rvas(image))
                .ok_or(Error::InvalidGoto("Only PE and TE files have an RVA"))?
                .rva_to_va(rva)
                .map_err(analysis_error)?;
            self.dispatch(Command::GotoVirtual(address))?;
        } else if let Some(relative) = expression.trim().strip_prefix("..") {
            self.dispatch(Command::GotoPeSectionOffset(crate::offset::parse_number(
                relative,
            )?))?;
        } else if expression.trim().starts_with('.') {
            let address = parse_virtual_address(expression)?;
            self.refresh_analysis();
            let address = self.segment_address(self.cursor, address.get())?;
            self.dispatch(Command::GotoDotted(address.get()))?;
        } else if expression.contains(':') {
            let address = parse_dos_address(expression)?;
            self.refresh_analysis();
            if self.executable().is_some_and(|image| image.ne.is_some()) {
                self.dispatch(Command::GotoVirtual(
                    NeAddress {
                        segment: address.segment,
                        offset: address.offset,
                    }
                    .packed(),
                ))?;
            } else if self
                .executable()
                .is_some_and(|image| image.dos.is_some() || image.format == BinaryFormat::Com)
            {
                self.dispatch(Command::GotoDos(address))?;
            } else {
                return Err(Error::InvalidGoto(
                    "segment:offset requires a DOS or NE image",
                ));
            }
        } else {
            let offset = parse_goto(expression, self.cursor, self.document.len())?;
            self.dispatch(Command::GotoFileTarget(offset))?;
        }
        Ok(Effect::None)
    }

    /// Resolve an unsigned Goto prompt entry using the saved Base, even when
    /// virtual addresses hide it. Dotted, segmented, and relative expressions
    /// retain their explicit navigation domains. A percentage is a share of the
    /// file with any Base (H01-04).
    pub fn goto_display_expression(&mut self, expression: &str) -> Result<Effect, Error> {
        let result = self.goto_display_address(expression);
        self.or_goto_name(expression, result)
    }

    fn goto_display_address(&mut self, expression: &str) -> Result<Effect, Error> {
        let normalized = normalize_goto_address(expression)?;
        let expression = normalized.as_ref();
        let base = self.display_base;
        if base.delta() == 0
            || expression.starts_with(['.', '+', '-'])
            || expression.contains([':', '%'])
            || explicit_rva(expression).is_some()
        {
            return self.goto_address(expression);
        }
        let offset = base.file_offset(crate::offset::parse_number(expression)?)?;
        self.dispatch(Command::GotoFileTarget(offset))
    }

    #[must_use]
    pub fn last_search_hit(&self) -> Option<FileOffset> {
        self.last_search_match().map(|range| range.offset)
    }

    /// Current bytes at the cursor for a Search pattern, fewer near the end of
    /// the file. Pending edits are included, as in the search itself.
    pub fn search_seed(&mut self, seed: SearchSeed) -> Result<Vec<u8>, Error> {
        let mut bytes = vec![0; seed.byte_count()];
        let read = self.document.read_at(self.cursor, &mut bytes)?;
        bytes.truncate(read);
        Ok(bytes)
    }

    /// Where Esc stopped the last pattern scan. An edit, a new pattern scan, a
    /// different search area or another decode profile discards it.
    #[must_use]
    pub fn interrupted_search_position(&self) -> Option<FileOffset> {
        self.search
            .interrupted_position(&self.document, self.instruction_search_context())
    }

    /// Byte range of the last accepted match in the current document generation.
    #[must_use]
    pub fn last_search_match(&self) -> Option<FileRange> {
        self.search
            .last_hit(&self.document, self.instruction_search_context())
    }

    /// Most recent pattern range if the current view should highlight it.
    #[must_use]
    pub fn highlighted_search_match(&self) -> Option<FileRange> {
        self.search
            .highlighted_hit(&self.document, self.instruction_search_context())
    }

    fn instruction_search_context(&self) -> InstructionSearchContext {
        InstructionSearchContext {
            interpretation_revision: self.analysis.reference_revision,
            hiew_x86: self.analysis.hiew_x86,
        }
    }

    pub fn start_search(&mut self, request: SearchRequest) {
        self.start_search_at(request, self.cursor);
    }

    /// Begin a fresh query at a physical file offset without moving the editor.
    pub fn start_search_at(&mut self, request: SearchRequest, origin: FileOffset) {
        self.interrupt_recording("This recording contains a search, which has no portable command");
        self.references.cancel();
        self.navigation.different_byte_origin = None;
        self.search
            .start(request, origin, self.document.generation());
    }

    /// Count the matches of a request in its area with the steps of a search.
    /// [`SearchProgress::Counted`] ends it. The cursor, the last hit and the
    /// query for repeat do not change.
    pub fn start_search_count(&mut self, request: SearchRequest) {
        self.references.cancel();
        self.search.start_count(request, &self.document);
    }

    /// The same for the query that repeat uses. False without one.
    pub fn start_last_search_count(&mut self) -> bool {
        self.references.cancel();
        let context = self.instruction_search_context();
        self.search.start_retained_count(&self.document, context)
    }

    /// While a count runs, the matches so far and the offset it reached.
    #[must_use]
    pub fn running_search_count(&self) -> Option<(u64, FileOffset)> {
        self.search.running_count()
    }

    pub fn repeat_search(&mut self) -> SearchRepeat {
        self.interrupt_recording("This recording contains a search, which has no portable command");
        self.references.cancel();
        self.navigation.different_byte_origin = None;
        let context = self.instruction_search_context();
        self.search.repeat(self.cursor, &self.document, context)
    }

    /// Take the interpretation, transient bookmarks, and retained byte search of a clean visit.
    pub fn take_file_visit_state(&mut self) -> Option<FileVisitState> {
        if self.is_editing() || self.document.is_dirty() {
            return None;
        }
        let bookmarks = if self.persist_bookmarks {
            Bookmarks::default()
        } else {
            std::mem::take(&mut self.bookmarks)
        };
        let search = self
            .search
            .take_byte_visit(self.cursor, self.document.generation());
        let generation = self.document.generation();
        let mut interpretation = self.analysis.interpretation;
        interpretation.dos_code_segment = interpretation
            .dos_code_segment
            .filter(|&(_, established)| generation != u64::MAX && established == generation);
        Some(FileVisitState {
            len: self.document.len(),
            interpretation,
            display_base: self.display_base,
            show_file_offsets: self.show_file_offsets,
            symbol_mode: self
                .analysis
                .symbol_mode
                .filter(|_| self.analysis.is_current(&self.document)),
            configurations: self.analysis.contributed.configurations().to_vec(),
            map_view: self.analysis.viewed_map(),
            bookmarks,
            search,
        })
    }

    /// Restore a visit in a newly opened editor after the adapter has verified
    /// that it contains the same unchanged source bytes.
    pub fn restore_file_visit_state(&mut self, visit: FileVisitState) {
        if self.is_editing() || self.document.is_dirty() || self.document.len() != visit.len {
            return;
        }
        let mut interpretation = visit.interpretation;
        let generation = self.document.generation();
        interpretation.dos_code_segment = interpretation
            .dos_code_segment
            .map(|(segment, _)| (segment, generation));
        self.analysis.restore_configurations(visit.configurations);
        if let Some((space, view)) = visit.map_view {
            self.analysis.restore_map_view(space, view);
        }
        if self.analysis.interpretation != interpretation {
            self.analysis.interpretation = interpretation;
            self.analysis.invalidate();
        }
        if interpretation != Interpretation::default() || visit.symbol_mode.is_some() {
            self.analysis.refresh(&mut self.document);
        }
        if self.analysis.is_current(&self.document) {
            self.analysis.symbol_mode = visit.symbol_mode;
        }
        self.display_base = visit.display_base;
        self.show_file_offsets = visit.show_file_offsets;
        if !self.persist_bookmarks && visit.bookmarks.validate(visit.len) {
            self.bookmarks = visit.bookmarks;
        }
        if let Some(search) = visit.search {
            self.search
                .restore_byte_visit(search, self.document.generation());
        }
    }

    #[must_use]
    pub fn search_direction(&self) -> SearchDirection {
        self.search.direction()
    }

    /// Whether the active or saved query uses marked block scope.
    #[must_use]
    pub fn search_uses_block(&self) -> bool {
        self.search
            .uses_block(&self.document, self.instruction_search_context())
    }

    /// Last reachable byte in the direction of an accepted miss for this revision.
    #[must_use]
    pub fn search_miss_boundary(&self) -> Option<FileOffset> {
        self.search
            .miss_boundary(&self.document, self.instruction_search_context())
    }

    pub fn reverse_search_direction(&mut self) -> SearchDirection {
        self.search.reverse(self.cursor, self.document.generation())
    }

    /// Escape from the F7 prompt keeps the direction and area for repeat
    /// (HIEW 8.63, FK-42 and FK-54). Keep the original bounds if the area
    /// did not change. An unmarked Block can only be a prompt preference.
    pub fn dismiss_search_prompt(
        &mut self,
        direction: SearchDirection,
        block_area: bool,
    ) -> Result<(), Error> {
        if direction != self.search_direction() {
            self.reverse_search_direction();
        }
        if block_area != self.search_uses_block() {
            if !block_area {
                self.set_search_scope(None)?;
            } else if let Some(block) = self.block_selection().filter(|block| !block.is_marking) {
                self.set_search_scope(Some(block.range))?;
            }
        }
        Ok(())
    }

    /// Limit the saved query to a marked block, or widen it to the file with
    /// `None`. Returns whether a saved query changed.
    pub fn set_search_scope(&mut self, block: Option<FileRange>) -> Result<bool, Error> {
        let scope = match block {
            Some(block) => match block.end() {
                Ok(end) if end.get() <= self.document.len() => Some(block.offset..end),
                _ => return Err(Error::InvalidPattern("search scope is outside the file")),
            },
            None => None,
        };
        Ok(self
            .search
            .rescope(scope, self.cursor, self.document.generation()))
    }

    /// Scan the file for a byte different from the one under the cursor.
    /// Other preserves the last explicit pattern, its scope, and its repeat point.
    pub fn start_different_byte_search(&mut self) -> Result<bool, Error> {
        if self.is_editing() {
            return Err(analysis_error("Finish the edit transaction first"));
        }
        let direction = self.search_direction();
        let len = self.document.len();
        let mut byte = [0];
        // The blank cell at EOF is treated as zero in either direction.
        if self.cursor.get() != len && self.document.read_at(self.cursor, &mut byte)? != 1 {
            return Ok(false);
        }
        let mut request = SearchRequest::different_byte(byte[0]);
        request.direction = direction;
        let origin = self.navigation_position();
        self.start_search(request);
        self.navigation.different_byte_origin = Some(origin);
        Ok(true)
    }

    #[must_use]
    pub fn is_searching_different_byte(&self) -> bool {
        self.search.is_different_byte_pending()
    }

    pub fn reset_search_origin(&mut self) {
        self.search.reset(self.cursor, self.document.generation());
    }

    /// Restart the saved search at the first possible position in its direction.
    pub fn restart_search_at_boundary(&mut self) {
        self.search.restart_at_boundary(self.document.generation());
    }

    /// Stop a running search with Esc. Repeat retries an interrupted byte
    /// or mask request. Other scan kinds preserve the previous request.
    pub fn interrupt_search(&mut self) {
        self.search.remember_interrupted(&self.document);
        self.cancel_search();
    }

    /// Discard work on an error, teardown or internal cancellation without
    /// changing the request retained for repeat.
    pub fn cancel_search(&mut self) {
        self.navigation.different_byte_origin = None;
        self.search.cancel();
        self.references.cancel();
        self.analysis.cancel_reference_preparation();
    }

    #[must_use]
    pub fn is_searching(&self) -> bool {
        self.search.is_pending() || self.is_searching_references()
    }

    #[must_use]
    pub fn is_searching_references(&self) -> bool {
        self.references.pending.is_some() || self.references.ready.is_some()
    }

    /// Search for references to the selected PE import's checked local pointer slot.
    ///
    /// The slot's stored contents are never interpreted as an external definition.
    pub fn find_pe_import_references(&mut self, index: usize) -> Result<(), Error> {
        let image = self
            .executable()
            .filter(|image| matches!(image.format, BinaryFormat::Pe32 | BinaryFormat::Pe64))
            .ok_or(Error::Unavailable("Current PE image is unavailable"))?;
        let symbol = self
            .symbols()
            .and_then(|table| table.entries.get(index))
            .ok_or(Error::Unavailable("Current PE import is unavailable"))?;
        let (SymbolKind::Import, target @ SymbolTarget::ImportSlot(_)) =
            (symbol.kind, symbol.target)
        else {
            return Err(Error::Unavailable(
                "This row has no checked import pointer slot",
            ));
        };
        let offset = target.file_offset(image).map_err(analysis_error)?;
        self.start_references(false, Some(offset))
    }

    /// Scan once for code references to any checked local PE import slot.
    pub fn find_any_pe_import_references(&mut self) -> Result<(), Error> {
        let image = self
            .executable()
            .filter(|image| matches!(image.format, BinaryFormat::Pe32 | BinaryFormat::Pe64))
            .ok_or(Error::Unavailable("Current PE image is unavailable"))?;
        if !matches!(
            self.analysis.context().mode,
            Some(DecodeMode::X86_32 | DecodeMode::X86_64)
        ) {
            return Err(Error::Unavailable(
                "RefAny requires x86-32 or x86-64 Decode",
            ));
        }
        let table = self
            .symbols()
            .ok_or(Error::Unavailable("Current PE imports are unavailable"))?;
        // The symbol table already bounds the number of records. Its checked
        // slots form a sorted set so one decode pass serves the entire query.
        let mut slots: Vec<_> = table
            .entries
            .iter()
            .filter_map(|symbol| match symbol.target {
                SymbolTarget::ImportSlot(slot)
                    if symbol.kind == SymbolKind::Import
                        && symbol.target.file_offset(image).is_ok() =>
                {
                    Some(slot)
                }
                _ => None,
            })
            .collect();
        slots.sort_unstable();
        slots.dedup();
        let target = *slots
            .first()
            .ok_or(Error::Unavailable("No checked import slots"))?;
        let offset = image.va_to_file(target).map_err(analysis_error)?;
        self.check_reference_view(false, Some(offset))?;
        let mut scan = self.prepare_reference_scan(false, Some(offset))?;
        scan.use_pe_query(PeQuery::ImportSlots(slots.into()));
        self.cancel_search();
        self.references.pending = Some(scan);
        Ok(())
    }

    /// Look for code that passes the ID of a resource string, as `LoadString`
    /// needs it. The number alone proves nothing, so each hit is a candidate.
    pub fn find_resource_string_id(&mut self, string: StructureRef) -> Result<(), Error> {
        let image = self
            .executable()
            .ok_or(Error::Unavailable("Current PE image is unavailable"))?;
        let (id, offset) = image
            .structure_record(string.index)
            .filter(|_| image.structure_ref(string.index) == Some(string))
            .and_then(|record| match record.kind {
                StructureKind::ResourceString { id, .. } => Some((id, record.record.offset)),
                _ => None,
            })
            .ok_or(Error::Unavailable("No resource string is selected"))?;
        if !matches!(
            self.analysis.context().mode,
            Some(DecodeMode::X86_32 | DecodeMode::X86_64)
        ) {
            return Err(Error::Unavailable(
                "The search for a string ID requires x86-32 or x86-64 Decode",
            ));
        }
        self.check_reference_view(false, Some(offset))?;
        let mut scan = self.prepare_reference_scan(false, Some(offset))?;
        scan.use_pe_query(PeQuery::ResourceId(id));
        self.cancel_search();
        self.references.pending = Some(scan);
        Ok(())
    }

    /// Whether a current completed search of a PE list can be continued.
    #[must_use]
    pub fn can_continue_pe_references(&self) -> bool {
        self.references.resume.as_ref().is_some_and(|scan| {
            scan.has_pe_query() && scan.is_current(&self.analysis, &self.document)
        })
    }

    /// The last published relocation-backed reference in the current revision.
    #[must_use]
    pub fn reference_relocation(&self) -> Option<ReferenceRelocation> {
        self.reference_hit().and_then(ReferenceHit::relocation)
    }

    /// The last published reference hit for the current interpretation.
    #[must_use]
    pub fn reference_hit(&self) -> Option<ReferenceHit> {
        self.references
            .resume
            .as_ref()
            .filter(|scan| scan.is_current(&self.analysis, &self.document))
            .and_then(|scan| scan.hit)
    }

    /// Scan position for the progress title, including the last completed scan.
    pub fn reference_scan_position(&self) -> Option<FileOffset> {
        self.references
            .pending
            .as_ref()
            .or(self.references.ready.as_ref().map(|(scan, _)| scan))
            .or(self.references.resume.as_ref())
            .filter(|scan| scan.is_current(&self.analysis, &self.document))
            .map(|scan| self.clamp(scan.position().get()))
    }

    /// Bytes read by the current loader-metadata preparation, before scanning
    /// code or publishing a reference hit. The final metadata size may be unknown.
    #[must_use]
    pub fn reference_preparation_bytes_read(&self) -> Option<usize> {
        let bytes = self.analysis.reference_preparation_bytes_read()?;
        let searching = self
            .references
            .pending
            .as_ref()
            .is_some_and(|scan| scan.is_current(&self.analysis, &self.document));
        let collecting = self
            .reference_list()
            .is_some_and(|list| list.progress() == ReferenceListProgress::Scanning);
        (searching || collecting).then_some(bytes)
    }

    /// Progress of context indexing before the current encoded search match.
    #[must_use]
    pub fn search_decoder_index_position(&self) -> Option<crate::encoding::DecoderIndexPosition> {
        self.search.decoder_index_position()
    }

    /// Bytes read while the pending instruction search prepares ELF mapping symbols.
    #[must_use]
    pub fn instruction_search_preparation_bytes_read(&self) -> Option<usize> {
        self.search
            .pending_elf_mappings(&self.document, self.instruction_search_context())?;
        self.analysis.arm_mapping_preparation_bytes_read()
    }

    pub fn step_search(&mut self, budget: usize) -> Result<Option<SearchProgress>, Error> {
        match self.scan_search(budget)? {
            Some(SearchProgress::Found(_) | SearchProgress::NotFound) => {
                self.accept_search_result()
            }
            progress => Ok(progress),
        }
    }

    /// Read one bounded chunk without publishing a match or a repeat position.
    /// A completed scan remains cancellable until [Self::accept_search_result].
    pub fn scan_search(&mut self, budget: usize) -> Result<Option<SearchProgress>, Error> {
        if let Some((scan, progress)) = &self.references.ready {
            if scan.is_current(&self.analysis, &self.document) {
                return Ok(Some(*progress));
            }
            self.references.cancel();
            return Err(analysis_error(
                "document or decode profile changed during reference search",
            ));
        }
        if let Some(mut scan) = self.references.pending.take() {
            self.analysis.refresh(&mut self.document);
            if !scan.is_current(&self.analysis, &self.document) {
                self.references.cancel();
                return Err(analysis_error(
                    "document or decode profile changed during reference search",
                ));
            }
            let Some(budget) = self
                .analysis
                .prepare_reference_metadata(&mut self.document, budget)
                .inspect_err(|_| self.references.cancel())?
            else {
                let progress = SearchProgress::Pending {
                    next: scan.position(),
                };
                self.references.pending = Some(scan);
                return Ok(Some(progress));
            };
            let Some(budget) = scan
                .prepare_arm_target(&self.analysis, &mut self.document, budget)
                .inspect_err(|_| self.references.cancel())?
            else {
                let progress = SearchProgress::Pending {
                    next: scan.position(),
                };
                self.references.pending = Some(scan);
                return Ok(Some(progress));
            };
            let progress = scan.step(&self.analysis, &mut self.document, budget);
            self.note_stopped_decoder(progress.as_ref().err());
            let progress = progress.inspect_err(|_| self.references.cancel())?;
            match progress {
                SearchProgress::Pending { .. } => self.references.pending = Some(scan),
                SearchProgress::Found(_)
                | SearchProgress::NotFound
                | SearchProgress::Counted(_)
                | SearchProgress::DifferentByteMiss { .. } => {
                    self.references.ready = Some((scan, progress));
                }
            }
            return Ok(Some(progress));
        }
        let context = self.instruction_search_context();
        let budget =
            if let Some((next, mode)) = self.search.pending_elf_mappings(&self.document, context) {
                let Some((data, budget)) = InstructionSearchData::prepare_elf(
                    &mut self.analysis,
                    &mut self.document,
                    mode,
                    budget,
                )
                .inspect_err(|_| self.cancel_search())?
                else {
                    return Ok(Some(SearchProgress::Pending { next }));
                };
                self.search.set_instruction_data(data);
                budget
            } else {
                budget
            };
        let progress = self.search.scan(&mut self.document, context, budget);
        if progress.is_err() {
            self.analysis.cancel_reference_preparation();
        }
        progress
    }

    /// Publish the completed scan on its unchanged document and interpretation.
    pub fn accept_search_result(&mut self) -> Result<Option<SearchProgress>, Error> {
        if let Some((scan, progress)) = self.references.ready.take() {
            let origin = self.references.origin.take();
            if !scan.is_current(&self.analysis, &self.document) {
                return Err(analysis_error(
                    "document or decode profile changed during reference search",
                ));
            }
            let hit = scan.hit;
            self.references.resume = Some(scan);
            if let SearchProgress::Found(offset) = progress {
                self.analysis.walk.clear();
                if let Some(hit) = hit {
                    self.analysis.anchor_thumb_reference(hit);
                }
                if hit.and_then(ReferenceHit::relocation).is_some() {
                    let position = NavigationPosition {
                        kind: NavigationKind::Analysis,
                        ..self.navigation_position()
                    };
                    self.set_mode(ViewMode::Hex);
                    self.cursor = offset;
                    self.remember_navigation(position);
                } else {
                    self.set_mode(ViewMode::Code);
                    self.cursor = offset;
                    if let Some(origin) =
                        origin.filter(|origin| origin.kind == NavigationKind::HexReference)
                    {
                        self.remember_navigation(origin);
                    }
                    self.remember_code_location(LocationKind::ReferenceHit {
                        thumb_it: hit.and_then(|hit| hit.thumb_it),
                        top: None,
                    });
                    if let Some(origin) =
                        origin.filter(|origin| origin.kind != NavigationKind::HexReference)
                    {
                        self.remember_navigation(origin);
                    }
                }
            }
            return Ok(Some(progress));
        }
        let context = self.instruction_search_context();
        let progress = self.search.accept(&self.document, context);
        if !matches!(progress, Ok(None)) {
            let different_byte_origin = self.navigation.different_byte_origin.take();
            let target = match progress {
                Ok(Some(SearchProgress::Found(offset))) => Some(offset),
                Ok(Some(SearchProgress::NotFound)) if different_byte_origin.is_some() => {
                    let len = self.document.len();
                    if self.mode == ViewMode::Text {
                        Some(FileOffset::new(len))
                    } else {
                        len.checked_sub(1).map(FileOffset::new)
                    }
                }
                _ => None,
            };
            if let Some(offset) = target {
                let goto = if self.mode == ViewMode::Text && offset.get() == self.document.len() {
                    Command::GotoTextEof
                } else {
                    Command::Goto(offset)
                };
                self.dispatch(goto)?;
                if let Some(origin) = different_byte_origin {
                    if self.mode == ViewMode::Hex
                        && matches!(progress, Ok(Some(SearchProgress::NotFound)))
                    {
                        // The adapter centers the endpoint even if the cursor is already there.
                        self.remember_navigation_origin(origin);
                    } else {
                        self.remember_navigation(origin);
                    }
                } else if !self.is_editing() && self.document.generation() != u64::MAX {
                    self.navigation
                        .remember_search_hit(self.navigation_position());
                }
            }
        }
        progress
    }

    fn start_reference_list(
        &mut self,
        scope: ReferenceScope,
        raw_pointers: bool,
    ) -> Result<(), Error> {
        self.check_reference_view(false, None)?;
        self.analysis.refresh(&mut self.document);
        self.check_reference_decoder()?;
        let mut scan = self.prepare_reference_scan(false, None)?;
        scan.qualify_thumb_target(&self.analysis, &mut self.document)?;
        match scope {
            ReferenceScope::Image => {}
            ReferenceScope::Selection => {
                let range = self
                    .block_selection()
                    .filter(|block| !block.is_marking)
                    .map(|block| block.range)
                    .ok_or(Error::Block("Complete the marked block first"))?;
                scan.restrict(range, scope)?;
            }
            ReferenceScope::Region => {
                let range = self
                    .executable()
                    .and_then(|image| {
                        if let Some(target) = scan.netware_file_target {
                            return image.netware.as_ref()?.file_reference_range(target);
                        }
                        image.regions.iter().find_map(|region| {
                            let range = FileRange {
                                offset: region.file.offset,
                                len: region.file.len.min(region.memory_size),
                            };
                            range.contains(self.cursor).then_some(range)
                        })
                    })
                    .ok_or(Error::Unavailable(
                        "The current location has no file-backed region",
                    ))?;
                scan.restrict(range, scope)?;
            }
        }
        let domain = match self.executable() {
            Some(image) if image.ne.is_some() => ReferenceDomain::Ne,
            Some(_) if scan.netware_file_target.is_some() => ReferenceDomain::NetWareFile,
            Some(image) if image.netware.is_some() => ReferenceDomain::NetWareCode,
            Some(image) if image.dos.is_some() => ReferenceDomain::Dos,
            Some(image) if image.format == BinaryFormat::Com => ReferenceDomain::Com,
            Some(_) if self.analysis.shows_object_file() => ReferenceDomain::Object,
            Some(_) => ReferenceDomain::Preferred,
            None => ReferenceDomain::Raw,
        };
        if raw_pointers && domain != ReferenceDomain::Raw {
            return Err(Error::Unavailable(
                "Raw pointer candidates require a raw file interpretation",
            ));
        }
        scan.raw_pointers = raw_pointers;
        let query = scan.query(&self.analysis, scope, domain);
        self.cancel_search();
        self.analysis
            .start_arm_reference_metadata(&mut self.document)?;
        self.reference_list = Some(ReferenceList::new(query, scan));
        Ok(())
    }

    /// The current page, if the document and interpretation still match it.
    pub fn reference_list(&self) -> Option<&ReferenceList> {
        self.reference_list.as_ref().filter(|list| {
            list.query().bytewise == self.references.bytewise
                && list.is_current(&self.analysis, &self.document)
        })
    }

    /// Advance one bounded read without moving the editor cursor.
    pub fn step_reference_list(&mut self, budget: usize) -> Result<ReferenceListProgress, Error> {
        if self.reference_list().is_none() {
            return Err(Error::Unavailable(
                "The reference list is unavailable or stale",
            ));
        }
        let list = self.reference_list.as_mut().ok_or(Error::Unavailable(
            "The reference list is unavailable or stale",
        ))?;
        let Some(budget) = (if list.progress() == ReferenceListProgress::Scanning {
            self.analysis
                .prepare_reference_metadata(&mut self.document, budget)?
        } else {
            Some(budget)
        }) else {
            return Ok(ReferenceListProgress::Scanning);
        };
        let progress = list.step(&self.analysis, &mut self.document, budget)?;
        if let Some(Error::DecoderStopped { plugin, reason }) = list.decoder_failure() {
            self.analysis.contributed.stop(plugin, reason.clone());
        }
        Ok(progress)
    }

    fn follow_reference_hit(&mut self, index: usize) -> Result<Effect, Error> {
        if self.is_editing() {
            return Err(Error::EditingInProgress);
        }
        let hit = self
            .reference_list()
            .and_then(|list| list.hits().get(index))
            .copied()
            .ok_or(Error::Unavailable("The reference is unavailable or stale"))?;
        let origin = NavigationPosition {
            kind: NavigationKind::ReferenceList,
            ..self.navigation_position()
        };
        self.analysis.walk.clear();
        self.analysis.anchor_thumb_reference(hit);
        self.set_mode(if hit.kind.is_data() {
            ViewMode::Hex
        } else {
            ViewMode::Code
        });
        self.cursor = hit.source.offset;
        self.remember_navigation_origin(origin);
        Ok(Effect::PositionViewport(self.cursor))
    }

    /// Start a read-only collection over the current logical generation. A block
    /// is captured at invocation. An image scan covers the selected file slice.
    pub fn start_strings(&mut self, request: &StringRequest) -> Result<(), Error> {
        let len = self.document.len();
        let range = match request.scope {
            StringScope::File => FileRange {
                offset: FileOffset::new(0),
                len,
            },
            StringScope::Selection => self
                .block_selection()
                .filter(|block| !block.is_marking)
                .map(|block| block.range)
                .ok_or(Error::Block("complete the marked block first"))?,
            StringScope::Image => {
                self.refresh_analysis();
                self.executable()
                    .map(|image| image.slice)
                    .ok_or_else(|| analysis_error("no executable image is selected"))?
            }
            StringScope::Range(range) => range,
        };
        let scan = StringScan::new(request, range, self.document.generation(), len)?;
        self.strings = Some((request.scope, scan));
        Ok(())
    }

    /// Capture the current search for independent, bounded Strings Store output.
    pub fn begin_string_store(&mut self) -> Result<crate::strings::StringStore, Error> {
        self.validate_strings()?;
        let scan = self
            .strings()
            .ok_or_else(|| analysis_error("no active string collection"))?;
        crate::strings::StringStore::new(scan, self.document.len())
    }

    /// Drop the current page and all pending string work without moving.
    pub fn cancel_strings(&mut self) {
        self.strings = None;
    }

    #[must_use]
    pub fn strings(&self) -> Option<&StringScan> {
        let (scope, scan) = self.strings.as_ref()?;
        self.check_strings(*scope, scan).ok().map(|()| scan)
    }

    pub fn next_string_page(&mut self) -> Result<bool, Error> {
        self.validate_strings()?;
        Ok(self
            .strings
            .as_mut()
            .is_some_and(|(_, scan)| scan.next_page()))
    }

    pub fn previous_string_page(&mut self) -> Result<bool, Error> {
        self.validate_strings()?;
        Ok(self
            .strings
            .as_mut()
            .is_some_and(|(_, scan)| scan.previous_page()))
    }

    pub fn step_strings(&mut self, budget: usize) -> Result<StringProgress, Error> {
        self.validate_strings()?;
        let (_, scan) = self
            .strings
            .as_mut()
            .ok_or_else(|| analysis_error("no active string collection"))?;
        scan.step(&mut self.document, budget)
    }

    fn check_strings(&self, scope: StringScope, scan: &StringScan) -> Result<(), Error> {
        scan.check_generation(self.document.generation())?;
        if scope == StringScope::Image
            && self.executable().map(|image| image.slice) != Some(scan.range())
        {
            return Err(analysis_error("the selected image changed; reread strings"));
        }
        Ok(())
    }

    fn validate_strings(&mut self) -> Result<(), Error> {
        if let Some((StringScope::Image, _)) = &self.strings {
            self.refresh_analysis();
        }
        let (scope, scan) = self
            .strings
            .as_ref()
            .ok_or_else(|| analysis_error("no active string collection"))?;
        self.check_strings(*scope, scan)
    }

    fn string_target(&mut self, index: usize) -> Result<FileOffset, Error> {
        self.validate_strings()?;
        let offset = self
            .strings()
            .and_then(|scan| scan.hits().get(index))
            .map(|hit| hit.range.offset)
            .ok_or_else(|| analysis_error("no string at that index on the current page"))?;
        // Verify native source identity at the target before moving, even if
        // no logical edit changed the generation since the scan.
        if self.document.read_at(offset, &mut [0])? != 1 {
            return Err(analysis_error(
                "string target is no longer backed by the document",
            ));
        }
        Ok(offset)
    }

    pub fn dispatch(&mut self, command: Command) -> Result<Effect, Error> {
        if self.is_recording()
            && matches!(
                command,
                Command::Save
                    | Command::SaveCopy
                    | Command::BrowseFiles
                    | Command::FileNavigation(_)
            )
        {
            return Err(analysis_error(
                "Stop the recording before saving or switching files",
            ));
        }
        // Internal dispatches (for example resolving a virtual address to a
        // file offset) represent the outer command's implementation detail.
        let mut recording = self.recording.take();
        let reference_context = self.analysis.reference_context();
        let listing = self.edited_listing();
        let edit_start = (command == Command::DiscardEdit)
            .then(|| self.edit_start.take())
            .flatten();
        let result = self.dispatch_command(command);
        self.keep_edited_listing(listing);
        if let Some((cursor, listing)) = edit_start
            && result.is_ok()
            && self.mode != ViewMode::Text
        {
            self.analysis.walk.clear();
            self.cursor = FileOffset::new(cursor.get().min(self.document.len()));
            self.keep_listing_mode(listing);
        }
        let context_changed = self
            .analysis
            .note_reference_context_change(reference_context);
        // Mode exchanges during navigation can be reversed. Explicit changes
        // retire origins derived from the previous decoder or address mapping.
        if context_changed
            && result.is_ok()
            && matches!(
                command,
                Command::SetDecodeMode(_)
                    | Command::SetAddressMap(_)
                    | Command::SetCpuProfile(_)
                    | Command::SetArmRevision(_)
                    | Command::SetEndian(_)
                    | Command::SetRawBase(_)
                    | Command::SetDosCom(_)
                    | Command::SetRaw(_)
            )
        {
            let (interpretation, symbol_mode) = self.analysis.reference_context();
            self.navigation
                .invalidate_analysis_origins(interpretation, symbol_mode);
            self.analysis.history.clear();
        }
        if result.is_ok()
            && !matches!(command, Command::FillBlock(_))
            && let Some(recording) = &mut recording
        {
            recording.accept(command);
        }
        self.recording = recording;
        result
    }

    fn dispatch_command(&mut self, command: Command) -> Result<Effect, Error> {
        let origin = matches!(
            command,
            Command::GotoVirtual(_)
                | Command::GotoDotted(_)
                | Command::GotoPeSectionOffset(_)
                | Command::GotoDos(_)
                | Command::GotoEntry
                | Command::GotoRegion(_)
                | Command::GotoFileTarget(_)
                | Command::SelectFileBlock(_)
                | Command::FollowCursorOffset { .. }
                | Command::GotoLastSearchHit
                | Command::GotoInterruptedSearch
                | Command::GotoSymbol(_)
                | Command::GotoSymbolRecord(_)
                | Command::GotoStructure(_)
                | Command::GotoStructureInCode(_)
                | Command::GotoStructureInHex(_)
                | Command::GotoStructureRecord(_)
        )
        .then(|| self.navigation_position());
        let effect = self.apply_command(command)?;
        if let Some(origin) = origin {
            self.remember_navigation(origin);
        }
        Ok(effect)
    }

    fn apply_command(&mut self, command: Command) -> Result<Effect, Error> {
        match command {
            Command::BeginEdit => {
                if self.read_only {
                    return Err(Error::ReadOnly);
                }
                if !self.is_editing() {
                    self.references.cancel();
                    self.document.discard();
                    self.finish_block();
                    if self.mode == ViewMode::Code {
                        self.insert_mode = false;
                    }
                    self.edit_session = Some(Arc::new(()));
                    self.edit_start = (self.mode != ViewMode::Text)
                        .then_some((self.cursor, self.analysis.symbol_mode));
                }
            }
            Command::DiscardEdit => {
                if self.is_editing() {
                    let structural = self.document.has_structural_edits();
                    self.document.discard();
                    self.edit_session = None;
                    self.insert_mode = false;
                    if structural {
                        self.structure_changed();
                    } else {
                        self.cursor = self.clamp(self.cursor.get());
                    }
                }
            }
            Command::OpenIntegerEdit(kind) => {
                self.check_integer_editor(kind)?;
                let target = IntegerTarget {
                    offset: self.cursor,
                    width: kind.width(),
                    order: Endian::Little,
                };
                let value = self.read_integer(target)?;
                return Ok(Effect::OpenIntegerEdit {
                    kind,
                    target,
                    value,
                });
            }
            Command::WriteInteger { target, value } => self.write_integer(target, value)?,
            Command::PutInteger {
                width,
                order,
                value,
            } => self.put_integer(width, order, value)?,
            Command::XorPattern {
                pattern,
                high_digit,
            } => self.apply_xor_pattern(pattern, high_digit)?,
            Command::WriteHeaderField { target, value } => {
                self.write_header_field(target, value)?;
            }
            Command::OpenAssembly => {
                self.go_to_last_instruction()?;
                self.assembly_site()?;
                return Ok(Effect::OpenAssembly);
            }
            Command::ReplayAssembly(patch) => self.replay_assembly_patch(patch)?,
            Command::NopInstruction => {
                self.check_nop_block()?;
                self.go_to_last_instruction()?;
                let patch = self.preview_nop_patch()?;
                let cursor = self.cursor;
                self.apply_assembly_patch(&patch)?;
                // HIEW 8.63 leaves the cursor on the NOPs it wrote.
                self.cursor = cursor;
            }
            Command::AppendHexByte(byte) => self.append_hex_byte(byte)?,
            Command::WriteHexWord { odd, value } => self.write_hex_word(odd, value)?,
            Command::RestoreHexWord { odd, previous } => self.restore_hex_word(odd, previous)?,
            Command::WriteByte(byte) => {
                self.require_editing()?;
                if self.insert_mode {
                    self.document.insert_fill(self.cursor, 1, byte)?;
                    self.structure_changed();
                } else {
                    self.document.overwrite(self.cursor, &[byte])?;
                }
                let next = self.cursor.get().saturating_add(1);
                self.cursor = if matches!(self.mode, ViewMode::Hex | ViewMode::Code) {
                    FileOffset::new(next.min(self.document.len()))
                } else {
                    self.clamp(next)
                };
            }
            Command::WriteCharacter { encoded, replaced } => {
                self.require_editing()?;
                if self.mode != ViewMode::Text {
                    return Err(analysis_error("Character entry is available in Text edit"));
                }
                if replaced > 4 || self.insert_mode != (replaced == 0) {
                    return Err(analysis_error(
                        "Character span does not match the active edit mode",
                    ));
                }
                let bytes = encoded.bytes();
                self.document
                    .replace_literal(self.cursor, u64::from(replaced), bytes)?;
                let end = self.cursor.get() + bytes.len() as u64;
                if usize::from(replaced) != bytes.len() {
                    self.structure_changed();
                }
                if self.insert_mode || end < self.document.len() {
                    self.cursor = FileOffset::new(end);
                }
            }
            Command::ToggleInsert => {
                if !self.document.source().supports_structural_edits() {
                    return Err(Error::Unavailable(
                        "This source supports in-place overwrites only",
                    ));
                }
                if self.mode == ViewMode::Text {
                    self.require_editing()?;
                } else {
                    self.require_resize()?;
                }
                if self.mode == ViewMode::Code && self.is_editing() {
                    return Err(Error::Analysis(
                        "Choose block placement from Decode view".into(),
                    ));
                }
                self.insert_mode = !self.insert_mode;
                self.cursor = self.clamp(self.cursor.get());
            }
            Command::InsertFill { length, byte } => {
                self.require_resize()?;
                self.document.insert_fill(self.cursor, length, byte)?;
                if length != 0 {
                    self.edit_session.get_or_insert_with(|| Arc::new(()));
                    self.structure_changed();
                }
            }
            Command::DeleteBytes(length) => {
                self.require_editing()?;
                self.require_resize()?;
                self.document.delete(self.cursor, length)?;
                if length != 0 {
                    self.structure_changed();
                }
            }
            Command::Truncate => {
                self.require_editing()?;
                self.require_resize()?;
                let len = self.document.len();
                self.document.truncate(self.cursor)?;
                if self.document.len() != len {
                    self.structure_changed();
                }
            }
            Command::DeleteBlock => {
                self.require_resize()?;
                self.require_block_view()?;
                let block = self
                    .block_selection()
                    .filter(|block| !block.is_marking)
                    .ok_or(Error::Block("Finish marking a block before deleting it"))?;
                self.document.delete(block.range.offset, block.range.len)?;
                self.edit_session = Some(Arc::new(()));
                self.cursor = block.range.offset;
                self.structure_changed();
            }
            Command::TransferBlock {
                transfer,
                placement,
            } => {
                let source = self.transfer_source()?;
                if let Some(destination) =
                    self.document
                        .transfer_block(source, self.cursor, transfer, placement)?
                {
                    self.accept_block_transfer(placement, destination);
                }
            }
            Command::RestoreByte => {
                self.require_editing()?;
                if !self.retract_hex_cell(self.cursor.get(), 1, false)? {
                    self.document.restore_older_byte(self.cursor)?;
                }
            }
            Command::RestoreFirstValue => {
                self.require_editing()?;
                if !self.document.has_first_value(self.cursor) {
                    return Err(Error::Unavailable(
                        "No saved edit has changed the first value of this byte",
                    ));
                }
                self.document
                    .restore_older::<1>(self.cursor, OlderValue::First)?;
            }
            Command::RestorePreviousByte => {
                self.require_editing()?;
                if let Some(previous) = self.cursor.get().checked_sub(1)
                    && !self.retract_hex_cell(previous, 1, true)?
                {
                    let offset = FileOffset::new(previous);
                    self.document.restore_byte(offset)?;
                    self.cursor = offset;
                }
            }
            Command::RestorePreviousByteWithHighDigit(digit) => {
                self.require_editing()?;
                if self.mode == ViewMode::Text || self.insert_mode || digit > 0x0f {
                    return Err(analysis_error(
                        "a high hex digit requires Hex or Decode overwrite",
                    ));
                }
                self.document
                    .retain_high_digit_and_restore_previous(self.cursor, digit)?;
                self.cursor = FileOffset::new(self.cursor.get().saturating_sub(1));
            }
            Command::Undo | Command::Redo => {
                self.require_editing()?;
                let layout_changed = self
                    .document
                    .next_history_changes_layout(command == Command::Redo);
                if command == Command::Undo {
                    self.document.undo()?;
                } else {
                    self.document.redo()?;
                }
                if layout_changed {
                    self.structure_changed();
                }
            }
            Command::ToggleBlock => {
                self.require_block_view()?;
                self.set_block_mark(match self.block {
                    None => Some(BlockMark::Tracking(self.block_cursor())),
                    Some(mark @ BlockMark::Tracking(_)) => Some(mark.finish(self.block_cursor())),
                    Some(BlockMark::Fixed { .. }) => None,
                });
            }
            Command::ClearBlock => self.block = None,
            Command::SelectWholeBlock => {
                self.require_block_view()?;
                self.set_block_mark(Some(BlockMark::Fixed {
                    anchor: FileOffset::new(0),
                    edge: FileOffset::new(self.document.len() - 1),
                }));
            }
            Command::SelectFileBlock(range) => {
                self.require_block_view()?;
                let end = range.end().map_err(analysis_error)?.get();
                if range.len == 0 || end > self.document.len() {
                    return Err(Error::OutOfBounds {
                        offset: range.offset.get(),
                        length: range.len,
                        document_len: self.document.len(),
                    });
                }
                self.set_block_mark(Some(BlockMark::Fixed {
                    anchor: range.offset,
                    edge: FileOffset::new(end - 1),
                }));
                self.analysis.symbol_mode = None;
                self.analysis.walk.clear();
                self.cursor = range.offset;
            }
            Command::ResizeBlock => {
                self.require_block_view()?;
                let block = self
                    .block
                    .ok_or(Error::Block("Mark a block with * first"))?;
                self.set_block_mark(Some(block.resize(self.block_cursor())));
            }
            Command::ShiftBlock(delta) => {
                self.require_block_view()?;
                let range = self
                    .block_selection()
                    .filter(|block| !block.is_marking)
                    .ok_or(Error::Block("Finish marking a block first"))?
                    .range;
                let first = range
                    .offset
                    .get()
                    .checked_add_signed(delta)
                    .ok_or(Error::Block("The block cannot move before the file start"))?;
                let last = first
                    .checked_add(range.len - 1)
                    .filter(|&last| last < self.document.len())
                    .ok_or(Error::Block("The block cannot move past the file end"))?;
                self.set_block_mark(Some(BlockMark::Fixed {
                    anchor: FileOffset::new(first),
                    edge: FileOffset::new(last),
                }));
                // The cursor stays on its byte of the block, so the view follows.
                if range.contains(self.cursor) {
                    return self.dispatch(Command::Move(delta));
                }
            }
            Command::GotoBlockBoundary(boundary) => {
                self.require_block_view()?;
                let block = self
                    .block
                    .filter(|_| self.block_selection().is_some())
                    .ok_or(Error::Block("Mark a block with * first"))?;
                let offset = block.boundary(boundary, self.block_cursor());
                return self.dispatch(Command::Goto(offset));
            }
            Command::OpenExtensions => {
                self.require_extension_context()?;
                return Ok(Effect::OpenExtensions);
            }
            Command::RunExtension(operation) => {
                self.require_extension_context()?;
                if operation == Operation::InvertBlock && self.read_only {
                    return Err(Error::ReadOnly);
                }
                self.require_block_view()?;
                let range = self
                    .block_selection()
                    .filter(|block| !block.is_marking)
                    .ok_or(Error::Block(
                        "Finish marking a block before running this extension",
                    ))?
                    .range;
                match operation {
                    Operation::FirstBlockByte => {
                        return self.dispatch(Command::GotoFileTarget(range.offset));
                    }
                    Operation::InvertBlock => {
                        let count = usize::try_from(range.len)
                            .ok()
                            .filter(|count| *count <= MAX_EXTENSION_BYTES)
                            .ok_or(Error::LimitExceeded {
                                resource: "extension block",
                                limit: MAX_EXTENSION_BYTES,
                            })?;
                        let mut bytes = vec![0; count];
                        if self.document.read_at(range.offset, &mut bytes)? != count {
                            return Err(Error::Block("Extension block extends beyond the file"));
                        }
                        for byte in &mut bytes {
                            *byte = !*byte;
                        }
                        self.document.overwrite(range.offset, &bytes)?;
                        self.edit_session = Some(Arc::new(()));
                        self.insert_mode = false;
                    }
                }
            }
            Command::OpenStrings => {
                if self.is_editing() {
                    return Err(Error::EditingInProgress);
                }
                return Ok(Effect::OpenStrings);
            }
            Command::GotoString(index) => {
                let offset = self.string_target(index)?;
                self.dispatch(Command::Goto(offset))?;
                return Ok(Effect::PositionViewport(offset));
            }
            Command::FindStringReferences(index) => {
                let offset = self.string_target(index)?;
                self.start_references(false, Some(offset))?;
            }
            Command::OpenCalculator => return Ok(Effect::OpenCalculator),
            Command::ExportScreen => return Ok(Effect::ExportScreen),
            Command::ReviewPatches => return Ok(Effect::ReviewPatches),
            Command::ShowAddresses => return Ok(Effect::ShowAddresses),
            Command::PreviewPeChecksum => return Ok(Effect::PreviewPeChecksum),
            Command::ExportPatch => return Ok(Effect::ExportPatch),
            Command::ImportPatch if self.read_only => return Err(Error::ReadOnly),
            Command::ImportPatch => return Ok(Effect::ImportPatch),
            Command::FillBlock(pattern) => self.start_block_fill(pattern)?,
            Command::FillBlockRandom { seed } => self.fill_block_random(seed)?,
            Command::ExportBlock | Command::PrintBlock => {
                if self.is_editing() {
                    return Err(Error::EditingInProgress);
                }
                let block = self
                    .block_selection()
                    .filter(|selection| !selection.is_marking)
                    .ok_or(Error::Block(
                        "Finish marking a block with * before exporting",
                    ))?;
                return if command == Command::PrintBlock {
                    self.require_block_view()?;
                    Ok(Effect::PrintBlock(block.range))
                } else {
                    Ok(Effect::ExportBlock(block.range))
                };
            }
            Command::OpenBlockImport => {
                self.require_block_import()?;
                return Ok(Effect::OpenBlockImport);
            }
            Command::Move(delta) => {
                self.analysis.walk.clear();
                let offset = if delta < 0 {
                    self.cursor.get().saturating_sub(delta.unsigned_abs())
                } else {
                    self.cursor.get().saturating_add(delta as u64)
                };
                self.cursor = self.clamp(offset);
            }
            Command::Goto(offset) => {
                self.analysis.symbol_mode = None;
                self.analysis.walk.clear();
                self.cursor = self.clamp(offset.get());
            }
            Command::MoveRows { rows, width } => self.move_rows(rows, width),
            Command::GotoRowStart { width, phase } => {
                self.go_to_cell(self.row_start(width, phase));
            }
            Command::GotoRowEnd { width, phase, eof } => self.go_to_row_end(width, phase, eof),
            Command::MoveTextRows(rows) => return self.request_text_rows(rows),
            Command::MoveOnScreen {
                rows,
                width,
                inside,
                ..
            } => self.move_on_screen(rows, width, inside)?,
            Command::GotoHexEof => {
                if self.mode != ViewMode::Hex && !(self.mode == ViewMode::Code && self.is_editing())
                {
                    return Err(analysis_error(
                        "End-of-file cursor is available in Hex and Decode edit",
                    ));
                }
                self.analysis.symbol_mode = None;
                self.analysis.walk.clear();
                self.cursor = FileOffset::new(self.document.len());
            }
            Command::GotoTextEof => {
                if self.mode != ViewMode::Text {
                    return Err(analysis_error("End-of-file row is available in Text mode"));
                }
                if self.is_editing() {
                    return Err(Error::EditingInProgress);
                }
                self.analysis.symbol_mode = None;
                self.analysis.walk.clear();
                self.cursor = FileOffset::new(self.document.len());
            }
            Command::GotoVirtual(address) => {
                self.refresh_analysis();
                let offset = self.analysis.virtual_offset(address, self.document.len())?;
                let effect = self.dispatch(Command::Goto(offset))?;
                // A mirror keeps its own addresses.
                self.analysis.set_map_alias(address.get());
                return Ok(effect);
            }
            Command::GotoDotted(value) => {
                self.refresh_analysis();
                let value = value
                    .checked_mul(self.typed_unit())
                    .ok_or(Error::GotoOutside("the address exceeds 64 bits"))?;
                let bundle = self.bundle_layout();
                let value = bundle.map_or(value, |bundle| bundle.row_address(value));
                let offset = self.analysis.dotted_offset(value, self.document.len())?;
                let effect = self.dispatch(Command::Goto(offset))?;
                self.analysis.set_map_alias(value);
                return Ok(effect);
            }
            Command::GotoPeSectionOffset(value) => {
                self.refresh_analysis();
                let offset =
                    self.analysis
                        .section_offset(self.cursor, value, self.document.len())?;
                return self.dispatch(Command::Goto(offset));
            }
            Command::GotoDos(address) => {
                self.refresh_analysis();
                match self.executable() {
                    Some(image) if image.dos.is_some() => {}
                    Some(image) if image.format == BinaryFormat::Com => {
                        if address.segment != 0 {
                            return Err(analysis_error(
                                "DOS COM accepts only segment 0000 relative to the program segment prefix",
                            ));
                        }
                    }
                    _ => {
                        return Err(analysis_error(
                            "DOS segment:offset requires an interpreted DOS MZ or COM image",
                        ));
                    }
                }
                return self.apply_command(Command::GotoVirtual(address.linear()));
            }
            Command::GotoEntry => {
                self.refresh_analysis();
                if let Some(active) = self.analysis.active_map() {
                    // The entry vector of an extension's map, in the current mode.
                    let entry =
                        active
                            .map
                            .entry()
                            .map(|vector| vector.address)
                            .ok_or_else(|| {
                                analysis_error(format!(
                                    "the address map of {} names no entry vector",
                                    active.space.label()
                                ))
                            })?;
                    return self.apply_command(Command::GotoVirtual(VirtualAddress::new(entry)));
                }
                let offset = match self.executable().and_then(Executable::entry_descriptor) {
                    Some(Ok(code)) if self.mode == ViewMode::Code => {
                        self.analysis.operand_offset(code, self.document.len())?
                    }
                    _ => self.analysis.entry_offset(self.document.len())?,
                };
                self.analysis.symbol_mode = None;
                if self
                    .analysis
                    .interpretation
                    .dos_code_segment
                    .take()
                    .is_some()
                {
                    self.analysis.reset_code_window();
                } else {
                    self.analysis.walk.clear();
                }
                self.cursor = offset;
                if self.leave_code_for_descriptor(offset) {
                    return Ok(Effect::PositionViewport(offset));
                }
            }
            Command::GotoRegion(index) => {
                self.refresh_analysis();
                let region = self
                    .executable()
                    .and_then(|image| image.regions.get(index))
                    .ok_or_else(|| Error::Analysis("no such executable region".into()))?;
                if region.file.len == 0 {
                    return Err(Error::Analysis("this region is not file-backed".into()));
                }
                let offset = region.file.offset;
                self.analysis.symbol_mode = None;
                self.analysis.walk.clear();
                self.cursor = offset;
            }
            Command::OpenCursorOffsets(menu) => {
                self.require_cursor_offsets(menu == CursorOffsetMenu::Relative)?;
                return Ok(Effect::OpenCursorOffsets(menu));
            }
            Command::FollowCursorOffset { source, target } => {
                return self.follow_cursor_offset(source, target);
            }
            Command::GotoFileTarget(offset) => {
                let document_len = self.document.len();
                if offset.get() >= document_len.max(1) {
                    return Err(Error::OutOfBounds {
                        offset: offset.get(),
                        length: 1,
                        document_len,
                    });
                }
                return self.dispatch(Command::Goto(offset));
            }
            Command::GotoLastSearchHit => {
                let offset = self.last_search_hit().ok_or_else(|| {
                    analysis_error("no match recorded for the current document bytes")
                })?;
                self.search.show_match_highlight();
                return self.dispatch(Command::Goto(offset));
            }
            Command::GotoInterruptedSearch => {
                let offset = self.interrupted_search_position().ok_or_else(|| {
                    analysis_error("no interrupted search for the current document bytes")
                })?;
                return self.dispatch(Command::Goto(offset));
            }
            Command::SelectSlice(index) => {
                self.cursor = self.analysis.select_slice(&mut self.document, index)?;
                self.clear_navigation_history();
            }
            Command::GotoStructure(selection)
            | Command::GotoStructureInCode(selection)
            | Command::GotoStructureInHex(selection)
            | Command::GotoStructureRecord(selection) => {
                self.refresh_analysis();
                let image = self
                    .executable()
                    .ok_or_else(|| analysis_error("executable structures are unavailable"))?;
                if image.generation != selection.generation
                    || image.generation == u64::MAX
                    || image.slice != selection.slice
                    || image.selected_slice != selection.selected_slice
                {
                    return Err(analysis_error(
                        "structure selection is stale; reopen the current image's records",
                    ));
                }
                let record = image
                    .structure_record(selection.index)
                    .ok_or_else(|| analysis_error("no such structure record"))?;
                let range = if matches!(command, Command::GotoStructureRecord(_)) {
                    Some(record.record)
                } else {
                    record.target
                };
                let offset = if let Some(range) = range {
                    if range.len == 0
                        || range.end().map_err(analysis_error)?.get() > self.document.len()
                    {
                        return Err(analysis_error(
                            "structure span has no backing bytes in the document",
                        ));
                    }
                    range.offset
                } else {
                    record
                        .target_point()
                        .filter(|offset| offset.get() < self.document.len())
                        .ok_or_else(|| {
                            analysis_error(format!(
                                "This structure has no file-backed target. {}",
                                record.detail
                            ))
                        })?
                };
                self.analysis.symbol_mode = None;
                self.analysis.walk.clear();
                self.cursor = offset;
                match command {
                    Command::GotoStructureInCode(_) => self.set_mode(ViewMode::Code),
                    Command::GotoStructureInHex(_) => {
                        self.set_mode(ViewMode::Hex);
                        return Ok(Effect::PositionViewport(offset));
                    }
                    _ => {}
                }
            }
            Command::GotoSymbol(index) | Command::GotoSymbolRecord(index) => {
                self.refresh_symbols();
                let table = self.symbols().ok_or_else(|| {
                    analysis_error(
                        self.symbol_problem()
                            .unwrap_or("symbol tables are unavailable"),
                    )
                })?;
                let symbol = table
                    .entries
                    .get(index)
                    .ok_or_else(|| analysis_error("no such symbol record"))?;
                let target = symbol.target;
                let follow_target = matches!(command, Command::GotoSymbol(_));
                let offset = match (follow_target, target) {
                    (false, _) => symbol.record.offset,
                    (true, SymbolTarget::Unavailable) => {
                        return Err(analysis_error(
                            "this symbol has no file-backed target; inspect its metadata record instead",
                        ));
                    }
                    (true, SymbolTarget::PeExportForwarder(source)) => {
                        if source.end().map_err(analysis_error)?.get() > self.document.len() {
                            return Err(analysis_error("forwarder string is outside the document"));
                        }
                        source.offset
                    }
                    (true, target) => {
                        target
                            .file_offset(self.executable().ok_or_else(|| {
                                analysis_error("executable mapping is unavailable")
                            })?)
                            .map_err(analysis_error)?
                    }
                };
                if offset.get() >= self.document.len() {
                    return Err(analysis_error("symbol position is outside the document"));
                }
                let symbol_mode = if follow_target {
                    target.instruction_mode().or_else(|| {
                        let mode = self.analysis.state_mode(target.state()?)?;
                        (Some(mode) != self.analysis.inferred_mode()).then_some(mode)
                    })
                } else {
                    None
                };
                if self.analysis.symbol_mode != symbol_mode {
                    self.analysis.symbol_mode = symbol_mode;
                    self.analysis.reset_code_window();
                } else {
                    self.analysis.walk.clear();
                }
                if symbol_mode == Some(DecodeMode::Thumb) {
                    self.analysis.anchor_thumb_symbol(offset);
                }
                self.cursor = offset;
                if follow_target && matches!(target, SymbolTarget::PeExportForwarder(_)) {
                    self.set_mode(ViewMode::Hex);
                    return Ok(Effect::PositionViewport(offset));
                }
                if follow_target && self.leave_code_for_descriptor(offset) {
                    return Ok(Effect::PositionViewport(offset));
                }
            }
            Command::SetDecodeMode(mode) => {
                if let Some(DecodeMode::Contributed(name)) = mode
                    && self.analysis.contributed.architecture(name).is_none()
                {
                    return Err(analysis_error(format!(
                        "No loaded extension decodes {name}"
                    )));
                }
                self.analysis.interpretation.mode = mode;
                self.analysis.interpretation.dos_code_segment = None;
                self.analysis.symbol_mode = None;
                self.analysis.reset_code_window();
            }
            Command::SetAddressMap(choice) => {
                if let MapChoice::Selected(name) = choice
                    && !self
                        .analysis
                        .maps
                        .spaces()
                        .iter()
                        .any(|space| space.name == name)
                {
                    return Err(analysis_error(format!("No loaded extension maps {name}")));
                }
                if self.analysis.interpretation.map != choice {
                    self.analysis.interpretation.map = choice;
                    self.analysis.map_view = MapView::default();
                    self.analysis.maps.forget_active();
                    self.analysis.reset_code_window();
                }
            }
            Command::SelectBank { slot, bank } => return self.select_bank(slot, bank),
            Command::SetFormatView(choice) => {
                if let crate::format_view::ViewChoice::Selected(plugin) = choice
                    && !self
                        .analysis
                        .format_views
                        .views
                        .iter()
                        .any(|view| view.plugin == plugin)
                {
                    return Err(analysis_error(format!(
                        "No loaded extension shows the format view {plugin}"
                    )));
                }
                self.analysis.format_views.choice = choice;
            }
            Command::SetPixelView(choice) => {
                if let crate::pixels::PixelChoice::Selected(view) = choice
                    && !self
                        .analysis
                        .pixel_views
                        .views
                        .iter()
                        .any(|loaded| loaded.name == view)
                {
                    return Err(analysis_error(format!(
                        "No loaded extension shows the pixel view {view}"
                    )));
                }
                self.analysis.pixel_views.choice = choice;
            }
            Command::SetCpuProfile(cpu) => {
                if let Some(CpuProfile::Contributed(profile)) = cpu
                    && !self
                        .analysis
                        .contributed
                        .architectures()
                        .iter()
                        .any(|architecture| architecture.profile_index(profile).is_some())
                {
                    return Err(analysis_error(format!(
                        "No loaded extension declares the CPU profile {profile}"
                    )));
                }
                if self.analysis.interpretation.cpu != cpu {
                    self.analysis.interpretation.cpu = cpu;
                    self.analysis.reset_code_window();
                }
            }
            Command::SetArmRevision(revision) => {
                if self.analysis.interpretation.arm_revision != revision {
                    self.analysis.interpretation.arm_revision = revision;
                    self.analysis.reset_code_window();
                }
            }
            Command::SetEndian(endian) => {
                self.analysis.interpretation.endian = endian;
                self.analysis.interpretation.dos_code_segment = None;
                self.analysis.reset_code_window();
            }
            Command::OpenDisplayBase | Command::SetDisplayBase(_)
                if self.is_editing() || self.mode == ViewMode::Text =>
            {
                return Err(analysis_error("Base is available in Hex and Code view"));
            }
            Command::OpenDisplayBase => return Ok(Effect::OpenDisplayBase),
            Command::SetDisplayBase(request) => {
                self.display_base = request.resolve(self.cursor.get());
                self.show_file_offsets = true;
            }
            Command::ToggleFileOffsets => {
                if self.is_editing() || self.mode == ViewMode::Text {
                    return Err(analysis_error(
                        "Address display can change in Hex and Code view",
                    ));
                }
                self.refresh_analysis();
                if self.has_address_mapping() {
                    self.show_file_offsets = !self.show_file_offsets;
                }
            }
            Command::SetRawBase(base) => {
                self.analysis.interpretation.base = Some(base);
                self.analysis.interpretation.raw = true;
                self.analysis.interpretation.dos_com = false;
                self.analysis.interpretation.dos_code_segment = None;
                self.analysis.invalidate();
            }
            Command::SetDosCom(enabled) => {
                if self.analysis.interpretation.dos_com != enabled {
                    let interpretation = &mut self.analysis.interpretation;
                    interpretation.dos_com = enabled;
                    interpretation.raw = false;
                    interpretation.base = None;
                    interpretation.slice = None;
                    interpretation.dos_code_segment = None;
                    self.analysis.invalidate();
                }
            }
            Command::SetRaw(raw) => {
                self.analysis.interpretation.raw = raw;
                self.analysis.interpretation.dos_com = false;
                self.analysis.interpretation.dos_code_segment = None;
                if !raw {
                    self.analysis.interpretation.base = None;
                }
                self.analysis.invalidate();
            }
            Command::FollowBranch(number) => return self.follow_branch(number),
            Command::OpenBranchSlot(number) => return self.open_branch_slot(number),
            Command::OpenInstructionRelocations => {
                return Ok(Effect::OpenInstructionRelocations(
                    self.instruction_relocations()?,
                ));
            }
            Command::GotoInstructionRelocation(selection) => {
                return self.goto_instruction_relocation(selection);
            }
            Command::ReturnBranch => return self.return_code(),
            Command::ReturnNavigation => return self.return_navigation(),
            Command::GoForward => return self.go_forward(),
            Command::OpenReferenceList {
                scope,
                raw_pointers,
            } => {
                self.start_reference_list(
                    scope.unwrap_or_default(),
                    raw_pointers.unwrap_or_default(),
                )?;
                return Ok(Effect::OpenReferenceList);
            }
            Command::ChangeReferencePage(backward) => {
                if self.reference_list().is_none() {
                    return Err(Error::Unavailable(
                        "The reference list is unavailable or stale",
                    ));
                }
                if !self
                    .reference_list
                    .as_mut()
                    .is_some_and(|list| list.change_page(backward))
                {
                    return Err(Error::Unavailable("No reference page in that direction"));
                }
            }
            Command::FollowReferenceHit(index) => return self.follow_reference_hit(index),
            Command::CloseReferenceList => {
                self.reference_list = None;
                self.analysis.cancel_reference_preparation();
            }
            Command::FindReferences => self.start_references(false, None)?,
            Command::NextReference => self.start_references(true, None)?,
            Command::ToggleReferenceAlignment
                if !self.is_editing() && self.mode == ViewMode::Code =>
            {
                self.references.bytewise = !self.references.bytewise;
                self.reference_list = None;
                self.references.cancel();
                self.analysis.cancel_reference_preparation();
                self.references.resume = None;
            }
            Command::ToggleReferenceAlignment => {
                return Err(analysis_error(
                    "reference scan mode is available in Code view",
                ));
            }
            Command::MoveCode(count) => self.move_code(count)?,
            Command::ResyncCode => {
                self.analysis.reset_code_window();
                self.mode = ViewMode::Code;
            }
            Command::Bookmark(command) => return self.bookmark(command),
            Command::OpenAnnotations(dialog) => {
                self.check_annotation_context()?;
                self.refresh_analysis();
                return Ok(Effect::OpenAnnotations(dialog));
            }
            Command::SetAnnotationText {
                kind,
                domain,
                text,
                id,
            } => self.set_annotation_text(kind, domain, text.as_str(), id)?,
            Command::SetAnnotationColor(color) => self.set_annotation_color(color)?,
            Command::RemoveAnnotation(id) => {
                self.check_annotation_context()?;
                self.annotations.remove(id)?;
            }
            Command::RetargetAnnotation(id) => self.retarget_annotation(id)?,
            Command::GotoAnnotation(id) => return self.goto_annotation(id),
            Command::NextColorMark => return self.next_color_mark(),
            Command::SetMode(mode) => self.set_mode(mode),
            Command::CycleMode => self.set_mode(match self.mode {
                ViewMode::Text => ViewMode::Hex,
                ViewMode::Hex => ViewMode::Code,
                ViewMode::Code => ViewMode::Text,
            }),
            Command::ViewControl(control) => {
                if matches!(
                    control,
                    ViewControl::Bitness
                        | ViewControl::ToggleDisassembler
                        | ViewControl::ToggleNeOrdinalNames
                ) {
                    self.refresh_analysis();
                }
                if let Some(reason) = self.view_control_unavailable(control) {
                    return Err(Error::Unavailable(reason));
                }
                return Ok(Effect::ViewControl(control));
            }
            Command::BrowseFiles => {
                if self.is_editing() {
                    return Err(Error::EditingInProgress);
                }
                return Ok(Effect::BrowseFiles);
            }
            Command::FileNavigation(navigation) => {
                if self.is_editing() || self.document.is_dirty() {
                    return Err(Error::EditingInProgress);
                }
                return Ok(Effect::FileNavigation(navigation));
            }
            Command::SaveCopy => return Ok(Effect::SaveCopy),
            Command::Save => {
                self.require_editing()?;
                return Ok(Effect::Save);
            }
        }
        Ok(Effect::None)
    }

    /// End editing only after the platform adapter has completed a save.
    pub fn complete_save(&mut self, source: S) {
        if self.document.len() != source.len() {
            self.block = None;
        }
        if self.document.is_dirty() {
            self.annotations.rebase(&self.document);
            if self.persist_bookmarks && self.document.has_structural_edits() {
                let old_len = self.document.source().len();
                let new_len = self.document.len();
                self.bookmarks
                    .rebase(&self.document.source_provenance(), old_len, new_len);
            }
        }
        let listing = self.edited_listing();
        self.document.rebase(source);
        self.clear_navigation_history();
        self.analysis.invalidate();
        self.keep_edited_listing(listing);
        self.edit_session = None;
        self.edit_start = None;
        self.insert_mode = false;
        self.cursor = self.clamp(self.cursor.get());
    }

    /// Read the same bytes through another source; see
    /// [`Document::refresh_source`].
    pub fn refresh_source(&mut self, source: S) {
        self.document.refresh_source(source);
    }

    fn structure_changed(&mut self) {
        self.cursor = self.clamp(self.cursor.get());
        self.block = None;
        if !self.persist_bookmarks {
            self.bookmarks = Bookmarks::default();
        }
        self.search = SearchSession::default();
        self.references = ReferenceSearch::default();
        self.strings = None;
        self.analysis.history.clear();
        self.analysis.invalidate();
    }

    fn require_resize(&self) -> Result<(), Error> {
        if self.read_only {
            return Err(Error::ReadOnly);
        }
        if !self.document.source().supports_structural_edits() {
            return Err(Error::Unavailable(
                "This source supports in-place overwrites only",
            ));
        }
        if self.mode == ViewMode::Text {
            return Err(Error::Analysis(
                "Use Hex or Decode to change the file length".into(),
            ));
        }
        Ok(())
    }

    fn bookmark(&mut self, command: BookmarkCommand) -> Result<Effect, Error> {
        if self.is_editing() {
            return Err(Error::EditingInProgress);
        }
        let decode_mode =
            if self.mode == ViewMode::Code && matches!(command, BookmarkCommand::Store(_)) {
                self.refresh_analysis();
                self.decode_context().mode
            } else {
                None
            };
        if matches!(command, BookmarkCommand::Store(_)) {
            self.refresh_analysis();
        }
        let slice = self.executable().and_then(|image| image.selected_slice);
        let mut bookmarks = *self.bookmarks.view_mut(self.mode);
        let bookmark = match command {
            BookmarkCommand::Store(viewport) => {
                bookmarks.store(Bookmark {
                    offset: self.cursor,
                    viewport,
                    decode_mode,
                    show_file_offsets: self.show_file_offsets,
                    slice,
                });
                None
            }
            BookmarkCommand::Recall => bookmarks.recall(),
            BookmarkCommand::Select(slot) => bookmarks.select(slot),
            BookmarkCommand::Delete => {
                bookmarks.delete();
                None
            }
            BookmarkCommand::Clear => {
                self.bookmarks = Bookmarks::default();
                return Ok(Effect::None);
            }
        };
        let Some(bookmark) = bookmark else {
            *self.bookmarks.view_mut(self.mode) = bookmarks;
            return Ok(Effect::None);
        };
        if let Some(slice) = bookmark.slice
            && self.executable().and_then(|image| image.selected_slice) != Some(slice)
        {
            self.analysis.select_slice(&mut self.document, slice)?;
            self.clear_navigation_history();
        }
        *self.bookmarks.view_mut(self.mode) = bookmarks;
        self.cursor = if self.mode != ViewMode::Code && bookmark.offset.get() == self.document.len()
        {
            bookmark.offset
        } else {
            self.clamp(bookmark.offset.get())
        };
        self.show_file_offsets = bookmark.show_file_offsets;
        if self.mode == ViewMode::Code {
            self.analysis.interpretation.mode = bookmark.decode_mode;
            self.analysis.symbol_mode = None;
        }
        self.analysis.walk.clear();
        Ok(Effect::RestoreBookmark(bookmark.viewport))
    }

    fn set_mode(&mut self, mode: ViewMode) {
        if mode == ViewMode::Text {
            self.finish_block();
        }
        self.mode = mode;
        if mode != ViewMode::Hex {
            self.insert_mode = false;
            self.cursor = self.clamp(self.cursor.get());
        }
    }

    fn finish_block(&mut self) {
        self.set_block_mark(self.block.map(|mark| mark.finish(self.block_cursor())));
    }

    fn set_block_mark(&mut self, mark: Option<BlockMark>) {
        if self.block == mark {
            return;
        }
        self.block = mark;
        if let Some(block) = self.block_selection().filter(|block| !block.is_marking) {
            self.search
                .replace_block(block.range, self.document.generation());
        }
    }

    // An inclusive byte mark ends at the last actual byte when the view moves
    // to the position at EOF.
    fn block_cursor(&self) -> FileOffset {
        FileOffset::new(self.cursor.get().min(self.document.len().saturating_sub(1)))
    }

    fn require_block_view(&self) -> Result<(), Error> {
        if self.is_editing() || self.mode == ViewMode::Text {
            return Err(Error::Block(
                "Block marking is available in Hex and Code view",
            ));
        }
        if self.document.is_empty() {
            return Err(Error::Block("An empty file has no bytes to mark"));
        }
        Ok(())
    }

    /// Copy the logical bytes an analysis extension receives, including
    /// pending edits, together with the offset of the first byte. A module
    /// that reads the document itself receives none; see
    /// [`Self::read_for_extension`].
    pub fn extension_input(&mut self, input: Input) -> Result<(FileOffset, Vec<u8>), Error> {
        self.require_extension_context()?;
        let limit = |len: u64| {
            usize::try_from(len)
                .ok()
                .filter(|len| *len <= MAX_EXTENSION_BYTES)
                .ok_or(Error::LimitExceeded {
                    resource: "extension block",
                    limit: MAX_EXTENSION_BYTES,
                })
        };
        let (offset, len) = match input {
            Input::Block => {
                self.require_block_view()?;
                let range = self
                    .block_selection()
                    .filter(|block| !block.is_marking)
                    .ok_or(Error::Block(
                        "Finish marking a block before running this extension",
                    ))?
                    .range;
                (range.offset, limit(range.len)?)
            }
            Input::Window => {
                let offset = self.cursor();
                let remaining = self.document.len().saturating_sub(offset.get());
                if remaining == 0 {
                    return Err(Error::Analysis("No bytes remain at the cursor".into()));
                }
                (offset, limit(remaining.min(MAX_EXTENSION_BYTES as u64))?)
            }
            Input::Document => {
                if self.document.is_empty() {
                    return Err(Error::Analysis("The file is empty".into()));
                }
                (FileOffset::new(0), 0)
            }
            Input::Request => {
                return Err(Error::Analysis(
                    "This extension only works for other extensions".into(),
                ));
            }
        };
        let mut bytes = vec![0; len];
        if self.document.read_at(offset, &mut bytes)? != len {
            return Err(Error::Block("Extension input extends beyond the file"));
        }
        Ok((offset, bytes))
    }

    /// Fill `out` with logical bytes, including pending edits, for a module
    /// that reads the document itself. `revision` is the one its run started
    /// with, so one run never mixes bytes from two states of the document.
    pub fn read_for_extension(
        &mut self,
        revision: &DocumentRevision,
        offset: FileOffset,
        out: &mut [u8],
    ) -> Result<(), Error> {
        if !revision.matches(&self.document) {
            return Err(Error::Analysis(
                "The document changed after the extension started".into(),
            ));
        }
        if self.document.read_at(offset, out)? != out.len() {
            return Err(Error::Analysis(
                "The read extends beyond the end of the file".into(),
            ));
        }
        Ok(())
    }

    /// Check a command that a module attached to a view row, and return what
    /// the frontend dispatches once after the view closes. A changed document,
    /// an active operation, or a range the command cannot use is refused here,
    /// before anything moves.
    pub fn prepare_extension_command(
        &mut self,
        revision: &DocumentRevision,
        range: Option<FileRange>,
        command: RowCommand,
    ) -> Result<Vec<Command>, Error> {
        self.require_extension_context()?;
        if !revision.matches(&self.document) {
            return Err(Error::Analysis(
                "The document changed after the extension ran; run it again".into(),
            ));
        }
        if let RowCommand::Plain(plain) = command {
            return self.prepare_plain_command(range, plain.command);
        }
        let range = range.ok_or(Error::Unavailable("This row has no address"))?;
        self.check_extension_range(range)?;
        let goto = Command::GotoFileTarget(range.offset);
        Ok(match command {
            RowCommand::Plain(plain) => vec![plain.command],
            // Opening a member needs the original report and a suspended
            // parent. A sequence of ordinary cursor commands cannot do it.
            RowCommand::Member(_) => {
                return Err(Error::Unavailable(
                    "Open the image from its extension results",
                ));
            }
            RowCommand::View(mode) => vec![goto, Command::SetMode(mode)],
            RowCommand::CodeOrHex => {
                // A directory can point to code but cannot select a processor
                // for the user. Recheck the whole range in the current file.
                if self.mode() == ViewMode::Code
                    && let Some(DecodeMode::Contributed(name)) = self.decode_mode_override()
                    && let Some(arch) = self.analysis.contributed.architecture(name).cloned()
                    && let Ok(Some(section)) = self.decoder_code_range(&arch, range.offset)
                    && range.end().is_ok_and(|end| end.get() <= section.end)
                {
                    vec![goto]
                } else {
                    vec![goto, Command::SetMode(ViewMode::Hex)]
                }
            }
            RowCommand::MarkBlock => {
                self.require_block_view()?;
                vec![Command::SelectFileBlock(range)]
            }
            RowCommand::References => {
                // Start the list at the range to learn whether it can run, and
                // put the cursor and any earlier list back.
                let cursor = std::mem::replace(&mut self.cursor, range.offset);
                let earlier = self.reference_list.take();
                let started = self.start_reference_list(ReferenceScope::default(), false);
                self.reference_list = earlier;
                self.cursor = cursor;
                started?;
                vec![
                    goto,
                    Command::OpenReferenceList {
                        scope: None,
                        raw_pointers: None,
                    },
                ]
            }
        })
    }

    /// Check a command of a row that needs no range, as far as it can be known
    /// before the cursor moves.
    fn prepare_plain_command(
        &self,
        range: Option<FileRange>,
        command: Command,
    ) -> Result<Vec<Command>, Error> {
        if let Some(range) = range {
            self.check_extension_range(range)?;
        }
        match command {
            Command::ViewControl(control) => {
                if let Some(reason) = self.view_control_unavailable(control) {
                    return Err(Error::Unavailable(reason));
                }
            }
            Command::SelectWholeBlock => self.require_block_view()?,
            Command::ResizeBlock | Command::ExportBlock
                if self.block_selection().is_none_or(|block| block.is_marking) =>
            {
                return Err(Error::Unavailable("Finish marking a block first"));
            }
            Command::FileNavigation(_) if self.document.is_dirty() => {
                return Err(Error::EditingInProgress);
            }
            _ => {}
        }
        let goto = range.map(|range| Command::GotoFileTarget(range.offset));
        Ok(goto.into_iter().chain([command]).collect())
    }

    fn check_extension_range(&self, range: FileRange) -> Result<(), Error> {
        let document_len = self.document.len();
        if range.len == 0
            || range
                .offset
                .get()
                .checked_add(range.len)
                .is_none_or(|end| end > document_len)
        {
            return Err(Error::OutOfBounds {
                offset: range.offset.get(),
                length: range.len,
                document_len,
            });
        }
        Ok(())
    }

    /// Show ranges an extension reported in the views. They replace earlier
    /// marks and disappear when the document changes; user annotations are
    /// untouched and keep their colors where both apply.
    pub fn set_extension_marks(
        &mut self,
        owner: &str,
        revision: DocumentRevision,
        marks: Vec<ExtensionMark>,
    ) -> Result<(), Error> {
        if marks.is_empty() {
            return Err(Error::Unavailable("This report has no findings to mark"));
        }
        self.extension_marks = Some(self.bind_marks(owner, revision, marks)?);
        Ok(())
    }

    /// Show the current findings of the extension that follows the cursor, in
    /// place of its earlier ones. Marks of a finished run stay.
    pub fn set_followed_marks(
        &mut self,
        owner: &str,
        revision: DocumentRevision,
        marks: Vec<ExtensionMark>,
    ) -> Result<(), Error> {
        self.followed_marks = Some(self.bind_marks(owner, revision, marks)?);
        Ok(())
    }

    pub fn clear_followed_marks(&mut self) {
        self.followed_marks = None;
    }

    fn bind_marks(
        &self,
        owner: &str,
        revision: DocumentRevision,
        marks: Vec<ExtensionMark>,
    ) -> Result<ExtensionMarks, Error> {
        if !revision.matches(&self.document) {
            return Err(Error::Analysis(
                "The document changed after the extension ran; run it again".into(),
            ));
        }
        if marks.len() > MAX_EXTENSION_MARKS {
            return Err(Error::LimitExceeded {
                resource: "extension marks",
                limit: MAX_EXTENSION_MARKS,
            });
        }
        let len = self.document.len();
        if marks.iter().any(|ExtensionMark { range, .. }| {
            range.len == 0
                || range
                    .offset
                    .get()
                    .checked_add(range.len)
                    .is_none_or(|end| end > len)
        }) {
            return Err(Error::Analysis(
                "An extension mark lies outside the file".into(),
            ));
        }
        Ok(ExtensionMarks::new(owner, revision, marks))
    }

    /// Remove the marks, or only those of `owner`. Returns whether any were
    /// removed.
    pub fn clear_extension_marks(&mut self, owner: Option<&str>) -> bool {
        let matches = self
            .extension_marks
            .as_ref()
            .is_some_and(|marks| owner.is_none_or(|owner| marks.owner == owner));
        if matches {
            self.extension_marks = None;
        }
        matches
    }

    /// The extension whose marks are visible, if the document is unchanged.
    #[must_use]
    pub fn extension_marks_owner(&self) -> Option<&str> {
        self.extension_marks
            .as_ref()
            .filter(|marks| marks.revision.matches(&self.document))
            .map(|marks| marks.owner.as_str())
    }

    /// Generic result actions for `owner`. A result without findings can only
    /// remove state that the same extension created in an earlier run.
    #[must_use]
    pub fn extension_finding_actions(
        &self,
        owner: &str,
        has_findings: bool,
    ) -> ExtensionFindingActions {
        let marked = self.extension_marks_owner() == Some(owner);
        let kept = self.annotations.has_owned(owner);
        ExtensionFindingActions {
            marked,
            kept,
            can_mark: has_findings || marked,
            can_keep: has_findings || kept,
        }
    }

    /// Whether a visible extension mark covers this byte. Marks are hidden
    /// during an edit and once the document has changed.
    #[must_use]
    pub fn extension_mark(&self, offset: FileOffset) -> bool {
        self.visible_extension_marks()
            .any(|marks| marks.at(offset).is_some() || marks.colored_at(offset).is_some())
    }

    /// The extension's ID and label for the visible mark on this byte. Where
    /// marks overlap, the shortest range describes the byte most closely. A
    /// finished run comes before the extension that follows the cursor.
    #[must_use]
    pub fn extension_label(&self, offset: FileOffset) -> Option<(&str, &str)> {
        let (owner, mark) = self.closest_mark(offset)?;
        Some((owner, &mark.label))
    }

    /// The color of the shortest colored mark over this byte. A label of its
    /// own, without a color, does not hide the color of a range around it.
    #[must_use]
    pub fn extension_color(&self, offset: FileOffset) -> Option<MarkColor> {
        self.visible_extension_marks()
            .find_map(|marks| marks.colored_at(offset)?.color)
    }

    fn closest_mark(&self, offset: FileOffset) -> Option<(&str, &ExtensionMark)> {
        self.visible_extension_marks()
            .find_map(|marks| Some((marks.owner.as_str(), marks.at(offset)?)))
    }

    fn visible_extension_marks(&self) -> impl Iterator<Item = &ExtensionMarks> {
        [&self.extension_marks, &self.followed_marks]
            .into_iter()
            .flatten()
            .filter(|marks| !self.is_editing() && marks.revision.matches(&self.document))
    }

    /// Whether an analysis could start now: no edit, search or block
    /// operation is active.
    #[must_use]
    pub fn can_run_extension(&self) -> bool {
        self.require_extension_context().is_ok()
    }

    /// Capture the shared applicability state for a contributed command.
    /// The caller supplies frontend operation and dependency state, which the
    /// editor cannot own. Format recognition reads only bounded signatures.
    pub fn extension_command_context(
        &mut self,
        manifest: &AnalysisManifest,
        command: &ExtensionCommand,
        idle: bool,
        ready: bool,
    ) -> ExtensionCommandContext {
        ExtensionCommandContext {
            document: true,
            block: self
                .block_selection()
                .is_some_and(|block| !block.is_marking),
            mode: self.mode,
            format: !command.applicability.format || manifest.recognizes(&mut self.document),
            writable: !self.read_only,
            idle,
            ready,
        }
    }

    /// Why an edit that this module proposes cannot be applied in the current
    /// state. Frontends check this before they ask for consent.
    #[must_use]
    pub fn extension_edit_blocker(&self, manifest: &AnalysisManifest) -> Option<&'static str> {
        if self.read_only {
            Some("the document is open read-only")
        } else if manifest.edits == Some(EditCapability::Resize)
            && !self.document.source().supports_structural_edits()
        {
            Some("a device keeps its length")
        } else if self.mode == ViewMode::Text {
            Some("Text view cannot apply them; run the extension in Hex or Decode")
        } else {
            None
        }
    }

    /// Stage the change an extension proposed, after the user confirmed it,
    /// as one undoable command in a new edit transaction. A read-only
    /// document, an active operation, or any change to the document since
    /// the input was read rejects the edit and changes nothing.
    pub fn apply_extension_edit(&mut self, edit: &ProposedEdit) -> Result<(), Error> {
        self.require_extension_context()?;
        if self.read_only {
            return Err(Error::ReadOnly);
        }
        if self.mode == ViewMode::Text {
            return Err(Error::Unavailable(
                "Switch to Hex or Decode to apply extension edits",
            ));
        }
        edit.stage(&mut self.document)?;
        if edit.moves_bytes() {
            self.structure_changed();
        }
        self.edit_session = Some(Arc::new(()));
        self.insert_mode = false;
        Ok(())
    }

    /// Stage a reviewed change to the fields of an extension's format view
    /// or to the cells of its pixel view. Like the editor's own header
    /// fields, it may join the open edit transaction of an earlier field; it
    /// is still one undoable command, and a change to the document since the
    /// page or the grid was read rejects it.
    pub fn apply_extension_field_edit(&mut self, edit: &ProposedEdit) -> Result<(), Error> {
        if self.is_searching() || self.block_fill.is_some() || self.block_transfer.is_some() {
            return Err(Error::Analysis(
                "Finish or cancel the active operation first".into(),
            ));
        }
        if self.read_only {
            return Err(Error::ReadOnly);
        }
        if self.mode == ViewMode::Text {
            return Err(Error::Unavailable(
                "Switch to Hex or Decode to apply extension edits",
            ));
        }
        if edit.moves_bytes() || edit.length_change() != 0 {
            return Err(Error::Unavailable(
                "Format views and pixel views change bytes in place",
            ));
        }
        edit.stage(&mut self.document)?;
        self.edit_session.get_or_insert_with(|| Arc::new(()));
        self.insert_mode = false;
        Ok(())
    }

    fn require_extension_context(&self) -> Result<(), Error> {
        if self.is_editing() {
            return Err(Error::EditingInProgress);
        }
        if self.is_searching() || self.block_fill.is_some() || self.block_transfer.is_some() {
            return Err(Error::Analysis(
                "Finish or cancel the active operation first".into(),
            ));
        }
        Ok(())
    }

    fn require_editing(&self) -> Result<(), Error> {
        if self.read_only {
            return Err(Error::ReadOnly);
        }
        if !self.is_editing() {
            return Err(Error::NotEditing);
        }
        Ok(())
    }

    /// A data operand opened in Hex has the same return shortcut as Code.
    pub fn has_data_operand_return(&self) -> bool {
        self.analysis
            .history
            .back()
            .is_some_and(|location| matches!(location.kind, LocationKind::DataOperand { .. }))
    }

    /// The row to act on for a label key, and the first row of its window.
    /// Rows that lead to the same place share a key, so `slot` asks for one
    /// that reads a pointer: the row at the cursor, or else the first one.
    fn numbered_branch_row(
        &mut self,
        number: usize,
        slot: bool,
    ) -> Result<(CodeRow, FileOffset), Error> {
        if self.analysis.jump_table.label(number).is_none() {
            return Err(analysis_error(
                "branch label is outside the configured JumpTable",
            ));
        }
        let window = self
            .analysis
            .numbered_window
            .filter(|window| window.generation == self.document.generation());
        let rows = if let Some(window) = window {
            self.decode_window(window.start, window.limit, window.group_padding)?
        } else {
            self.code_rows(MAX_CODE_ROWS)?
        };
        let at_cursor = |row: &CodeRow| {
            self.cursor
                .get()
                .checked_sub(row.offset.get())
                .is_some_and(|byte| byte < row.instruction.length as u64)
        };
        let numbered = |row: &CodeRow| {
            row.branch_number == Some(number)
                || row.pointer.is_some_and(|pointer| pointer.number == number)
        };
        let reads_slot = |row: &CodeRow| {
            matches!(row.operand, Some(AddressOperand::Indirect { .. })) && numbered(row)
        };
        let row = slot
            .then(|| {
                rows.iter()
                    .position(|row| reads_slot(row) && at_cursor(row))
                    .or_else(|| rows.iter().position(reads_slot))
            })
            .flatten()
            .or_else(|| rows.iter().position(numbered))
            .ok_or_else(|| {
                let selected = rows.iter().find(|row| at_cursor(row));
                let problem = selected.and_then(|row| row.branch_problem);
                analysis_error(problem.unwrap_or("no such destination in this code window"))
            })?;
        let top = window.map_or(self.cursor, |window| window.start);
        let row = rows.into_iter().nth(row).expect("checked branch row");
        Ok((row, top))
    }

    fn open_branch_slot(&mut self, number: usize) -> Result<Effect, Error> {
        let (row, top) = self.numbered_branch_row(number, true)?;
        let (Some(AddressOperand::Indirect { slot, width }), Some(mode)) = (row.operand, row.mode)
        else {
            return Err(analysis_error(
                "the selected branch has no checked pointer slot",
            ));
        };
        let offset = self
            .analysis
            .branch_pointer_span(slot, width, mode, self.document.len())?;
        Ok(self.open_code_operand(offset, top))
    }

    fn is_function_descriptor(&self, offset: FileOffset) -> bool {
        self.executable()
            .is_some_and(|image| image.is_function_descriptor(offset))
    }

    /// The instruction set that a symbol or a branch chose for the listing.
    #[must_use]
    pub fn listing_mode(&self) -> Option<DecodeMode> {
        self.analysis.symbol_mode
    }

    /// Keep the instruction set of the listing after a [`Command::Goto`] to a
    /// place that is on the screen. The command alone forgets it, because it
    /// can lead anywhere.
    pub fn keep_listing_mode(&mut self, mode: Option<DecodeMode>) {
        if self.mode == ViewMode::Code && self.analysis.symbol_mode != mode {
            // Changed bytes are read again first, which forgets it too.
            self.refresh_analysis();
            self.analysis.symbol_mode = mode;
        }
    }

    /// The instruction set of the listing, with the state of the bytes that it
    /// belongs to.
    fn edited_listing(&self) -> Option<EditedListing> {
        Some(EditedListing {
            mode: self
                .analysis
                .symbol_mode
                .filter(|_| self.mode == ViewMode::Code)?,
            function: self.analysis.thumb_function,
            revision: self.document.revision().ok()?,
            len: self.document.len(),
        })
    }

    /// Changed bytes do not end the function that is on the screen, so its
    /// instruction set stays. Inserted and deleted bytes move the code.
    fn keep_edited_listing(&mut self, before: Option<EditedListing>) {
        if let Some(listing) = before
            && !listing.revision.matches(&self.document)
            && self.document.len() == listing.len
            && self.mode == ViewMode::Code
        {
            self.refresh_analysis();
            self.analysis.symbol_mode = Some(listing.mode);
            if let Some(function) = listing.function {
                self.analysis.anchor_thumb_symbol(function);
            }
        }
    }

    /// A function descriptor is data, so a jump to it leaves Code for Hex.
    fn leave_code_for_descriptor(&mut self, offset: FileOffset) -> bool {
        let leave = self.mode == ViewMode::Code && self.is_function_descriptor(offset);
        if leave {
            self.set_mode(ViewMode::Hex);
        }
        leave
    }

    fn open_code_operand(&mut self, offset: FileOffset, top: FileOffset) -> Effect {
        self.remember_code_location(LocationKind::DataOperand { top });
        self.analysis.reset_code_window();
        self.set_mode(ViewMode::Hex);
        self.cursor = offset;
        Effect::PositionViewport(offset)
    }

    /// Show the byte of a data address in Hex, under this address when a map
    /// has the byte at more than one.
    fn open_data_address(
        &mut self,
        address: VirtualAddress,
        top: FileOffset,
    ) -> Result<Effect, Error> {
        let offset = self.analysis.operand_offset(address, self.document.len())?;
        let effect = self.open_code_operand(offset, top);
        self.analysis.set_map_alias(address.get());
        Ok(effect)
    }

    /// Why the ARM or Thumb `LDR PC` at the cursor has no destination key:
    /// the word is no address in the file, or the loader checks reject it.
    fn literal_destination_problem(&mut self) -> Option<Error> {
        let window = self.analysis.numbered_window;
        let row = self
            .code_rows(1)
            .ok()
            .and_then(|rows| rows.into_iter().next());
        self.analysis.numbered_window = window;
        let row = row?;
        let (Some(AddressOperand::Indirect { slot, width }), Some(mode)) = (row.operand, row.mode)
        else {
            return None;
        };
        if !matches!(mode, DecodeMode::Arm | DecodeMode::Thumb) || row.pointer.is_some() {
            return None;
        }
        if let Some(problem) = row.branch_problem {
            return Some(analysis_error(problem));
        }
        self.analysis
            .follow_indirect_destination(
                &mut self.document,
                slot,
                width,
                mode,
                (&row.instruction, row.offset),
            )
            .err()
    }

    /// Press the key of an x86 branch whose destination is unknown. It opens
    /// the cell in Hex, and Backspace returns. The result is the reason.
    #[cfg(test)]
    pub(crate) fn follow_unknown_destination(&mut self, number: usize) -> String {
        let origin = (self.cursor, self.mode);
        let (row, _) = self.numbered_branch_row(number, false).unwrap();
        let (Some(AddressOperand::Indirect { slot, width }), Some(mode)) = (row.operand, row.mode)
        else {
            panic!("no branch through memory: {row:?}");
        };
        let source = (&row.instruction, row.offset);
        let problem = row.branch_problem.map_or_else(
            || {
                self.analysis
                    .follow_indirect_destination(&mut self.document, slot, width, mode, source)
                    .unwrap_err()
                    .to_string()
            },
            str::to_owned,
        );
        if !self.is_editing() {
            assert!(row.opens_address_cell());
            assert_eq!(row.branch_problem(), Some(problem.as_str()));
        }
        let length = self.document.len();
        let cell = self.analysis.branch_pointer_span(slot, width, mode, length);
        self.dispatch(Command::FollowBranch(number)).unwrap();
        assert_eq!((self.cursor, self.mode), (cell.unwrap(), ViewMode::Hex));
        self.dispatch(Command::ReturnBranch).unwrap();
        assert_eq!((self.cursor, self.mode), origin);
        problem
    }

    fn follow_branch(&mut self, number: usize) -> Result<Effect, Error> {
        let (row, top) = match self.numbered_branch_row(number, false) {
            Ok(found) => found,
            Err(error) => return Err(self.literal_destination_problem().unwrap_or(error)),
        };
        if let Some(target) = row.header_target {
            return Ok(self.open_code_operand(target, top));
        }
        let second = row.pointer.filter(|pointer| pointer.number == number);
        // The second key of an x86 row and of an extension's row is a data
        // address, which opens its bytes.
        if row.branch_number != Some(number)
            && row
                .mode
                .is_some_and(|mode| mode.is_x86() || matches!(mode, DecodeMode::Contributed(_)))
            && let Some(data) = second
        {
            if let (Some(AddressOperand::Indirect { slot, width }), Some(mode)) =
                (row.operand, row.mode)
                && mode.is_x86()
            {
                let offset =
                    self.analysis
                        .branch_pointer_span(slot, width, mode, self.document.len())?;
                return Ok(self.open_code_operand(offset, top));
            }
            return self.open_data_address(data.target.address, top);
        }
        let pointer = second.is_some();
        let row = if pointer {
            row.following_pointer()
        } else {
            row
        };
        // The first key of an ARM literal load opens the slot, like any data
        // address; its pointer key follows the destination.
        let arm_slot = !pointer && matches!(row.mode, Some(DecodeMode::Arm | DecodeMode::Thumb));
        let (offset, target_mode) = if let Some(branch) = row.branch_target() {
            match self.analysis.branch_offset(&mut self.document, branch) {
                Ok(offset) => (offset, Some(branch.mode)),
                Err(error @ Error::Io(_)) => return Err(error),
                // A load can read the address of a string or of other data,
                // which is no code to show.
                Err(error)
                    if pointer && !matches!(row.operand, Some(AddressOperand::Indirect { .. })) =>
                {
                    return self
                        .open_data_address(branch.address, top)
                        .map_err(|_| error);
                }
                Err(error) => return Err(error),
            }
        } else if let Some(AddressOperand::Indirect { slot, width }) = row.operand
            && let Some(mode) = row.mode.filter(|_| !arm_slot)
        {
            let destination = match row.branch_problem {
                Some(problem) => Err(analysis_error(problem)),
                None => self.analysis.follow_indirect_destination(
                    &mut self.document,
                    slot,
                    width,
                    mode,
                    (&row.instruction, row.offset),
                ),
            };
            match destination {
                Ok((target, offset)) => (offset, Some(target.mode)),
                Err(error @ Error::Io(_)) => return Err(error),
                Err(error) if pointer => return Err(error),
                // The file does not tell the destination of a call of an
                // import. The key opens the cell that will hold it.
                Err(error) => {
                    let length = self.document.len();
                    let cell = self.analysis.branch_pointer_span(slot, width, mode, length);
                    return Ok(self.open_code_operand(cell.map_err(|_| error)?, top));
                }
            }
        } else if let (Some(AddressOperand::Indirect { slot, width }), Some(mode), true) =
            (row.operand, row.mode, arm_slot)
        {
            // The slot key checks the whole word, as opening the slot does.
            let offset =
                self.analysis
                    .branch_pointer_span(slot, width, mode, self.document.len())?;
            return Ok(self.open_code_operand(offset, top));
        } else if let Some(operand) = row.operand {
            return self.open_data_address(operand.address(), top);
        } else {
            return Err(analysis_error("the selected row has no destination"));
        };
        if self.is_function_descriptor(offset) {
            return Ok(self.open_code_operand(offset, top));
        }
        let origin_mode = self.decode_context().mode;
        let destination_mode = self.analysis.context_at(&self.document, offset).mode;
        // A mapping symbol can select the origin's mode without establishing
        // it at a destination outside the mapped section.
        let followed_mode =
            target_mode.filter(|&mode| Some(mode) != origin_mode || Some(mode) != destination_mode);
        let interworking = row
            .mode
            .zip(target_mode)
            .is_some_and(|(source, target)| source != target);
        let ne_far = (row.instruction.x86_far_branch.is_some()
            || row
                .instruction
                .x86_cs_branch_slot
                .is_some_and(|slot| slot.far))
            && self.executable().is_some_and(|image| image.ne.is_some());
        let changes_context =
            row.dos_target.is_some() || ne_far || followed_mode.is_some() || interworking;
        let indirect = matches!(row.operand, Some(AddressOperand::Indirect { .. }));
        let arm_literal =
            indirect && matches!(target_mode, Some(DecodeMode::Arm | DecodeMode::Thumb));
        // HIEW puts the target on the first row and returns to the old rows.
        // The decoders of extensions follow it as x86 does.
        let hiew_code_branch = self.mode == ViewMode::Code
            && match row.mode {
                Some(DecodeMode::Contributed(_)) => true,
                Some(mode) => self.analysis.hiew_x86 && mode.is_x86(),
                None => false,
            };
        let position_viewport = changes_context || arm_literal || hiew_code_branch;
        let kind = if position_viewport || indirect {
            LocationKind::CodeViewportBranch(self.navigation_position().viewport)
        } else {
            LocationKind::Branch
        };
        self.remember_code_location(kind);
        if let Some(target) = row.dos_target {
            self.analysis.interpretation.dos_code_segment =
                Some((target.segment, self.document.generation()));
            self.analysis.reset_code_window();
        }
        if let Some(target_mode) = followed_mode {
            if self.analysis.interpretation.mode.is_some() {
                self.analysis.interpretation.mode = Some(target_mode);
                self.analysis.symbol_mode = None;
            } else {
                self.analysis.symbol_mode = Some(target_mode);
            }
            self.analysis.reset_code_window();
        }
        // A branch cannot enter an IT block, so its Thumb target starts
        // outside one.
        if target_mode == Some(DecodeMode::Thumb)
            && let Some(branch) = row.branch_target()
        {
            self.analysis
                .remember_thumb_it(offset, branch.address, Default::default());
        }
        if hiew_code_branch {
            self.analysis.reset_code_window();
        } else {
            self.analysis.walk.clear();
        }
        if let Some(branch) = row.branch_target() {
            self.analysis.set_map_alias(branch.address.get());
        }
        self.cursor = offset;
        Ok(if position_viewport {
            Effect::PositionViewport(offset)
        } else {
            Effect::None
        })
    }

    fn check_reference_view(&self, resume: bool, target: Option<FileOffset>) -> Result<(), Error> {
        if self.is_editing() {
            return Err(Error::Unavailable("Finish the edit transaction first"));
        }
        if resume
            && self.mode != ViewMode::Code
            && !(self.mode == ViewMode::Hex && self.reference_relocation().is_some())
        {
            return Err(Error::Unavailable(
                "Reference continuation requires Code view",
            ));
        }
        if target.is_none() && self.mode == ViewMode::Text {
            return Err(Error::Unavailable(
                "Reference search is available in Hex and Code view",
            ));
        }
        Ok(())
    }

    /// Refuse a scan with an extension's decoder that cannot run now.
    fn check_reference_decoder(&self) -> Result<(), Error> {
        match self.decode_context().mode {
            Some(DecodeMode::Contributed(name)) => match self.analysis.contributed.problem(name) {
                Some(problem) => Err(analysis_error(problem)),
                None => Ok(()),
            },
            _ => Ok(()),
        }
    }

    /// Stop the plugin whose decoder failed during a reference scan, as Code
    /// does when a row cannot be decoded.
    fn note_stopped_decoder(&mut self, error: Option<&Error>) {
        if let Some(Error::DecoderStopped { plugin, reason }) = error {
            self.analysis.contributed.stop(plugin, reason.clone());
        }
    }

    fn prepare_reference_scan(
        &self,
        resume: bool,
        target: Option<FileOffset>,
    ) -> Result<ReferenceScan, Error> {
        if resume {
            self.references
                .resume
                .as_ref()
                .filter(|scan| scan.is_current(&self.analysis, &self.document))
                .cloned()
                .ok_or(Error::Unavailable(NO_REFERENCE_SEARCH))
        } else {
            ReferenceScan::new(
                &self.analysis,
                &self.document,
                target.unwrap_or(self.cursor),
                self.references.bytewise,
                target.is_none() && self.mode == ViewMode::Code,
            )
        }
    }

    fn start_references(&mut self, resume: bool, target: Option<FileOffset>) -> Result<(), Error> {
        self.check_reference_view(resume, target)?;
        self.analysis.refresh(&mut self.document);
        self.check_reference_decoder()?;
        let mut scan = self.prepare_reference_scan(resume, target)?;
        if !resume {
            scan.qualify_thumb_target(&self.analysis, &mut self.document)?;
        }
        self.cancel_search();
        self.analysis
            .start_arm_reference_metadata(&mut self.document)?;
        // In Decode, Backspace and the JumpTable key both cycle through hits.
        // Save the Hex view separately so it can be recovered from Hex.
        self.references.origin = (target.is_none() && self.mode == ViewMode::Hex).then(|| {
            let kind = if !resume || self.reference_relocation().is_none() {
                NavigationKind::HexReference
            } else {
                NavigationKind::Analysis
            };
            NavigationPosition {
                kind,
                ..self.navigation_position()
            }
        });
        self.references.pending = Some(scan);
        Ok(())
    }

    fn remember_code_location(&mut self, kind: LocationKind) {
        self.navigation.forget_forward();
        let order = if matches!(kind, LocationKind::ReferenceHit { .. }) {
            self.navigation.next_order()
        } else {
            let mut position = NavigationPosition {
                kind: NavigationKind::Analysis,
                ..self.navigation_position()
            };
            if let LocationKind::DataOperand { top } = kind {
                position.viewport.top = top;
            }
            self.navigation.remember(position)
        };
        self.analysis.remember(Location {
            offset: self.cursor,
            interpretation: self.analysis.interpretation,
            map_view: self.analysis.map_view,
            show_file_offsets: self.show_file_offsets,
            symbol_mode: self.analysis.symbol_mode,
            generation: self.document.generation(),
            order,
            kind,
        });
    }

    /// Update the adapter's logical viewport at the current cursor. It will be
    /// captured with the origin of a jump or search.
    pub fn set_navigation_viewport(&mut self, viewport: BookmarkViewport) {
        self.navigation
            .set_viewport(self.mode, self.cursor, viewport);
    }

    /// Remember the first rendered row of a newly displayed Decode reference hit.
    pub fn set_reference_viewport_top(&mut self, top: FileOffset) {
        if self.mode == ViewMode::Code
            && let Some(location) = self.analysis.history.back_mut()
            && location.offset == self.cursor
            && let LocationKind::ReferenceHit { top: saved, .. } = &mut location.kind
        {
            *saved = Some(top.min(self.cursor));
        }
    }

    /// Capture the ordering position of an adapter's local return target.
    #[must_use]
    pub fn navigation_order(&self) -> u64 {
        self.navigation.order()
    }

    /// Begin a navigation history at the current position. Use after applying
    /// an initial position or selecting a different executable image.
    pub fn clear_navigation_history(&mut self) {
        self.navigation.clear();
        self.analysis.history.clear();
    }

    /// Return through a newer core navigation before restoring local state.
    /// Reference hits owned by the local target are covered through the given order.
    pub fn return_navigation_after(
        &mut self,
        order: u64,
        local_references_through: u64,
    ) -> Result<Option<Effect>, Error> {
        let reference_context = self.analysis.reference_context();
        let effect = self.navigate_back(false, order, local_references_through);
        self.analysis
            .note_reference_context_change(reference_context);
        let effect = effect?;
        if effect.is_some()
            && let Some(recording) = &mut self.recording
        {
            recording.accept(Command::ReturnNavigation);
        }
        Ok(effect)
    }

    fn navigation_position(&self) -> NavigationPosition {
        let generation = self.document.generation();
        let viewport = self
            .navigation
            .viewport
            .filter(|&(mode, offset, _)| mode == self.mode && offset == self.cursor)
            .map_or(
                BookmarkViewport {
                    top: self.cursor,
                    column: 0,
                },
                |(_, _, viewport)| viewport,
            );
        NavigationPosition {
            offset: self.cursor,
            mode: self.mode,
            viewport,
            map_view: self.analysis.map_view,
            interpretation: self.analysis.interpretation,
            symbol_mode: self
                .analysis
                .symbol_mode
                .filter(|_| self.analysis.is_current(&self.document)),
            generation,
            kind: NavigationKind::Position,
        }
    }

    fn remember_navigation(&mut self, origin: NavigationPosition) {
        if origin.offset != self.cursor
            || origin.mode != self.mode
            || origin.symbol_mode != self.analysis.symbol_mode
            || origin.map_view != self.analysis.map_view
        {
            self.remember_navigation_origin(origin);
        }
    }

    fn remember_navigation_origin(&mut self, origin: NavigationPosition) {
        if !self.is_editing()
            && origin.generation != u64::MAX
            && origin.generation == self.document.generation()
        {
            self.navigation.remember(origin);
        }
    }

    fn return_navigation(&mut self) -> Result<Effect, Error> {
        Ok(self.navigate_back(true, 0, 0)?.unwrap_or(Effect::None))
    }

    fn navigate_back(
        &mut self,
        wrap: bool,
        order: u64,
        local_references_through: u64,
    ) -> Result<Option<Effect>, Error> {
        if self.is_editing() {
            return Err(Error::EditingInProgress);
        }
        let left = self.forward_step();
        let generation = self.document.generation();
        let current = |saved| generation != u64::MAX && saved == generation;
        let position = self.navigation.next_return(wrap, |saved, origin| {
            saved > order
                && current(origin.generation)
                && (self.mode != ViewMode::Code || origin.kind != NavigationKind::HexReference)
        });
        if self.mode == ViewMode::Code
            && let Some(index) = self.analysis.history.iter().rposition(|location| {
                matches!(location.kind, LocationKind::ReferenceHit { .. })
                    && location.order > order.max(local_references_through)
                    && current(location.generation)
                    && location.interpretation.slice == self.analysis.interpretation.slice
            })
            && position.is_none_or(|(saved, _)| self.analysis.history[index].order > saved)
        {
            return self.return_to_code_location(index, left).map(Some);
        }
        let Some((saved, origin)) = position else {
            return Ok(None);
        };
        self.restore_position(origin);
        self.navigation.visited(saved);
        self.remember_left(left);
        Ok(Some(Effect::RestoreNavigation(origin.viewport)))
    }

    /// The current place, for the way forward.
    fn forward_step(&self) -> ForwardStep {
        ForwardStep {
            position: self.navigation_position(),
            show_file_offsets: self.show_file_offsets,
            returned_from: self.navigation.returned_from(),
            code: None,
        }
    }

    /// A return to the same place, as the first one after a search, is no step.
    fn remember_left(&mut self, left: ForwardStep) {
        if left.code.is_some() || !left.position.same_location(self.navigation_position()) {
            self.navigation.left(left);
        }
    }

    fn return_to_code_location(
        &mut self,
        index: usize,
        mut left: ForwardStep,
    ) -> Result<Effect, Error> {
        left.code = self
            .analysis
            .history
            .get(index)
            .map(|&location| (index, location));
        let effect = self.restore_code_location(index)?;
        self.remember_left(left);
        Ok(effect)
    }

    fn go_forward(&mut self) -> Result<Effect, Error> {
        const NONE: Error = Error::Unavailable("There is no place to go forward to");
        if self.is_editing() {
            return Err(Error::EditingInProgress);
        }
        let step = self.navigation.next_forward().ok_or(NONE)?;
        let generation = self.document.generation();
        if generation == u64::MAX || step.position.generation != generation {
            self.navigation.forget_forward();
            return Err(NONE);
        }
        if let Some((index, location)) = step.code {
            // The return moved a reference hit to the front and took a branch away.
            let history = &mut self.analysis.history;
            if history
                .front()
                .is_some_and(|front| front.order == location.order)
            {
                history.pop_front();
            }
            history.insert(index.min(history.len()), location);
            self.show_file_offsets = step.show_file_offsets;
        }
        self.restore_position(step.position);
        self.navigation.went_forward();
        Ok(Effect::RestoreNavigation(step.position.viewport))
    }

    fn restore_position(&mut self, origin: NavigationPosition) {
        if self.analysis.interpretation == origin.interpretation {
            self.analysis.reset_code_window();
        } else {
            self.analysis.interpretation = origin.interpretation;
            self.analysis.invalidate();
        }
        // The banks of the origin decide its addresses.
        self.analysis.map_view = origin.map_view;
        self.refresh_analysis();
        self.analysis.symbol_mode = origin.symbol_mode;
        self.set_mode(origin.mode);
        self.cursor = origin.offset;
        self.set_navigation_viewport(origin.viewport);
    }

    fn return_code(&mut self) -> Result<Effect, Error> {
        let generation = self.document.generation();
        // The configured branch key may still return to a physical origin.
        // A reference hit describes decoded bytes from a specific revision.
        self.analysis.history.retain(|location| {
            !matches!(location.kind, LocationKind::ReferenceHit { .. })
                || (generation != u64::MAX && location.generation == generation)
        });
        let left = self.forward_step();
        self.return_to_code_location(self.analysis.history.len().saturating_sub(1), left)
    }

    fn restore_code_location(&mut self, index: usize) -> Result<Effect, Error> {
        let location = self
            .analysis
            .history
            .get(index)
            .copied()
            .ok_or_else(|| Error::Analysis("branch-return history is empty".into()))?;
        if location.offset.get() >= self.document.len() {
            return Err(Error::Analysis(
                "saved branch position is outside the document".into(),
            ));
        }
        self.analysis.interpretation = location.interpretation;
        self.show_file_offsets = location.show_file_offsets;
        self.analysis.invalidate();
        self.analysis.map_view = location.map_view;
        self.refresh_analysis();
        if location.generation == self.document.generation()
            && self.analysis.is_current(&self.document)
        {
            self.analysis.symbol_mode = location.symbol_mode;
            if let LocationKind::ReferenceHit {
                thumb_it: Some((address, state)),
                ..
            } = location.kind
            {
                self.analysis
                    .remember_thumb_it(location.offset, address, state);
            }
        }
        self.analysis.history.remove(index);
        self.cursor = location.offset;
        if let LocationKind::DataOperand { top } = location.kind {
            self.set_mode(ViewMode::Code);
            return Ok(Effect::PositionViewport(top));
        }
        if let LocationKind::CodeViewportBranch(viewport) = location.kind {
            self.set_mode(ViewMode::Code);
            self.set_navigation_viewport(viewport);
            return Ok(Effect::RestoreNavigation(viewport));
        }
        if let LocationKind::ReferenceHit { top, .. } = location.kind {
            // HIEW cycles through reference hits, starting with the most recent hit.
            self.analysis.history.push_front(location);
            if let Some(top) = top {
                return Ok(Effect::PositionViewport(top));
            }
        }
        Ok(Effect::None)
    }

    fn move_code(&mut self, count: i32) -> Result<(), Error> {
        if count.unsigned_abs() as usize > MAX_CODE_ROWS {
            return Err(Error::LimitExceeded {
                resource: "code navigation steps",
                limit: MAX_CODE_ROWS,
            });
        }
        self.refresh_analysis();
        let window = self.analysis.numbered_window.filter(|window| {
            window.generation == self.document.generation() && window.group_padding
        });
        let mut scroll = None;
        if count != 0
            && let Some(viewport) = window
            && let Some((start, end)) = viewport.selected_row
            && start <= self.cursor
            && self.cursor.get() < end
        {
            if count == -1 {
                if let Some(previous) = viewport.previous_row {
                    self.analysis.walk.clear();
                    self.cursor = previous;
                    return Ok(());
                }
                // The selected byte may be inside the row. Commit the new
                // position only after the preceding row was read successfully.
                scroll = Some((start, viewport.limit));
            } else {
                self.cursor = start;
            }
        }
        // The row after the one with the cursor, not after the bytes from it.
        if count > 0
            && let Some((start, _)) = self.fixed_row(self.cursor)?
        {
            self.cursor = start;
        }
        let file_view = !self.is_editing();
        for _ in 0..count.unsigned_abs() {
            let origin = scroll.map_or(self.cursor, |(start, _)| start);
            if count > 0 {
                let rows = self.analysis.rows(
                    &mut self.document,
                    self.cursor,
                    1,
                    window.is_some(),
                    file_view,
                    None,
                )?;
                let Some(row) = rows.first() else {
                    break;
                };
                let next = row
                    .offset
                    .get()
                    .checked_add(row.instruction.length as u64)
                    .ok_or_else(|| analysis_error("code navigation overflow"))?;
                if next >= self.document.len() {
                    break;
                }
                let next = FileOffset::new(next);
                self.analysis.remember_step(row.offset, next);
                self.cursor = next;
            } else if self
                .analysis
                .walk
                .back()
                .is_some_and(|(_, to)| *to == origin)
            {
                if let Some((previous, _)) = self.analysis.walk.pop_back() {
                    self.cursor = previous;
                }
            } else if let Some((top, height)) = scroll
                && file_view
                && self.analysis.hiew_x86
                && self.decode_context().mode.is_some_and(DecodeMode::is_x86)
            {
                self.cursor = self
                    .previous_x86_rows(top, height, 1)?
                    .pop_front()
                    .unwrap_or(top);
                self.analysis.walk.clear();
            } else if let Some(DecodeMode::Contributed(name)) = self.decode_context().mode {
                self.analysis.walk.clear();
                self.cursor = self.previous_contributed_row(origin, name)?;
            } else {
                // Without a rendered HIEW x86 row or a known step, retain
                // explicit byte/alignment movement.
                self.analysis.walk.clear();
                let mode = self.decode_context().mode;
                let mut step = mode.map_or(1, |mode| self.analysis.step_alignment(mode)) as u64;
                // A byte inside an AArch64 word steps back to its start.
                if mode == Some(DecodeMode::Aarch64)
                    && let Ok((address, _)) = self.analysis.address_at(origin)
                {
                    let place = address.get() - self.analysis.code_origin(address);
                    if !place.is_multiple_of(step) {
                        step = place % step;
                    }
                }
                self.cursor = FileOffset::new(origin.get().saturating_sub(step));
            }
        }
        Ok(())
    }

    fn clamp(&self, offset: u64) -> FileOffset {
        let length = self.document.len();
        let last = if self.insert_mode {
            length
        } else {
            length.saturating_sub(1)
        };
        FileOffset::new(offset.min(last))
    }
}
