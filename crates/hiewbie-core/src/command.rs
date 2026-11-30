use std::{fmt, sync::Arc};

use crate::analysis::{Analysis, CodeWindow, Location, LocationKind, analysis_error};
use crate::assembly::{self, AssemblyError};
use crate::block::{
    BlockBoundary, BlockMark, BlockPattern, BlockPlacement, BlockSelection, BlockTransfer,
};
use crate::bookmark::{
    BOOKMARK_SLOTS, Bookmark, BookmarkCommand, BookmarkMark, BookmarkViewport, Bookmarks,
};
use crate::calculator::{self, CalculationError};
use crate::extensions::{MAX_EXTENSION_BYTES, Operation};
use crate::formats::{
    BinaryFormat, DosAddress, Endian, Executable, FileRange, NeAddress, StructureRef,
    VirtualAddress,
};
use crate::instructions::{AddressOperand, DecodeMode};
use crate::navigation::{NavigationHistory, NavigationPosition};
use crate::references::{ReferenceScan, ReferenceSearch};
use crate::search::SearchSession;
use crate::strings::{StringProgress, StringRequest, StringScan, StringScope};
use crate::symbols::{SymbolTable, SymbolTarget};
use crate::{
    ByteSource, DisplayBase, DisplayBaseRequest, Document, Error, FileOffset, JumpTable,
    SearchProgress, SearchRepeat, SearchRequest,
};
use crate::{
    CodeRow, DecodeContext, MAX_CODE_ROWS, parse_dos_address, parse_goto, parse_virtual_address,
};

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
mod block_import;
mod block_transfer;
mod cursor_offsets;
mod integer_edit;
mod pe_checksum;

use block_fill::BlockFill;
use block_transfer::PendingTransfer;

pub use assembly_patch::{AssemblyPadding, AssemblyPatch, AssemblySpan};
pub use block_import::BlockImportPlan;
pub use cursor_offsets::{CursorOffsetMenu, CursorOffsetTarget};
pub use integer_edit::{IntegerEditor, IntegerTarget, IntegerWidth};
pub use pe_checksum::{PeChecksumProgress, PeChecksumProposal, PeChecksumRun};

/// Stable semantic commands shared by interactive and headless adapters.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Command {
    BeginEdit,
    DiscardEdit,
    WriteByte(u8),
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
    RestorePreviousByte,
    Undo,
    Redo,
    ToggleBlock,
    ClearBlock,
    SelectWholeBlock,
    ResizeBlock,
    GotoBlockBoundary(BlockBoundary),
    FillBlock(BlockPattern),
    ExportBlock,
    OpenBlockImport,
    ExportScreen,
    ReviewPatches,
    PreviewPeChecksum,
    ExportPatch,
    OpenCalculator,
    OpenIntegerEdit(IntegerEditor),
    WriteInteger {
        target: IntegerTarget,
        value: u64,
    },
    OpenAssembly,
    NopInstruction,
    OpenStrings,
    OpenExtensions,
    RunExtension(Operation),
    GotoString(usize),
    FindStringReferences(usize),
    Bookmark(BookmarkCommand),
    Move(i64),
    Goto(FileOffset),
    GotoHexEof,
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
    GotoSymbol(usize),
    GotoSymbolRecord(usize),
    GotoStructure(StructureRef),
    GotoStructureRecord(StructureRef),
    SelectSlice(usize),
    SetDecodeMode(Option<DecodeMode>),
    SetEndian(Option<Endian>),
    SetRawBase(VirtualAddress),
    OpenDisplayBase,
    SetDisplayBase(DisplayBaseRequest),
    ToggleFileOffsets,
    SetRaw(bool),
    FollowBranch(usize),
    ReturnBranch,
    ReturnNavigation,
    FindReferences,
    NextReference,
    ToggleReferenceAlignment,
    MoveCode(i32),
    ResyncCode,
    SetMode(ViewMode),
    CycleMode,
    BrowseFiles,
    FileNavigation(FileNavigation),
    Save,
    SaveCopy,
}

/// View-mode actions for documents retained by a frontend session.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum FileNavigation {
    History,
    NextRecent,
    Arguments,
    PreviousArgument,
    NextArgument,
}

impl Command {
    /// Persistent command identity, independent of a frontend's physical keys.
    #[must_use]
    pub const fn id(&self) -> &'static str {
        match self {
            Self::BeginEdit => "edit.begin",
            Self::DiscardEdit => "edit.discard",
            Self::WriteByte(_) => "edit.write-byte",
            Self::ToggleInsert => "edit.toggle-insert",
            Self::InsertFill { .. } => "edit.insert-fill",
            Self::DeleteBytes(_) => "edit.delete-bytes",
            Self::Truncate => "edit.truncate",
            Self::DeleteBlock => "block.delete",
            Self::TransferBlock {
                transfer: BlockTransfer::Copy,
                ..
            } => "block.copy",
            Self::TransferBlock {
                transfer: BlockTransfer::Move,
                ..
            } => "block.move",
            Self::RestoreByte => "edit.restore-byte",
            Self::RestorePreviousByte => "edit.restore-previous-byte",
            Self::Undo => "edit.undo",
            Self::Redo => "edit.redo",
            Self::ToggleBlock => "block.toggle",
            Self::ClearBlock => "block.clear",
            Self::SelectWholeBlock => "block.select-all",
            Self::ResizeBlock => "block.resize",
            Self::GotoBlockBoundary(_) => "block.goto-boundary",
            Self::FillBlock(_) => "block.fill",
            Self::ExportBlock => "block.export",
            Self::OpenBlockImport => "block.import",
            Self::ExportScreen => "view.export-screen",
            Self::ReviewPatches => "patch.review",
            Self::PreviewPeChecksum => "repair.pe-checksum",
            Self::ExportPatch => "patch.export",
            Self::OpenCalculator => "tools.calculator",
            Self::OpenIntegerEdit(_) => "edit.open-integer",
            Self::WriteInteger { .. } => "edit.write-integer",
            Self::OpenAssembly => "edit.open-assembly",
            Self::NopInstruction => "edit.nop-instruction",
            Self::OpenExtensions => "extensions.open",
            Self::RunExtension(_) => "extensions.run",
            Self::OpenStrings => "tools.strings",
            Self::GotoString(_) => "navigate.string",
            Self::FindStringReferences(_) => "analysis.string-references",
            Self::Bookmark(BookmarkCommand::Store(_)) => "bookmark.store",
            Self::Bookmark(BookmarkCommand::Recall) => "bookmark.recall",
            Self::Bookmark(BookmarkCommand::Select(_)) => "bookmark.select",
            Self::Bookmark(BookmarkCommand::Delete) => "bookmark.delete",
            Self::Bookmark(BookmarkCommand::Clear) => "bookmark.clear",
            Self::Move(_) => "navigate.move",
            Self::Goto(_) => "navigate.goto",
            Self::GotoHexEof => "navigate.hex-eof",
            Self::GotoVirtual(_) => "navigate.virtual",
            Self::GotoDotted(_) => "navigate.dotted",
            Self::GotoPeSectionOffset(_) => "navigate.pe-section-offset",
            Self::GotoDos(_) => "navigate.dos",
            Self::GotoEntry => "navigate.entry",
            Self::GotoRegion(_) => "navigate.region",
            Self::GotoFileTarget(_) => "navigate.file-target",
            Self::OpenCursorOffsets(CursorOffsetMenu::Table) => "navigate.offset-table",
            Self::OpenCursorOffsets(CursorOffsetMenu::Absolute) => "navigate.offset-absolute",
            Self::OpenCursorOffsets(CursorOffsetMenu::Relative) => "navigate.offset-relative",
            Self::FollowCursorOffset { .. } => "navigate.follow-offset",
            Self::GotoLastSearchHit => "navigate.last-search-hit",
            Self::GotoSymbol(_) => "navigate.symbol",
            Self::GotoSymbolRecord(_) => "navigate.symbol-record",
            Self::GotoStructure(_) => "navigate.structure-target",
            Self::GotoStructureRecord(_) => "navigate.structure-record",
            Self::SelectSlice(_) => "analysis.select-slice",
            Self::SetDecodeMode(_) => "analysis.set-architecture",
            Self::SetEndian(_) => "analysis.set-endian",
            Self::SetRawBase(_) => "analysis.set-raw-base",
            Self::OpenDisplayBase => "view.open-display-base",
            Self::SetDisplayBase(_) => "view.set-display-base",
            Self::ToggleFileOffsets => "view.toggle-file-offsets",
            Self::SetRaw(_) => "analysis.set-raw",
            Self::FollowBranch(_) => "navigate.follow-branch",
            Self::ReturnBranch => "navigate.return-branch",
            Self::ReturnNavigation => "navigate.return",
            Self::FindReferences => "analysis.find-references",
            Self::NextReference => "analysis.next-reference",
            Self::ToggleReferenceAlignment => "analysis.toggle-reference-alignment",
            Self::MoveCode(_) => "navigate.code",
            Self::ResyncCode => "analysis.resynchronize",
            Self::SetMode(_) => "view.set-mode",
            Self::CycleMode => "view.cycle-mode",
            Self::BrowseFiles => "file.browse",
            Self::FileNavigation(FileNavigation::History) => "file.history",
            Self::FileNavigation(FileNavigation::NextRecent) => "file.next-recent",
            Self::FileNavigation(FileNavigation::Arguments) => "file.arguments",
            Self::FileNavigation(FileNavigation::PreviousArgument) => "file.previous-argument",
            Self::FileNavigation(FileNavigation::NextArgument) => "file.next-argument",
            Self::Save => "file.save",
            Self::SaveCopy => "file.save-copy",
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct CommandInfo {
    pub id: &'static str,
    pub description: &'static str,
}

/// Stable implemented command registry.
pub const COMMANDS: &[CommandInfo] = &[
    CommandInfo {
        id: "extensions.open",
        description: "Open the portable extension catalog",
    },
    CommandInfo {
        id: "extensions.run",
        description: "Run a validated portable extension operation",
    },
    CommandInfo {
        id: "navigate.symbol",
        description: "Follow a file-backed symbol definition or import pointer slot",
    },
    CommandInfo {
        id: "navigate.symbol-record",
        description: "Follow the backing metadata record for a symbol",
    },
    CommandInfo {
        id: "edit.begin",
        description: "Begin a pending byte edit transaction",
    },
    CommandInfo {
        id: "edit.discard",
        description: "Discard pending edits and leave edit mode",
    },
    CommandInfo {
        id: "edit.write-byte",
        description: "Write a byte using the current input mode and advance",
    },
    CommandInfo {
        id: "edit.toggle-insert",
        description: "Switch between overwrite and insertion in Hex edit or block placement",
    },
    CommandInfo {
        id: "edit.insert-fill",
        description: "Stage a run of bytes at the cursor",
    },
    CommandInfo {
        id: "edit.delete-bytes",
        description: "Stage deletion of a checked byte range at the cursor",
    },
    CommandInfo {
        id: "edit.truncate",
        description: "Stage a new file length equal to the cursor",
    },
    CommandInfo {
        id: "block.delete",
        description: "Stage deletion of the fixed block and enter edit mode",
    },
    CommandInfo {
        id: "block.copy",
        description: "Copy the fixed block to the cursor using explicit placement",
    },
    CommandInfo {
        id: "block.move",
        description: "Move the fixed block to the cursor using explicit placement",
    },
    CommandInfo {
        id: "edit.open-assembly",
        description: "Open the assembler at the current Code edit address",
    },
    CommandInfo {
        id: "edit.nop-instruction",
        description: "Replace the current instruction with architecture-appropriate NOPs",
    },
    CommandInfo {
        id: "edit.open-integer",
        description: "Read the selected numeric field and open its editor",
    },
    CommandInfo {
        id: "edit.write-integer",
        description: "Overwrite a checked fixed-width integer as one edit",
    },
    CommandInfo {
        id: "edit.restore-byte",
        description: "Restore the source byte under the cursor without moving",
    },
    CommandInfo {
        id: "edit.restore-previous-byte",
        description: "Restore the previous source byte and move back to it",
    },
    CommandInfo {
        id: "edit.undo",
        description: "Undo one pending byte edit",
    },
    CommandInfo {
        id: "edit.redo",
        description: "Redo one pending byte edit",
    },
    CommandInfo {
        id: "block.toggle",
        description: "Start, finish, or clear a block mark at the file cursor",
    },
    CommandInfo {
        id: "block.clear",
        description: "Clear the current block mark",
    },
    CommandInfo {
        id: "block.select-all",
        description: "Mark the entire nonempty file",
    },
    CommandInfo {
        id: "block.resize",
        description: "Set the active endpoint of the current block to the cursor",
    },
    CommandInfo {
        id: "block.goto-boundary",
        description: "Go to the first or last selected byte",
    },
    CommandInfo {
        id: "block.fill",
        description: "Check and stage a repeated pattern over the completed block",
    },
    CommandInfo {
        id: "block.export",
        description: "Request platform export of the fixed file range",
    },
    CommandInfo {
        id: "block.import",
        description: "Request a file range to import at the current position",
    },
    CommandInfo {
        id: "tools.strings",
        description: "Open bounded string collection in the current document",
    },
    CommandInfo {
        id: "navigate.string",
        description: "Go to a result on the current string page",
    },
    CommandInfo {
        id: "analysis.string-references",
        description: "Find references to the address of a current string result",
    },
    CommandInfo {
        id: "view.export-screen",
        description: "Request a snapshot of the rendered view",
    },
    CommandInfo {
        id: "repair.pe-checksum",
        description: "Preview a PE image checksum update",
    },
    CommandInfo {
        id: "patch.review",
        description: "Review original and current ranges of pending document changes",
    },
    CommandInfo {
        id: "patch.export",
        description: "Request a reproducible patch export without saving the source",
    },
    CommandInfo {
        id: "tools.calculator",
        description: "Open the read-only 64-bit calculator: wrapping/checked arithmetic and :le/:be value reads",
    },
    CommandInfo {
        id: "bookmark.store",
        description: "Store the current view position",
    },
    CommandInfo {
        id: "bookmark.recall",
        description: "Restore the active bookmark in the current view",
    },
    CommandInfo {
        id: "bookmark.select",
        description: "Select and restore a numbered bookmark in the current view",
    },
    CommandInfo {
        id: "bookmark.delete",
        description: "Delete the active bookmark from the current view",
    },
    CommandInfo {
        id: "bookmark.clear",
        description: "Clear bookmarks in all views of the current document",
    },
    CommandInfo {
        id: "navigate.move",
        description: "Move by a signed byte count, clamped to the document",
    },
    CommandInfo {
        id: "navigate.goto",
        description: "Move to a raw file offset, clamped to the document",
    },
    CommandInfo {
        id: "navigate.hex-eof",
        description: "Select the position immediately after the last Hex byte",
    },
    CommandInfo {
        id: "navigate.dotted",
        description: "Follow a dotted virtual address or PE RVA",
    },
    CommandInfo {
        id: "navigate.pe-section-offset",
        description: "Follow an offset within the current PE section",
    },
    CommandInfo {
        id: "navigate.dos",
        description: "Go to file-backed bytes at a DOS load-relative segment:offset",
    },
    CommandInfo {
        id: "navigate.virtual",
        description: "Translate an absolute virtual address to file bytes",
    },
    CommandInfo {
        id: "navigate.entry",
        description: "Go to the selected image's file-backed entry point",
    },
    CommandInfo {
        id: "navigate.region",
        description: "Go to a selected file-backed section or segment",
    },
    CommandInfo {
        id: "navigate.offset-table",
        description: "Browse checked pointer values near the cursor",
    },
    CommandInfo {
        id: "navigate.offset-absolute",
        description: "Choose an offset value and destination view",
    },
    CommandInfo {
        id: "navigate.offset-relative",
        description: "Choose an unsigned displacement to add to the cursor",
    },
    CommandInfo {
        id: "navigate.follow-offset",
        description: "Read and follow a value through the shared navigation history",
    },
    CommandInfo {
        id: "navigate.file-target",
        description: "Visit a checked file offset and keep the view origin",
    },
    CommandInfo {
        id: "navigate.last-search-hit",
        description: "Go to the last recorded byte search match",
    },
    CommandInfo {
        id: "navigate.structure-target",
        description: "Follow a checked metadata target in the current image generation",
    },
    CommandInfo {
        id: "navigate.structure-record",
        description: "Go to the exact backing bytes of a metadata record",
    },
    CommandInfo {
        id: "analysis.select-slice",
        description: "Select a universal Mach-O image independently of host CPU",
    },
    CommandInfo {
        id: "analysis.set-architecture",
        description: "Select an instruction architecture or restore automatic inference",
    },
    CommandInfo {
        id: "analysis.set-endian",
        description: "Override instruction byte order or restore the declared order",
    },
    CommandInfo {
        id: "view.open-display-base",
        description: "Open the presentation base prompt in Hex or Code view",
    },
    CommandInfo {
        id: "view.toggle-file-offsets",
        description: "Toggle between virtual addresses and file offsets",
    },
    CommandInfo {
        id: "view.set-display-base",
        description: "Apply a signed presentation base or anchor the current address at a target",
    },
    CommandInfo {
        id: "analysis.set-raw-base",
        description: "Select raw interpretation with an explicit virtual base",
    },
    CommandInfo {
        id: "analysis.set-raw",
        description: "Select raw interpretation or restore executable detection",
    },
    CommandInfo {
        id: "analysis.find-references",
        description: "Find the first x86 reference to the cursor address",
    },
    CommandInfo {
        id: "analysis.next-reference",
        description: "Continue the current x86 reference search",
    },
    CommandInfo {
        id: "analysis.toggle-reference-alignment",
        description: "Toggle between instruction and byte alignment for reference searches",
    },
    CommandInfo {
        id: "navigate.follow-branch",
        description: "Follow a numbered direct destination from freshly decoded bytes",
    },
    CommandInfo {
        id: "navigate.return-branch",
        description: "Restore the position before a branch or cycle through reference hits",
    },
    CommandInfo {
        id: "navigate.return",
        description: "Return from the latest available view navigation",
    },
    CommandInfo {
        id: "navigate.code",
        description: "Advance decoded instructions or retrace visited boundaries",
    },
    CommandInfo {
        id: "analysis.resynchronize",
        description: "Restart decoding at the current file offset",
    },
    CommandInfo {
        id: "view.set-mode",
        description: "Select the Hex, Text, or Code view",
    },
    CommandInfo {
        id: "view.cycle-mode",
        description: "Cycle through Text, Hex, and Code views",
    },
    CommandInfo {
        id: "file.browse",
        description: "Open the file selection dialog from view mode",
    },
    CommandInfo {
        id: "file.history",
        description: "List visited files and their last positions",
    },
    CommandInfo {
        id: "file.next-recent",
        description: "Cycle to the next visited file",
    },
    CommandInfo {
        id: "file.arguments",
        description: "List files provided on the command line",
    },
    CommandInfo {
        id: "file.previous-argument",
        description: "Open the previous command-line file",
    },
    CommandInfo {
        id: "file.next-argument",
        description: "Open the next command-line file",
    },
    CommandInfo {
        id: "file.save",
        description: "Request persistence of the active edit transaction",
    },
    CommandInfo {
        id: "file.save-copy",
        description: "Request a new file containing the current logical bytes",
    },
];

/// Platform work requested by a command. The core never writes files itself.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Effect {
    None,
    RestoreBookmark(BookmarkViewport),
    RestoreNavigation(BookmarkViewport),
    PositionViewport(FileOffset),
    BrowseFiles,
    FileNavigation(FileNavigation),
    Save,
    SaveCopy,
    ExportBlock(FileRange),
    OpenBlockImport,
    OpenCursorOffsets(CursorOffsetMenu),
    ExportScreen,
    ReviewPatches,
    PreviewPeChecksum,
    ExportPatch,
    OpenCalculator,
    OpenAssembly,
    OpenIntegerEdit {
        kind: IntegerEditor,
        target: IntegerTarget,
        value: u64,
    },
    OpenStrings,
    OpenExtensions,
    OpenDisplayBase,
}

/// Shared view, cursor, and edit-state semantics around a document.
#[derive(Debug)]
pub struct Editor<S: ByteSource> {
    document: Document<S>,
    cursor: FileOffset,
    mode: ViewMode,
    edit_session: Option<Arc<()>>,
    insert_mode: bool,
    read_only: bool,
    analysis: Analysis,
    search: SearchSession,
    strings: Option<(StringScope, StringScan)>,
    references: ReferenceSearch,
    block: Option<BlockMark>,
    block_fill: Option<BlockFill>,
    block_transfer: Option<PendingTransfer>,
    bookmarks: Bookmarks,
    navigation: NavigationHistory,
    display_base: DisplayBase,
    show_file_offsets: bool,
}

impl<S: ByteSource> Editor<S> {
    #[must_use]
    pub fn new(document: Document<S>, read_only: bool) -> Self {
        Self {
            document,
            cursor: FileOffset::new(0),
            mode: ViewMode::Hex,
            edit_session: None,
            insert_mode: false,
            read_only,
            analysis: Analysis::default(),
            search: SearchSession::default(),
            strings: None,
            references: ReferenceSearch::default(),
            block: None,
            block_fill: None,
            block_transfer: None,
            bookmarks: Bookmarks::default(),
            navigation: NavigationHistory::default(),
            display_base: DisplayBase::default(),
            show_file_offsets: false,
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
    }

    #[must_use]
    pub const fn jump_table(&self) -> JumpTable {
        self.analysis.jump_table
    }

    pub fn document_mut(&mut self) -> &mut Document<S> {
        &mut self.document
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
        self.analysis.refresh(&mut self.document);
    }

    pub fn start_compressed_section(
        &mut self,
        reference: crate::formats::compressed::CompressedSectionRef,
    ) -> Result<crate::formats::compressed::DecodeSection, crate::formats::FormatError> {
        self.refresh_analysis();
        let image = self
            .executable()
            .ok_or(crate::formats::FormatError::Unsupported(
                "compressed ELF sections without a selected image",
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
                "stale compressed ELF section selection",
            ));
        }
        job.step(&mut self.document)
    }

    /// Read bounded symbol tables only when requested, independently of Code.
    pub fn refresh_symbols(&mut self) {
        self.analysis.refresh_symbols(&mut self.document);
    }

    #[must_use]
    pub fn symbols(&self) -> Option<&SymbolTable> {
        self.analysis
            .symbols
            .as_ref()
            .filter(|_| self.analysis.is_current(self.document.generation()))
    }

    #[must_use]
    pub fn symbol_problem(&self) -> Option<&str> {
        self.analysis
            .symbol_problem
            .as_deref()
            .filter(|_| self.analysis.is_current(self.document.generation()))
    }

    #[must_use]
    pub fn executable(&self) -> Option<&Executable> {
        self.analysis
            .executable
            .as_ref()
            .filter(|_| self.analysis.is_current(self.document.generation()))
    }

    #[must_use]
    pub fn analysis_problem(&self) -> Option<&str> {
        self.analysis
            .problem
            .as_deref()
            .filter(|_| self.analysis.is_current(self.document.generation()))
    }

    /// Explicit architecture selection. An absent value uses automatic inference.
    #[must_use]
    pub const fn decode_mode_override(&self) -> Option<DecodeMode> {
        self.analysis.interpretation.mode
    }

    /// Call `refresh_analysis` first when asking for inferred metadata directly.
    #[must_use]
    pub fn decode_context(&self) -> DecodeContext {
        self.analysis.context_at(self.document.generation())
    }

    #[must_use]
    pub const fn display_base(&self) -> DisplayBase {
        self.display_base
    }

    /// Whether the viewer is presenting file offsets for the interpreted image.
    #[must_use]
    pub fn shows_file_offsets(&self) -> bool {
        self.show_file_offsets && self.executable().is_some()
    }

    /// Return the underlying coordinate and whether the active viewport uses
    /// mapped addressing. Call `refresh_analysis` before rendering parsed data.
    #[must_use]
    pub fn view_address(&self, offset: FileOffset) -> (u64, bool) {
        if self.is_editing() || self.mode == ViewMode::Text || self.shows_file_offsets() {
            return (offset.get(), false);
        }
        if let Some(image) = self.executable().filter(|image| {
            self.mode == ViewMode::Code
                || matches!(image.format, BinaryFormat::Pe32 | BinaryFormat::Pe64)
        }) {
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

    fn refresh_flat_assembly(&mut self) -> Result<(), Error> {
        self.refresh_analysis();
        if let Some(image) = self
            .executable()
            .filter(|image| image.dos.is_some() || image.ne.is_some())
        {
            let family = if image.ne.is_some() { "NE" } else { "DOS" };
            return Err(analysis_error(format!(
                "{family} segment-relative assembly is unavailable; use Hex byte editing or explicit raw addressing",
            )));
        }
        Ok(())
    }

    /// Assemble at the current checked mapped or raw address without creating an edit.
    /// Executable symbol tables are consulted on demand for names in the source.
    pub fn assemble_at_cursor(&mut self, source: &str) -> Result<Vec<Vec<u8>>, Error> {
        self.assemble_at_offset(source, self.cursor, false)
    }

    fn assemble_at_offset(
        &mut self,
        source: &str,
        offset: FileOffset,
        block_pattern: bool,
    ) -> Result<Vec<Vec<u8>>, Error> {
        self.refresh_flat_assembly()?;
        let context = self.decode_context();
        let mode = if block_pattern {
            self.block_assembly_mode()
        } else {
            context.mode
        }
        .ok_or(Error::Assembly(AssemblyError::UnsupportedProfile))?;
        let (address, mapped) = self.analysis.address_at(offset)?;
        if !mapped || (offset.get() >= self.document.len() && !(block_pattern && context.raw)) {
            return Err(analysis_error(
                "Current offset has no file-backed instruction address",
            ));
        }
        // Object sections can share a virtual range while owning distinct file bytes.
        if self.analysis.executable.is_some()
            && self.analysis.operand_offset(address, self.document.len())? != offset
        {
            return Err(analysis_error(
                "Instruction address does not map back to the current offset",
            ));
        }
        assembly::assemble(source, mode, context.endian, address, |name| {
            self.resolve_assembly_symbol(name)
        })
        .map_err(Error::Assembly)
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
                SymbolTarget::Virtual(address) | SymbolTarget::ImportSlot(address) => address,
                SymbolTarget::File(offset) => {
                    let (address, true) = self.analysis.address_at(offset).ok()? else {
                        continue;
                    };
                    if self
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

    /// Decode the displayed window, including compact x86 padding rows, and
    /// bind its branch labels and instruction boundaries to subsequent keys.
    pub fn code_viewport(
        &mut self,
        start: FileOffset,
        limit: usize,
    ) -> Result<Vec<CodeRow>, Error> {
        self.decode_window(start, limit, true)
    }

    fn decode_window(
        &mut self,
        start: FileOffset,
        limit: usize,
        group_padding: bool,
    ) -> Result<Vec<CodeRow>, Error> {
        let file_view = !self.is_editing();
        let rows =
            self.analysis
                .rows(&mut self.document, start, limit, group_padding, file_view)?;
        let selected_row = rows.iter().find_map(|row| {
            let end = row.offset.get() + row.instruction.length as u64;
            (row.offset <= self.cursor && self.cursor.get() < end).then_some((row.offset, end))
        });
        self.analysis.numbered_window = Some(CodeWindow {
            start,
            limit,
            group_padding,
            generation: self.document.generation(),
            selected_row,
        });
        Ok(rows)
    }

    /// Evaluate with wrapping arithmetic and the same mapped or raw address used for Code rows.
    /// Value tags default to little endian; `:le` and `:be` select an explicit read order.
    pub fn calculate(&mut self, expression: &str) -> Result<u64, CalculationError> {
        let local = self.calculator_local(expression);
        calculator::evaluate(expression, &mut self.document, self.cursor, local)
    }

    /// Evaluate with checked signed arithmetic and the same endian-aware cursor tags.
    pub fn calculate_checked(&mut self, expression: &str) -> Result<u64, CalculationError> {
        let local = self.calculator_local(expression);
        calculator::evaluate_checked(expression, &mut self.document, self.cursor, local)
    }

    fn calculator_local(&mut self, expression: &str) -> Option<u64> {
        // Only @o needs executable metadata. Plain arithmetic and file-byte
        // reads work independently of the current interpretation.
        if expression.contains("@o") && expression.len() <= calculator::MAX_EXPRESSION_BYTES {
            self.refresh_analysis();
            self.analysis
                .address_at(self.cursor)
                .ok()
                .map(|(address, _)| address.get())
        } else {
            None
        }
    }

    /// All adapters share raw, dotted, and segmented navigation.
    pub fn goto_expression(&mut self, expression: &str) -> Result<Effect, Error> {
        if let Some(relative) = expression.trim().strip_prefix("..") {
            self.dispatch(Command::GotoPeSectionOffset(crate::offset::parse_number(
                relative,
            )?))?;
        } else if expression.trim().starts_with('.') {
            let mut address = parse_virtual_address(expression)?;
            self.refresh_analysis();
            if let Some(image) = self.executable().filter(|image| image.ne.is_some())
                && let Ok(offset) = u16::try_from(address.get())
            {
                let current = image
                    .file_to_va(self.cursor)
                    .ok()
                    .and_then(NeAddress::from_packed)
                    .ok_or_else(|| analysis_error("Current offset has no NE segment"))?;
                address = NeAddress { offset, ..current }.packed();
            }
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
            } else {
                self.dispatch(Command::GotoDos(address))?;
            }
        } else {
            let offset = parse_goto(expression, self.cursor, self.document.len())?;
            self.dispatch(Command::GotoFileTarget(offset))?;
        }
        self.reset_search_origin();
        Ok(Effect::None)
    }

    #[must_use]
    pub fn last_search_hit(&self) -> Option<FileOffset> {
        self.search.last_hit(self.document.generation())
    }

    pub fn start_search(&mut self, request: SearchRequest) {
        self.references.cancel();
        self.navigation.search_origin = Some(self.navigation_position());
        self.search
            .start(request, self.cursor, self.document.generation());
    }

    pub fn repeat_search(&mut self) -> SearchRepeat {
        self.references.cancel();
        let repeat =
            self.search
                .repeat(self.cursor, self.document.generation(), self.document.len());
        if repeat == SearchRepeat::Started {
            self.navigation.search_origin = Some(self.navigation_position());
        }
        repeat
    }

    pub fn reset_search_origin(&mut self) {
        self.search.reset(self.cursor, self.document.generation());
    }

    pub fn cancel_search(&mut self) {
        self.navigation.search_origin = None;
        self.search.cancel();
        self.references.cancel();
    }

    #[must_use]
    pub fn is_searching(&self) -> bool {
        self.search.is_pending() || self.is_searching_references()
    }

    #[must_use]
    pub fn is_searching_references(&self) -> bool {
        self.references.pending.is_some() || self.references.ready.is_some()
    }

    /// Scan position for the progress title, including the last completed scan.
    pub fn reference_scan_position(&self) -> Option<FileOffset> {
        self.references
            .pending
            .or(self.references.ready.as_ref().map(|(scan, ..)| *scan))
            .or(self.references.resume)
            .map(|scan| self.clamp(scan.position().get()))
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
        if let Some((_, progress, _)) = &self.references.ready {
            return Ok(Some(*progress));
        }
        if let Some(mut scan) = self.references.pending.take() {
            self.refresh_analysis();
            if !scan.is_current(&self.analysis, self.document.generation()) {
                self.references.cancel();
                return Err(analysis_error(
                    "document or decode profile changed during reference search",
                ));
            }
            let progress = scan
                .step(&self.analysis, &mut self.document, budget)
                .inspect_err(|_| self.references.cancel())?;
            match progress {
                SearchProgress::Pending { .. } => self.references.pending = Some(scan),
                SearchProgress::Found(_) | SearchProgress::NotFound => {
                    let revision = self
                        .document
                        .revision()
                        .inspect_err(|_| self.references.cancel())?;
                    self.references.ready = Some((scan, progress, revision));
                }
            }
            return Ok(Some(progress));
        }
        self.search
            .scan(&mut self.document, budget)
            .inspect_err(|_| {
                self.navigation.search_origin = None;
            })
    }

    /// Publish the completed scan on its unchanged document and interpretation.
    pub fn accept_search_result(&mut self) -> Result<Option<SearchProgress>, Error> {
        if let Some((scan, progress, revision)) = self.references.ready.take() {
            let origin = self.references.origin.take();
            if !revision.matches(&self.document)
                || !scan.is_current(&self.analysis, self.document.generation())
            {
                return Err(analysis_error(
                    "document or decode profile changed during reference search",
                ));
            }
            self.references.resume = Some(scan);
            if let SearchProgress::Found(offset) = progress {
                self.set_mode(ViewMode::Code);
                self.analysis.walk.clear();
                self.cursor = offset;
                if let Some(origin) = origin {
                    self.remember_navigation(origin);
                }
                self.remember_code_location(LocationKind::ReferenceHit);
            }
            return Ok(Some(progress));
        }
        let progress = self.search.accept(&self.document);
        if !matches!(progress, Ok(None)) {
            let origin = self.navigation.search_origin.take();
            if let Ok(Some(SearchProgress::Found(offset))) = progress {
                self.dispatch(Command::Goto(offset))?;
                if let Some(origin) = origin {
                    self.remember_navigation(origin);
                }
            }
        }
        progress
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
        let origin = matches!(
            command,
            Command::GotoVirtual(_)
                | Command::GotoDotted(_)
                | Command::GotoPeSectionOffset(_)
                | Command::GotoDos(_)
                | Command::GotoEntry
                | Command::GotoRegion(_)
                | Command::GotoFileTarget(_)
                | Command::FollowCursorOffset { .. }
                | Command::GotoLastSearchHit
                | Command::GotoSymbol(_)
                | Command::GotoSymbolRecord(_)
                | Command::GotoStructure(_)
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
            Command::OpenAssembly => {
                self.assembly_site()?;
                return Ok(Effect::OpenAssembly);
            }
            Command::NopInstruction => {
                if self.block_selection().is_some() {
                    return Err(Error::Block("NOP applies only without a marked block"));
                }
                let patch = self.preview_assembly_patch(
                    "nop",
                    0,
                    AssemblySpan::CurrentInstruction,
                    AssemblyPadding::Nop,
                )?;
                self.apply_assembly_patch(&patch)?;
            }
            Command::WriteByte(byte) => {
                self.require_editing()?;
                if self.insert_mode {
                    self.document.insert_fill(self.cursor, 1, byte)?;
                    self.structure_changed();
                } else {
                    self.document.overwrite(self.cursor, &[byte])?;
                }
                let next = self.cursor.get().saturating_add(1);
                self.cursor = if self.mode == ViewMode::Hex {
                    FileOffset::new(next.min(self.document.len()))
                } else {
                    self.clamp(next)
                };
            }
            Command::ToggleInsert => {
                self.require_resize()?;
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
                self.document.restore_byte(self.cursor)?;
            }
            Command::RestorePreviousByte => {
                self.require_editing()?;
                if let Some(previous) = self.cursor.get().checked_sub(1) {
                    let offset = FileOffset::new(previous);
                    self.document.restore_byte(offset)?;
                    self.cursor = offset;
                }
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
                self.block = match self.block {
                    None => Some(BlockMark::Tracking(self.block_cursor())),
                    Some(mark @ BlockMark::Tracking(_)) => Some(mark.finish(self.block_cursor())),
                    Some(BlockMark::Fixed { .. }) => None,
                };
            }
            Command::ClearBlock => self.block = None,
            Command::SelectWholeBlock => {
                self.require_block_view()?;
                self.block = Some(BlockMark::Fixed {
                    anchor: FileOffset::new(0),
                    edge: FileOffset::new(self.document.len() - 1),
                });
            }
            Command::ResizeBlock => {
                self.require_block_view()?;
                let block = self
                    .block
                    .ok_or(Error::Block("Mark a block with * first"))?;
                self.block = Some(block.resize(self.block_cursor()));
            }
            Command::GotoBlockBoundary(boundary) => {
                self.require_block_view()?;
                let range = self
                    .block_selection()
                    .ok_or(Error::Block("Mark a block with * first"))?
                    .range;
                let offset = match boundary {
                    BlockBoundary::First => range.offset,
                    BlockBoundary::Last => FileOffset::new(range.offset.get() + range.len - 1),
                };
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
            Command::PreviewPeChecksum => return Ok(Effect::PreviewPeChecksum),
            Command::ExportPatch => return Ok(Effect::ExportPatch),
            Command::FillBlock(pattern) => self.start_block_fill(pattern)?,
            Command::ExportBlock => {
                self.require_block_view()?;
                let block = self
                    .block_selection()
                    .filter(|selection| !selection.is_marking)
                    .ok_or(Error::Block(
                        "Finish marking a block with * before exporting",
                    ))?;
                return Ok(Effect::ExportBlock(block.range));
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
            Command::GotoHexEof => {
                if self.mode != ViewMode::Hex {
                    return Err(analysis_error(
                        "End-of-file cursor is available in Hex mode",
                    ));
                }
                self.analysis.symbol_mode = None;
                self.analysis.walk.clear();
                self.cursor = FileOffset::new(self.document.len());
            }
            Command::GotoVirtual(address) => {
                self.refresh_analysis();
                let offset = self.analysis.virtual_offset(address, self.document.len())?;
                return self.dispatch(Command::Goto(offset));
            }
            Command::GotoDotted(value) => {
                self.refresh_analysis();
                let offset = self.analysis.dotted_offset(value, self.document.len())?;
                return self.dispatch(Command::Goto(offset));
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
                if self.executable().and_then(|image| image.dos).is_none() {
                    return Err(analysis_error(
                        "DOS segment:offset requires an interpreted DOS MZ image",
                    ));
                }
                return self.apply_command(Command::GotoVirtual(address.linear()));
            }
            Command::GotoEntry => {
                self.refresh_analysis();
                let offset = self.analysis.entry_offset(self.document.len())?;
                self.analysis.symbol_mode = None;
                self.analysis.walk.clear();
                self.cursor = offset;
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
                return self.dispatch(Command::Goto(offset));
            }
            Command::SelectSlice(index) => {
                self.cursor = self.analysis.select_slice(&mut self.document, index)?;
                self.navigation.clear();
            }
            Command::GotoStructure(selection) | Command::GotoStructureRecord(selection) => {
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
                    .records
                    .get(selection.index)
                    .ok_or_else(|| analysis_error("no such structure record"))?;
                let range = if matches!(command, Command::GotoStructureRecord(_)) {
                    record.record
                } else {
                    record.target.ok_or_else(|| analysis_error(
                        "this structure has no file-backed target; inspect its metadata record instead",
                    ))?
                };
                if range.len == 0
                    || range.end().map_err(analysis_error)?.get() > self.document.len()
                {
                    return Err(analysis_error(
                        "structure span has no backing bytes in the document",
                    ));
                }
                self.analysis.symbol_mode = None;
                self.analysis.walk.clear();
                self.cursor = range.offset;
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
                let offset = if matches!(command, Command::GotoSymbolRecord(_)) {
                    symbol.record.offset
                } else {
                    if target == SymbolTarget::Unavailable {
                        return Err(analysis_error(
                            "this symbol has no file-backed target; inspect its metadata record instead",
                        ));
                    }
                    target
                        .file_offset(
                            self.executable().ok_or_else(|| {
                                analysis_error("executable mapping is unavailable")
                            })?,
                        )
                        .map_err(analysis_error)?
                };
                if offset.get() >= self.document.len() {
                    return Err(analysis_error("symbol position is outside the document"));
                }
                self.analysis.symbol_mode = if matches!(command, Command::GotoSymbol(_)) {
                    match target {
                        SymbolTarget::Arm(_) => Some(DecodeMode::Arm),
                        SymbolTarget::Thumb(_) => Some(DecodeMode::Thumb),
                        _ => None,
                    }
                } else {
                    None
                };
                self.analysis.walk.clear();
                self.cursor = offset;
            }
            Command::SetDecodeMode(mode) => {
                self.analysis.interpretation.mode = mode;
                self.analysis.symbol_mode = None;
                self.analysis.reset_code_window();
            }
            Command::SetEndian(endian) => {
                self.analysis.interpretation.endian = endian;
                self.analysis.reset_code_window();
            }
            Command::OpenDisplayBase | Command::SetDisplayBase(_)
                if self.is_editing() || self.mode == ViewMode::Text =>
            {
                return Err(analysis_error("Base is available in Hex and Code view"));
            }
            Command::OpenDisplayBase => return Ok(Effect::OpenDisplayBase),
            Command::SetDisplayBase(request) => {
                let current = if matches!(request, DisplayBaseRequest::CurrentAt(_)) {
                    self.refresh_analysis();
                    self.view_address(self.cursor).0
                } else {
                    0
                };
                self.display_base = request.resolve(current);
            }
            Command::ToggleFileOffsets => {
                if self.is_editing() || self.mode == ViewMode::Text {
                    return Err(analysis_error(
                        "Address display can change in Hex and Code view",
                    ));
                }
                self.refresh_analysis();
                if self.executable().is_some() {
                    self.show_file_offsets = !self.show_file_offsets;
                }
            }
            Command::SetRawBase(base) => {
                self.analysis.interpretation.base = Some(base);
                self.analysis.interpretation.raw = true;
                self.analysis.invalidate();
            }
            Command::SetRaw(raw) => {
                self.analysis.interpretation.raw = raw;
                if !raw {
                    self.analysis.interpretation.base = None;
                }
                self.analysis.invalidate();
            }
            Command::FollowBranch(number) => return self.follow_branch(number),
            Command::ReturnBranch => return self.return_code(),
            Command::ReturnNavigation => return self.return_navigation(),
            Command::FindReferences => self.start_references(false, None)?,
            Command::NextReference => self.start_references(true, None)?,
            Command::ToggleReferenceAlignment
                if !self.is_editing() && self.mode == ViewMode::Code =>
            {
                self.references.bytewise = !self.references.bytewise;
                self.references.cancel();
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
            Command::SetMode(mode) => self.set_mode(mode),
            Command::CycleMode => self.set_mode(match self.mode {
                ViewMode::Text => ViewMode::Hex,
                ViewMode::Hex => ViewMode::Code,
                ViewMode::Code => ViewMode::Text,
            }),
            Command::BrowseFiles => {
                if self.is_editing() {
                    return Err(Error::EditingInProgress);
                }
                return Ok(Effect::BrowseFiles);
            }
            Command::FileNavigation(navigation) => {
                if self.is_editing() {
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
        self.document.rebase(source);
        self.navigation.clear();
        self.analysis.invalidate();
        self.edit_session = None;
        self.insert_mode = false;
        self.cursor = self.clamp(self.cursor.get());
    }

    fn structure_changed(&mut self) {
        self.cursor = self.clamp(self.cursor.get());
        self.block = None;
        self.bookmarks = Bookmarks::default();
        self.search = SearchSession::default();
        self.references = ReferenceSearch::default();
        self.strings = None;
        self.analysis.interpretation.slice = None;
        self.analysis.history.clear();
        self.analysis.invalidate();
    }

    fn require_resize(&self) -> Result<(), Error> {
        if self.read_only {
            return Err(Error::ReadOnly);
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
        let bookmarks = self.bookmarks.view_mut(self.mode);
        let bookmark = match command {
            BookmarkCommand::Store(viewport) => {
                bookmarks.store(Bookmark {
                    offset: self.cursor,
                    viewport,
                    decode_mode,
                    show_file_offsets: self.show_file_offsets,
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
                None
            }
        };
        let Some(bookmark) = bookmark else {
            return Ok(Effect::None);
        };
        self.cursor = if self.mode == ViewMode::Hex && bookmark.offset.get() == self.document.len()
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
        self.block = self.block.map(|mark| mark.finish(self.block_cursor()));
    }

    // An inclusive byte mark still ends at the last actual byte when the Hex
    // caret moves to EOF.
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

    fn follow_branch(&mut self, number: usize) -> Result<Effect, Error> {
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
        let row = rows
            .iter()
            .find(|row| row.branch_number == Some(number))
            .ok_or_else(|| Error::Analysis("no such destination in this code window".into()))?;
        let (offset, target_mode) = if let Some(branch) = row.instruction.direct_branch {
            let offset = self
                .analysis
                .branch_offset(branch.address, self.document.len())?;
            (offset, Some(branch.mode))
        } else if let Some(AddressOperand::Indirect { slot, width }) = row.operand
            && !self.analysis.has_macho_loader_pointers()
        {
            let (_, offset) =
                self.analysis
                    .indirect_destination(&mut self.document, slot, width)?;
            (offset, self.decode_context().mode)
        } else if let Some(operand) = row.operand {
            let offset = self
                .analysis
                .operand_offset(operand.address(), self.document.len())?;
            self.remember_code_location(LocationKind::DataOperand {
                top: window.map_or(self.cursor, |window| window.start),
            });
            self.analysis.reset_code_window();
            self.set_mode(ViewMode::Hex);
            self.cursor = offset;
            return Ok(Effect::PositionViewport(offset));
        } else {
            return Err(analysis_error("the selected row has no destination"));
        };
        self.remember_code_location(LocationKind::Branch);
        if let Some(target_mode) = target_mode
            && self.decode_context().mode != Some(target_mode)
        {
            self.analysis.interpretation.mode = Some(target_mode);
            self.analysis.symbol_mode = None;
        }
        self.analysis.walk.clear();
        self.cursor = offset;
        Ok(Effect::None)
    }

    fn start_references(&mut self, resume: bool, target: Option<FileOffset>) -> Result<(), Error> {
        if self.is_editing()
            || (target.is_none() && self.mode == ViewMode::Text)
            || (resume && self.mode != ViewMode::Code)
        {
            return Err(analysis_error(
                "reference search is available in Hex and Code view",
            ));
        }
        self.refresh_analysis();
        let generation = self.document.generation();
        let scan = if resume {
            self.references
                .resume
                .filter(|scan| scan.is_current(&self.analysis, generation))
                .ok_or_else(|| analysis_error("no current reference search; use F6 first"))?
        } else {
            ReferenceScan::new(
                &self.analysis,
                target.unwrap_or(self.cursor),
                self.document.len(),
                generation,
                self.references.bytewise,
            )?
        };
        self.search.cancel();
        self.navigation.search_origin = None;
        self.references.cancel();
        // In Decode, Backspace and the JumpTable key both cycle through hits.
        // Save the Hex view separately so it can be recovered from Hex.
        self.references.origin = (target.is_none() && self.mode == ViewMode::Hex).then(|| {
            let mut origin = self.navigation_position();
            origin.hex_reference = true;
            origin
        });
        self.references.pending = Some(scan);
        Ok(())
    }

    fn remember_code_location(&mut self, kind: LocationKind) {
        let order = self.navigation.next_order();
        self.analysis.remember(Location {
            offset: self.cursor,
            interpretation: self.analysis.interpretation,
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
        self.navigation.viewport = Some((self.mode, self.cursor, viewport));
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
            interpretation: self.analysis.interpretation,
            show_file_offsets: self.show_file_offsets,
            symbol_mode: self
                .analysis
                .symbol_mode
                .filter(|_| self.analysis.is_current(generation)),
            generation,
            hex_reference: false,
        }
    }

    fn remember_navigation(&mut self, origin: NavigationPosition) {
        if !self.is_editing()
            && origin.generation != u64::MAX
            && origin.generation == self.document.generation()
            && (origin.offset != self.cursor
                || origin.mode != self.mode
                || origin.symbol_mode != self.analysis.symbol_mode)
        {
            self.navigation.remember(origin);
        }
    }

    fn return_navigation(&mut self) -> Result<Effect, Error> {
        if self.is_editing() {
            return Err(Error::EditingInProgress);
        }
        let generation = self.document.generation();
        let current = |saved| generation != u64::MAX && saved == generation;
        while self
            .navigation
            .returns
            .back()
            .is_some_and(|(_, origin)| !current(origin.generation))
        {
            self.navigation.returns.pop_back();
        }
        let index = self.navigation.returns.iter().rposition(|(_, origin)| {
            current(origin.generation) && (self.mode != ViewMode::Code || !origin.hex_reference)
        });
        let jump_order = index.map(|index| self.navigation.returns[index].0);
        if let Some(location) = self.analysis.history.back()
            && (self.mode == ViewMode::Code
                || (self.mode == ViewMode::Hex && self.has_data_operand_return()))
            // Branch origins remain usable as physical coordinates. Reference
            // hits describe decoded bytes and expire when those bytes change.
            && (current(location.generation) || !matches!(location.kind, LocationKind::ReferenceHit))
            && location.interpretation.slice == self.analysis.interpretation.slice
            && jump_order.is_none_or(|order| location.order > order)
        {
            return self.return_code();
        }
        let Some((_, origin)) = index.and_then(|index| self.navigation.returns.remove(index))
        else {
            return Ok(Effect::None);
        };
        if self.analysis.interpretation == origin.interpretation {
            self.analysis.reset_code_window();
        } else {
            self.analysis.interpretation = origin.interpretation;
            self.analysis.invalidate();
        }
        self.refresh_analysis();
        self.analysis.symbol_mode = origin.symbol_mode;
        self.show_file_offsets = origin.show_file_offsets;
        self.set_mode(origin.mode);
        self.cursor = origin.offset;
        self.set_navigation_viewport(origin.viewport);
        Ok(Effect::RestoreNavigation(origin.viewport))
    }

    fn return_code(&mut self) -> Result<Effect, Error> {
        let generation = self.document.generation();
        // The configured branch key may still return to a physical origin.
        // A reference hit describes decoded bytes from a specific revision.
        self.analysis.history.retain(|location| {
            !matches!(location.kind, LocationKind::ReferenceHit)
                || (generation != u64::MAX && location.generation == generation)
        });
        let location = self
            .analysis
            .history
            .back()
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
        self.refresh_analysis();
        if location.generation == self.document.generation()
            && self.analysis.is_current(self.document.generation())
        {
            self.analysis.symbol_mode = location.symbol_mode;
        }
        self.analysis.history.pop_back();
        self.cursor = location.offset;
        if let LocationKind::DataOperand { top } = location.kind {
            self.set_mode(ViewMode::Code);
            return Ok(Effect::PositionViewport(top));
        }
        if matches!(location.kind, LocationKind::ReferenceHit) {
            // HIEW cycles through reference hits, starting with the most recent hit.
            self.analysis.history.push_front(location);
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
        if count != 0
            && let Some((start, end)) = window.and_then(|value| value.selected_row)
            && start <= self.cursor
            && self.cursor.get() < end
        {
            self.cursor = start;
        }
        let file_view = !self.is_editing();
        for _ in 0..count.unsigned_abs() {
            if count > 0 {
                let rows = self.analysis.rows(
                    &mut self.document,
                    self.cursor,
                    1,
                    window.is_some(),
                    file_view,
                )?;
                let Some(row) = rows.first() else {
                    break;
                };
                let next = self
                    .cursor
                    .get()
                    .checked_add(row.instruction.length as u64)
                    .ok_or_else(|| analysis_error("code navigation overflow"))?;
                if next >= self.document.len() {
                    break;
                }
                let next = FileOffset::new(next);
                self.analysis.remember_step(self.cursor, next);
                self.cursor = next;
            } else if self
                .analysis
                .walk
                .back()
                .is_some_and(|(_, to)| *to == self.cursor)
            {
                if let Some((previous, _)) = self.analysis.walk.pop_back() {
                    self.cursor = previous;
                }
            } else {
                // Reverse x86 decoding is ambiguous without an observed boundary.
                // Preserve explicit byte/alignment movement instead of inventing
                // an instruction start; forward traversal records exact starts.
                self.analysis.walk.clear();
                let step = self
                    .decode_context()
                    .mode
                    .map_or(1, |mode| mode.alignment()) as u64;
                self.cursor = FileOffset::new(self.cursor.get().saturating_sub(step));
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
