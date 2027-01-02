mod annotations;
pub(crate) mod blocks;
mod crypt;
mod extension_requests;
mod extensions;
pub(crate) mod hem;
mod open_alerts;
mod text_patch;

use std::collections::BTreeMap;
use std::sync::Arc;

use hiewbie_core::codepage::{
    cp437_case_map, cp866_case_map, encode_cp437, encode_pc_glyph, pc_glyph,
};
use hiewbie_core::encoding;
use hiewbie_core::extensions::{Catalog, Decision, Entry};
use hiewbie_core::formats::compressed::{DecodeSection, DecodedSection, LogicalOffset};
use hiewbie_core::formats::{
    DecodeLinearRange, DecodedLinearRange, Endian, FileRange, HeaderFieldValue, LinearRangeBacking,
    LinearRangeOrigin, StructureKind,
};
use hiewbie_core::hex_text::{
    CLIPBOARD_BLOCK_LIMIT, HEX_TEXT_LIMIT, format_hex_text, has_control_data, parse_hex_text,
    text_control_byte,
};
use hiewbie_core::instructions::{AddressOperand, DecodeMode};
use hiewbie_core::listing::{
    ByteWindow, CodeRows, RowSettings, TextKind, TextPart, append_cpu_note, display_address,
    incoming_label, read_names,
};
use hiewbie_core::raw_detection::RawDetection;
use hiewbie_core::screen::{MAX_SCREEN_BYTES, encode_body};
use hiewbie_core::strings::{
    HiewStringType, StringEncoding, StringPolicy, StringProgress, StringRequest, StringScope,
};
use hiewbie_core::{
    AssemblyPadding, AssemblyPatch, AssemblySpan, BRANCH_LABELS, BlockPlacement, BlockTransfer,
    BookmarkCommand, BookmarkMark, BookmarkViewport, ByteSource, CodeRow, Command, CommandScript,
    CursorOffsetTarget, Document, DocumentRevision, Editor, Effect, EncodedCharacter, FileOffset,
    HexSearchPattern, InstructionRelocations, InstructionSearchStep, IntegerTarget, IntegerWidth,
    LiteralReplacement, MAX_EDIT_BYTES, MAX_READ_BYTES, PatchEncoder, PatchPlan, PatchProgress,
    PatchStage, PeChecksumProgress, PeChecksumProposal, PeChecksumRun, PlaybackStart,
    ReferenceDomain, ReferenceList, ReferenceListProgress, ReferenceScope, ScriptPlayback,
    ScriptStep, SearchCase, SearchDirection, SearchProgress, SearchRepeat, SearchRequest,
    SearchStream, TextEntry, Utf16Alignment, ViewMode, printable_text, resolve_command, summary,
};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use crate::command_catalog::{Support, support};
use crate::text::{LineFeed, TextEncoding, TextOptions};
use annotations::{AnnotationFrame, AnnotationTransfer};
use blocks::{BlockImportFrame, BlockImportReview, FillProgress};
use crypt::{CryptControl, CryptDraft, CryptFrame, CryptPanel};
use extensions::{
    ExtensionCommandFrame, ExtensionDataFrame, ExtensionEntryFrame, ExtensionResults,
    ExtensionResultsFrame, ExtensionRun, ExtensionRunFrame, KeptScreen, LoadedPlugin,
    ResidentExtension, ResidentExtensionFrame, ScreenEvent, ScreenFrame, ScreenPanel,
};
use hem::{HemFrame, HemRun};
use hiewbie_core::annotations::sidecar::{NamesFile, TextProfile};
use hiewbie_core::transform::TransformSource;
use hiewbie_plugin::ViewSize;
use open_alerts::{OpenAlertFrame, OpenAlerts};
use text_patch::{TextPatch, TextPatchFrame};

#[derive(Deserialize)]
#[serde(tag = "action", rename_all = "snake_case")]
pub(crate) enum Request {
    Named {
        id: String,
        #[serde(default)]
        arguments: Map<String, Value>,
    },
    FollowInstructionRelocation {
        index: usize,
    },
    CloseInstructionRelocations,
    TextCharacterOpen {
        ticket: u32,
    },
    TextCharacterApply {
        ticket: u32,
        input: char,
    },
    TextCharacterCancel {
        ticket: u32,
    },
    TextPatchPrepare {
        ticket: u32,
        offset: String,
        length: String,
        input: String,
    },
    TextPatchStep {
        ticket: u32,
    },
    TextPatchApply {
        ticket: u32,
    },
    TextPatchCancel {
        ticket: u32,
    },
    AnnotationHide,
    AnnotationBookmarks {
        enabled: bool,
    },
    CryptOpen {
        ticket: u32,
        kind: String,
        draft: Option<CryptDraft>,
    },
    CryptRun {
        ticket: u32,
        draft: CryptDraft,
        offset: String,
        length: String,
    },
    CryptLoad {
        ticket: u32,
        input: String,
    },
    CryptStore {
        ticket: u32,
        draft: CryptDraft,
    },
    CryptSaveSettings {
        ticket: u32,
        draft: CryptDraft,
    },
    CryptClear {
        ticket: u32,
        program: bool,
    },
    CryptControl {
        ticket: u32,
        command: CryptControl,
        source: String,
    },
    CryptStep {
        ticket: u32,
    },
    CryptApply {
        ticket: u32,
    },
    CryptCancel {
        #[serde(default)]
        close: bool,
    },
    BlockFillStep,
    BlockFillCancel,
    BlockImportReview {
        ticket: u32,
        size: u64,
        offset: String,
        length: String,
        insertion: bool,
    },
    BlockImportCancel,
    Resize {
        columns: u16,
        rows: u16,
    },
    Mode {
        mode: String,
    },
    /// The browser knows the name of the selected file.
    FileName {
        name: String,
    },
    /// The worker reads the file it has just opened: queue HIEW's alerts.
    OpenAlerts,
    /// The page closes the open alert with this number.
    OpenAlertClose {
        number: u32,
    },
    Move {
        direction: i8,
        row: bool,
        page: bool,
    },
    Cycle,
    Goto {
        input: String,
    },
    Boundary {
        end: bool,
    },
    Point {
        hit: PointerHit,
        anchor: Option<u64>,
    },
    PointerEdit {
        hit: PointerHit,
    },
    PointerSeek {
        row: usize,
    },
    PointerScroll {
        hit: PointerHit,
        direction: i8,
    },
    PointerReturn,
    Begin,
    Discard,
    Undo,
    Redo,
    Restore,
    RestorePrevious,
    InputColumn,
    InputNibble {
        low: bool,
    },
    Key {
        input: char,
    },
    Follow {
        label: char,
    },
    ReturnBranch,
    Assembly {
        input: String,
    },
    AssemblySeed {
        ticket: u32,
    },
    AssemblyReview {
        ticket: u32,
        input: String,
        candidate: usize,
        span: Option<usize>,
        pad: bool,
    },
    AssemblyApply {
        ticket: u32,
    },
    AssemblyCancel,
    IntegerOpen {
        ticket: u32,
        editor: String,
        #[serde(default)]
        big_endian: bool,
    },
    IntegerApply {
        ticket: u32,
        input: String,
    },
    IntegerCancel,
    BlockTransferOpen {
        ticket: u32,
        transfer: String,
        placement: String,
    },
    BlockTransferStep {
        ticket: u32,
    },
    BlockTransferApply {
        ticket: u32,
    },
    BlockTransferCancel,
    PatchOpen {
        ticket: u32,
    },
    PatchReopen {
        ticket: u32,
    },
    PatchSelect {
        ticket: u32,
        index: usize,
    },
    PatchNavigate {
        ticket: u32,
        index: usize,
    },
    PatchTakeBack {
        ticket: u32,
        index: usize,
    },
    PatchHide,
    ChecksumOpen {
        ticket: u32,
    },
    ChecksumStep {
        ticket: u32,
    },
    ChecksumApply {
        ticket: u32,
    },
    ChecksumCancel,
    StringsOpen {
        ticket: u32,
        encoding: String,
        minimum: u64,
        scope: String,
        policy: String,
        filter: String,
    },
    StringsStep {
        ticket: u32,
    },
    StringsPage {
        ticket: u32,
        backward: bool,
    },
    StringsNavigate {
        ticket: u32,
        index: usize,
        references: bool,
    },
    StringsGoto {
        ticket: u32,
        input: String,
    },
    StringsCancel,
    LogicalOpen {
        ticket: u32,
        index: usize,
        role: String,
        token: String,
    },
    LogicalStep {
        ticket: u32,
    },
    LogicalPage {
        ticket: u32,
        page: usize,
    },
    LogicalNavigate {
        ticket: u32,
        target: String,
        #[serde(default)]
        part: Option<usize>,
    },
    LogicalCancel,
    /// Bytes from the clipboard in Hex edit, never keys.
    PasteBytes {
        text: String,
    },
    CopyBlock {
        characters: bool,
    },
    /// Fill the marked block with the bytes that the text lists.
    FillBlock {
        pattern: String,
    },
    Search {
        input: String,
        hex: bool,
        backward: bool,
        #[serde(default)]
        insensitive: bool,
        /// Where UTF-16 can start in Text. The other views use both offsets.
        #[serde(default)]
        alignment: SearchAlignment,
        /// The encoding of typed text in Hex and Decode, UTF-8 without one.
        #[serde(default)]
        encoding: Option<TextEncoding>,
        #[serde(default)]
        block: bool,
        /// Count the matches instead of going to the next one.
        #[serde(default)]
        count: bool,
    },
    InstructionSearch {
        input: String,
        #[serde(default)]
        by_byte: bool,
        #[serde(default)]
        backward: bool,
        #[serde(default)]
        block: bool,
        #[serde(default)]
        count: bool,
    },
    SearchRepeat,
    SearchCount,
    SearchReverse,
    SearchDismiss {
        backward: bool,
        block: bool,
    },
    SearchDifferentByte,
    SearchStep,
    FileSetSearchStart {
        ticket: u32,
        input: String,
        hex: bool,
        backward: bool,
        #[serde(default)]
        insensitive: bool,
    },
    FileSetSearchStep {
        ticket: u32,
    },
    FileSetSearchCancel {
        ticket: u32,
    },
    FileSetNavigate {
        ticket: u32,
        generation: String,
        offset: String,
        original: Vec<u8>,
    },
    FileSetReplace {
        ticket: u32,
        generation: String,
        replacement: String,
        hex: bool,
        replacements: Vec<FileSetReplacementInput>,
    },
    ReferenceOpen {
        scope: String,
        bytewise: bool,
        #[serde(default)]
        raw_pointers: bool,
    },
    ReferenceStep,
    SearchCancel,
    TextIndexStep {
        ticket: u32,
    },
    TextIndexCancel,
    MacroStep,
    MacroCancel,
    FileInformation,
    ToggleInspector,
    SetInstructionDescriptions {
        enabled: bool,
    },
    MarkBlock,
    TextOptions {
        encoding: TextEncoding,
        line_feed: LineFeed,
        wrap: bool,
        tabs: bool,
    },
    TextDetect {
        selection: bool,
    },
    TextHorizontal {
        direction: i8,
    },
    Calculate {
        ticket: u32,
        input: String,
        checked: bool,
    },
    Inspect {
        visible: bool,
        #[serde(default)]
        record_page: Option<usize>,
    },
    InspectResources {
        visible: bool,
        #[serde(default)]
        page: Option<usize>,
    },
    InspectNavigate {
        index: usize,
        target: bool,
        token: String,
        #[serde(default)]
        resource: bool,
    },
    OffsetTable {
        visible: bool,
    },
    OffsetNavigate {
        width: String,
        order: String,
        relative: bool,
        decode: bool,
    },
    Bookmark {
        operation: String,
        #[serde(default)]
        slot: Option<u8>,
    },
    RunExtension {
        index: usize,
        /// What the user entered, one text for each argument.
        #[serde(default)]
        arguments: Vec<String>,
    },
    /// Decode with the file that the page gave for the `config=` line of this
    /// decoder.
    ConfigureDecoder {
        decoder: String,
    },
    RunExtensionCommand {
        id: String,
        /// What the user entered, one text for every argument of the initial
        /// ABI 1 contribution profile.
        #[serde(default)]
        arguments: Vec<String>,
    },
    ExtensionStep {
        ticket: u32,
        elapsed_ms: u32,
    },
    ExtensionCancel,
    ExtensionFinding {
        ticket: u32,
        index: usize,
    },
    ExtensionViewRow {
        ticket: u32,
        index: usize,
        /// The selected character, in a row whose parts have their own ranges.
        #[serde(default)]
        column: usize,
    },
    /// A key on a row of an interactive view: `Enter` or one character.
    ExtensionViewEvent {
        ticket: u32,
        index: usize,
        #[serde(default)]
        column: usize,
        key: String,
    },
    /// A function key of a view with the value that it asks for.
    ExtensionViewValue {
        ticket: u32,
        index: usize,
        #[serde(default)]
        column: usize,
        key: String,
        value: String,
    },
    /// How much of a view the page can show at once.
    ExtensionViewSize {
        ticket: u32,
        index: usize,
        column: usize,
        columns: u16,
        rows: u16,
    },
    ExtensionResultsClose,
    /// F8 on a file whose format an extension's view shows (ADR 0015).
    ExtensionFormatView,
    /// What the user did on the open screen of a format view.
    ExtensionScreen {
        ticket: u32,
        #[serde(flatten)]
        event: ScreenEvent,
    },
    ExtensionResidentClose,
    ExtensionResidentFocus {
        focused: bool,
    },
    ExtensionResidentSize {
        columns: u16,
        rows: u16,
    },
    ExtensionResidentSelect {
        row: usize,
        #[serde(default)]
        column: usize,
    },
    ExtensionResidentAction {
        row: usize,
        #[serde(default)]
        column: usize,
        key: String,
    },
    ExtensionResidentOpen {
        row: usize,
        #[serde(default)]
        column: usize,
    },
    ExtensionApply {
        ticket: u32,
        /// Also apply this module's later proposals in this session.
        #[serde(default)]
        session: bool,
        /// Save the decision so that it outlasts the page.
        #[serde(default)]
        save: bool,
    },
    ExtensionForget {
        index: usize,
    },
    ExtensionFollow {
        index: usize,
    },
    /// The private data the page stored for an extension, before a run.
    ExtensionData {
        id: String,
        /// Hexadecimal; empty when there is none.
        data: String,
    },
    ExtensionDecisionsRestore {
        records: Vec<hiewbie_core::extensions::SavedDecision>,
    },
    /// Decide about the request that the running extension waits with.
    ExtensionRequestDecide {
        ticket: u32,
        allow: bool,
        /// Also decide about later requests of this module to this server.
        #[serde(default)]
        session: bool,
        /// Save the decision so that it outlasts the page.
        #[serde(default)]
        save: bool,
    },
    /// What the worker got for a request of the running extension.
    ExtensionRequestAnswer {
        ticket: u32,
        number: u32,
        outcome: extension_requests::RequestOutcome,
    },
    ExtensionKeep {
        ticket: u32,
    },
    ExtensionMark {
        ticket: u32,
    },
    ExtensionDiscard {
        ticket: u32,
        /// Also discard this module's later proposals in this session.
        #[serde(default)]
        session: bool,
        /// Save the decision so that it outlasts the page.
        #[serde(default)]
        save: bool,
    },
}

#[derive(Debug, Deserialize)]
pub(crate) struct FileSetReplacementInput {
    offset: String,
    original: Vec<u8>,
}

/// Bytes of an instruction that a Decode row shows.
const MAX_FILE_SET_HITS: usize = 4_096;
const MAX_FILE_SET_REPLACEMENTS: usize = 4_096;
const MAX_FILE_SET_REPLACEMENT_BYTES: usize = 1024 * 1024;

#[derive(Clone, Debug, Serialize)]
struct FileSetHitFrame {
    /// Decimal strings avoid JavaScript's integer precision boundary.
    offset: String,
    display_offset: String,
    length: String,
    original: Vec<u8>,
}

#[derive(Clone, Debug, Serialize)]
struct FileSetSearchFrame {
    ticket: u32,
    generation: String,
    state: &'static str,
    hits: usize,
    #[serde(skip_serializing_if = "Option::is_none")]
    next: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    hit: Option<FileSetHitFrame>,
}

#[derive(Clone, Debug, Serialize)]
struct FileSetReplaceFrame {
    ticket: u32,
    generation: String,
    state: &'static str,
    replacements: usize,
}

#[derive(Debug)]
struct FileSetSearch {
    ticket: u32,
    generation: u64,
    stream: Option<SearchStream>,
    stateful_text: bool,
    hits: usize,
    frame: FileSetSearchFrame,
}

fn parse_file_set_number(input: &str, field: &'static str) -> Result<u64, hiewbie_core::Error> {
    input.parse().map_err(|_| {
        hiewbie_core::Error::Analysis(format!(
            "File-set {field} must be an unsigned decimal integer"
        ))
    })
}

#[derive(Clone, Copy, Debug)]
enum Style {
    Plain,
    AnnotationYellow,
    AnnotationCyan,
    AnnotationGreen,
    AnnotationMagenta,
    /// A palette color: background in the high four bits, foreground in the low.
    AnnotationAttribute(u8),
    /// A range an extension reported, until the document changes.
    ExtensionMark,
    ExtensionYellow,
    ExtensionCyan,
    ExtensionGreen,
    ExtensionMagenta,
    Edge,
    Selected,
    Relocated,
    Changed,
    Marked,
    Caret,
    Search,
    /// A piece of a Decode row.
    Code(TextKind),
}

impl Style {
    fn relocated(self, marked: bool) -> Self {
        if marked && matches!(self, Self::Plain) {
            Self::Relocated
        } else {
            self
        }
    }

    /// The class list a cell takes in the page.
    fn class(self) -> std::borrow::Cow<'static, str> {
        std::borrow::Cow::Borrowed(match self {
            Self::Plain => "plain",
            Self::AnnotationYellow => "annotation_yellow",
            Self::AnnotationCyan => "annotation_cyan",
            Self::AnnotationGreen => "annotation_green",
            Self::AnnotationMagenta => "annotation_magenta",
            Self::AnnotationAttribute(attribute) => {
                return std::borrow::Cow::Owned(format!(
                    "annotation_attribute fg-{:x} bg-{:x}",
                    attribute & 0xf,
                    attribute >> 4
                ));
            }
            Self::ExtensionMark => "extension_mark",
            Self::ExtensionYellow => "extension_yellow",
            Self::ExtensionCyan => "extension_cyan",
            Self::ExtensionGreen => "extension_green",
            Self::ExtensionMagenta => "extension_magenta",
            Self::Edge => "edge",
            Self::Selected => "selected",
            Self::Relocated => "relocated",
            Self::Changed => "changed",
            Self::Marked => "marked",
            Self::Caret => "caret",
            Self::Search => "search",
            Self::Code(kind) => match kind {
                TextKind::Plain => "plain",
                TextKind::Return => "code_return",
                TextKind::Register => "code_register",
                TextKind::Number => "code_number",
                TextKind::Memory => "code_memory",
                TextKind::Name => "code_name",
                TextKind::Comment | TextKind::CommentSign => "code_comment",
                TextKind::Note => "code_note",
                TextKind::Key => "code_key",
                TextKind::Unknown => "code_unknown",
            },
        })
    }
}

impl Serialize for Style {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(&self.class())
    }
}

#[derive(Clone, Copy, Debug, Deserialize, Serialize)]
pub(crate) struct PointerHit {
    offset: u64,
    column: PointerColumn,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
enum PointerColumn {
    Byte,
    High,
    Low,
    Ascii,
}

#[derive(Debug, Serialize)]
struct Cell {
    text: String,
    style: Style,
    #[serde(skip_serializing_if = "Option::is_none")]
    hit: Option<PointerHit>,
    #[serde(skip_serializing_if = "Option::is_none")]
    columns: Option<usize>,
}

impl Cell {
    fn at(mut self, offset: u64, column: PointerColumn) -> Self {
        self.hit = Some(PointerHit { offset, column });
        self
    }
}

fn cell(text: impl Into<String>, style: Style) -> Cell {
    Cell {
        text: text.into(),
        style,
        hit: None,
        columns: None,
    }
}

#[derive(Debug, Serialize)]
struct ReferenceRow {
    offset: String,
    kind: String,
    bytes: String,
}

#[derive(Debug, Serialize)]
struct ReferencePage {
    title: String,
    scope: String,
    classes: &'static str,
    selected: usize,
    page: String,
    state: &'static str,
    #[serde(skip_serializing_if = "Option::is_none")]
    incomplete_reason: Option<String>,
    position: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    metadata_bytes_read: Option<usize>,
    has_previous: bool,
    rows: Vec<ReferenceRow>,
}

#[derive(Debug, Serialize)]
struct ReferenceQueryFrame {
    image_scope: &'static str,
    bytewise: bool,
    selection_ready: bool,
    raw_pointers_available: bool,
}

#[derive(Debug, Serialize)]
struct BranchActionFrame {
    number: usize,
    label: char,
    source: String,
    instruction: String,
    target: Option<String>,
    slot: Option<String>,
    problem: Option<String>,
}

impl ReferencePage {
    fn new(list: &ReferenceList, selected: usize, metadata_bytes_read: Option<usize>) -> Self {
        let query = list.query();
        let scope = match query.scope {
            ReferenceScope::Image if query.domain == ReferenceDomain::Raw => "File",
            ReferenceScope::Image => "Image",
            ReferenceScope::Selection => "Selection",
            ReferenceScope::Region => "Region",
        };
        let stride = if query.bytewise { "1b" } else { "Cmd" };
        let starts = query.instruction_starts();
        let endian = if query.endian == hiewbie_core::formats::Endian::Little {
            "LE"
        } else {
            "BE"
        };
        let mut profile = query.source_profile_label();
        if let Some(cpu) = query.cpu {
            profile.push_str(&format!(" {cpu}"));
        }
        if let Some(revision) = query
            .arm_revision
            .filter(|_| !query.source_modes().is_empty())
        {
            profile.push_str(&format!(" {revision}"));
        }
        let end = query.range.offset.get() + query.range.len;
        let policy = if query.mode.is_x86() && query.hiew_x86 {
            " HIEW"
        } else {
            ""
        };
        Self {
            title: format!("References to {}", query.destination_label()),
            scope: format!(
                "{scope} {:X}..{end:X} · {profile}{policy} {endian} · {stride} · {starts}",
                query.range.offset.get(),
            ),
            classes: query.classes(),
            selected,
            page: list.page().to_string(),
            state: match list.progress() {
                ReferenceListProgress::Scanning => "scanning",
                ReferenceListProgress::More => "more",
                ReferenceListProgress::Complete => "complete",
                ReferenceListProgress::Incomplete => "incomplete",
            },
            incomplete_reason: list.incomplete_reason().map(str::to_owned),
            position: format!("{:X}", list.position().get()),
            metadata_bytes_read: metadata_bytes_read
                .filter(|_| list.progress() == ReferenceListProgress::Scanning),
            has_previous: list.has_previous_page(),
            rows: list
                .hits()
                .iter()
                .map(|hit| {
                    let mut kind = if let Some(record) = hit.kind.relocation_record() {
                        format!("{} ({:X})", hit.kind, record.offset.get())
                    } else {
                        hit.kind.to_string()
                    };
                    if let Some(mode) = hit
                        .instruction_mode
                        .filter(|_| query.source_modes().len() > 1)
                    {
                        kind.push_str(&format!(" ({mode})"));
                    }
                    ReferenceRow {
                        offset: format!("{:016X}", hit.source.offset.get()),
                        kind,
                        bytes: hit
                            .bytes()
                            .iter()
                            .map(|byte| format!("{byte:02X}"))
                            .collect(),
                    }
                })
                .collect(),
        }
    }
}

#[derive(Clone, Debug, Default, Serialize)]
struct AssemblyReviewFrame {
    ticket: u32,
    address: String,
    length: usize,
    candidates: Vec<String>,
    comparison: Option<String>,
    /// How many bytes behind the current instruction it overwrites.
    following: usize,
    error: Option<String>,
    applied: bool,
    /// The written instruction has bytes behind it.
    more: bool,
}

#[derive(Debug, Serialize)]
struct AssemblySeed {
    ticket: u32,
    source: String,
}

struct AssemblyReview {
    view: AssemblyReviewFrame,
    patch: Option<AssemblyPatch>,
}

#[derive(Clone, Debug, Default, Serialize)]
struct IntegerFrame {
    ticket: u32,
    start: String,
    end: String,
    width: usize,
    order: &'static str,
    value: String,
    error: Option<String>,
    applied: bool,
}

struct IntegerReview {
    view: IntegerFrame,
    target: Option<(IntegerTarget, DocumentRevision)>,
}

#[derive(Clone, Debug, Default, Serialize)]
struct BlockTransferFrame {
    ticket: u32,
    state: &'static str,
    transfer: &'static str,
    placement: &'static str,
    checked: String,
    total: String,
    no_op: bool,
    applied: bool,
    error: Option<String>,
}

struct BlockTransferReview {
    view: BlockTransferFrame,
}

const PATCH_PAGE_RANGES: usize = 64;

#[derive(Clone, Debug, Serialize)]
struct PatchRangeFrame {
    index: usize,
    original_offset: String,
    original_length: String,
    current_offset: String,
    current_length: String,
}

#[derive(Clone, Debug, Default, Serialize)]
struct PatchReviewFrame {
    ticket: u32,
    visible: bool,
    state: &'static str,
    page: usize,
    pages: usize,
    total: usize,
    selected: usize,
    source_length: String,
    target_length: String,
    length_delta: String,
    rows: Vec<PatchRangeFrame>,
    original_preview: String,
    current_preview: String,
    signature_impact: Option<String>,
    exporting: bool,
    export_progress: String,
    error: Option<String>,
}

struct PatchReview {
    ticket: u32,
    plan: PatchPlan,
    visible: bool,
    selected: usize,
    signature_impact: Option<String>,
    error: Option<String>,
}

struct PatchExport {
    ticket: u32,
    encoder: PatchEncoder,
    progress: String,
}

pub(crate) enum CopyChunk {
    Source(FileRange),
    Bytes(Vec<u8>),
    Complete,
}

struct CopyExport {
    plan: PatchPlan,
    range: usize,
    source_at: u64,
    target_at: u64,
    replacement_at: u64,
}

#[derive(Clone, Debug, Default, Serialize)]
struct ChecksumFrame {
    ticket: u32,
    state: &'static str,
    scanned: String,
    total: String,
    format: Option<String>,
    offset: Option<String>,
    stored: Option<String>,
    proposed: Option<String>,
    stored_bytes: Option<String>,
    proposed_bytes: Option<String>,
    has_certificate: bool,
    read_only: bool,
    error: Option<String>,
    applied: bool,
}

struct ChecksumReview {
    view: ChecksumFrame,
    run: Option<PeChecksumRun>,
    proposal: Option<PeChecksumProposal>,
}

#[derive(Clone, Debug, Serialize)]
struct StringRowFrame {
    index: usize,
    offset: String,
    length: String,
    characters: String,
    encoding: String,
    preview: String,
}

#[derive(Clone, Debug, Serialize)]
struct StringsFrame {
    ticket: u32,
    state: &'static str,
    encoding: String,
    scope: &'static str,
    policy: &'static str,
    minimum: String,
    filter: String,
    range_start: String,
    range_length: String,
    scanned: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    index_status: Option<String>,
    page: String,
    selected: usize,
    has_previous: bool,
    has_next: bool,
    rows: Vec<StringRowFrame>,
    error: Option<String>,
}

struct StringsReview {
    ticket: u32,
    request: StringRequest,
    visible: bool,
    selected: usize,
}

struct StringsReturn {
    cursor: FileOffset,
    mode: ViewMode,
    listing: Option<DecodeMode>,
    top: u64,
    horizontal: usize,
    navigation_order: u64,
    reference_order: u64,
}

const LOGICAL_PAGE_BYTES: usize = 256;

enum LogicalJob {
    Section(DecodeSection),
    Range(DecodeLinearRange),
}

enum LogicalReady {
    Section(DecodedSection),
    Range(DecodedLinearRange),
}

enum LogicalState {
    Decoding(LogicalJob),
    Ready(LogicalReady),
    Failed(String),
}

struct LogicalReview {
    ticket: u32,
    record: usize,
    role: String,
    focus: Option<LogicalOffset>,
    page: usize,
    state: LogicalState,
}

#[derive(Debug, Serialize)]
struct LogicalSpanFrame {
    offset: String,
    length: String,
}

impl From<FileRange> for LogicalSpanFrame {
    fn from(value: FileRange) -> Self {
        Self {
            offset: format!("{:016X}", value.offset.get()),
            length: format!("{:X}", value.len),
        }
    }
}

#[derive(Debug, Serialize)]
struct LogicalPartFrame {
    index: usize,
    logical_offset: String,
    length: String,
    origin: String,
    record: LogicalSpanFrame,
    backing: &'static str,
    raw: Option<LogicalSpanFrame>,
}

#[derive(Debug, Serialize)]
struct LogicalRowFrame {
    offset: String,
    bytes: String,
    text: String,
}

#[derive(Debug, Serialize)]
struct LogicalFrame {
    ticket: u32,
    record: usize,
    state: &'static str,
    title: String,
    role: String,
    page: usize,
    pages: usize,
    length: String,
    logical_start: String,
    progress: String,
    section_record: Option<LogicalSpanFrame>,
    compression_record: Option<LogicalSpanFrame>,
    payload: Option<LogicalSpanFrame>,
    parts: Vec<LogicalPartFrame>,
    rows: Vec<LogicalRowFrame>,
    error: Option<String>,
}

#[derive(Clone, Debug, Default, Serialize)]
struct CalculatorFrame {
    ticket: u32,
    input: String,
    checked: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    value: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    error: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    error_column: Option<usize>,
}

#[derive(Debug, Serialize)]
struct TextFrame {
    encoding: TextEncoding,
    resolved_encoding: TextEncoding,
    search_encoding: TextEncoding,
    search_case: &'static str,
    search_alignment: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    detection_evidence: Option<&'static str>,
    can_edit: bool,
    can_patch: bool,
    encoding_label: &'static str,
    line_feed: LineFeed,
    line_feed_label: &'static str,
    wrap: bool,
    tabs: bool,
    horizontal: usize,
}

#[derive(Debug, Serialize)]
struct TextDetectionFrame {
    generation: String,
    profile: TextEncoding,
    selection: bool,
    offset: String,
    length: String,
    sampled_bytes: usize,
    complete: bool,
    encoding: Option<&'static str>,
    evidence: &'static str,
}

#[derive(Debug, Serialize)]
struct TextIndexFrame {
    ticket: u32,
    indexed_until: String,
}

struct TextIndex {
    ticket: u32,
    encoding: encoding::EncodingId,
    target: FileOffset,
    indexed_until: u64,
    revision: DocumentRevision,
}

struct TextCharacterTarget {
    ticket: u32,
    revision: DocumentRevision,
}

#[derive(Debug, Serialize)]
struct AnalysisFieldFrame {
    name: String,
    value: String,
    offset: String,
    length: String,
}

#[derive(Debug, Serialize)]
struct AnalysisRecordFrame {
    index: usize,
    name: String,
    kind: String,
    detail: String,
    record_offset: String,
    record_length: String,
    target_offset: Option<String>,
    target_length: Option<String>,
    status: String,
    logical_default: bool,
    logical_source: bool,
    logical_target: bool,
}

#[derive(Debug, Serialize)]
struct ResourceStringFrame {
    index: usize,
    id: u16,
    language: u16,
    value: String,
    record_offset: String,
    record_length: String,
    target_offset: Option<String>,
    target_length: Option<String>,
    status: String,
}

#[derive(Debug, Serialize)]
struct ResourceStringsFrame {
    visible: bool,
    page: usize,
    pages: usize,
    total: usize,
    rows: Vec<ResourceStringFrame>,
}

#[derive(Debug, Serialize)]
struct AnalysisSliceFrame {
    index: usize,
    machine: String,
    offset: String,
    length: String,
    selected: bool,
}

#[derive(Debug, Serialize)]
struct AnalysisFrame {
    token: String,
    generation: String,
    format: Option<String>,
    machine: Option<String>,
    endian: String,
    bitness: Option<u8>,
    entry: Option<String>,
    /// The code behind the function descriptor that the entry point names.
    entry_code: Option<String>,
    slice_offset: String,
    slice_length: String,
    selected_slice: Option<usize>,
    profile: String,
    profile_overridden: bool,
    profile_mode: Option<String>,
    cpu_profile: Option<String>,
    /// The decoders of the loaded extensions, for the architecture list.
    architectures: Vec<ArchitectureFrame>,
    /// The loaded decoder that claims the file's machine, and the title of
    /// the CPU profile that the header selects.
    machine_decoder: Option<(String, Option<String>)>,
    arm_revision: Option<String>,
    instruction_order: Option<String>,
    raw: bool,
    problem: Option<String>,
    fields: Vec<AnalysisFieldFrame>,
    records: Vec<AnalysisRecordFrame>,
    resource_strings: ResourceStringsFrame,
    record_page: usize,
    record_pages: usize,
    record_total: usize,
    selected_record: usize,
    slices: Vec<AnalysisSliceFrame>,
    truncated_fields: usize,
    truncated_records: usize,
}

/// An architecture that a loaded extension declares, and its CPU profiles.
#[derive(Debug, Serialize)]
struct ArchitectureFrame {
    mode: String,
    title: String,
    profiles: Vec<(String, String)>,
    /// The file that the decoder needs.
    file: Option<DecoderFileFrame>,
}

/// The file of a decoder with a `config=` line.
#[derive(Debug, Serialize)]
struct DecoderFileFrame {
    label: String,
    limit: usize,
    /// What the last file describes.
    title: Option<String>,
    /// The place of the argument in the list of extensions.
    extension: usize,
    argument: usize,
}

#[derive(Debug, Serialize)]
struct OffsetRowFrame {
    width: &'static str,
    bytes: usize,
    little: Option<String>,
    big: Option<String>,
}

#[derive(Debug, Serialize)]
struct OffsetTableFrame {
    source: String,
    rows: Vec<OffsetRowFrame>,
}

fn hex_bytes(bytes: &[u8]) -> String {
    use std::fmt::Write as _;

    let mut text = String::new();
    for (index, byte) in bytes.iter().enumerate() {
        if index != 0 {
            text.push(if index.is_multiple_of(16) { '\n' } else { ' ' });
        }
        let _ = write!(text, "{byte:02X}");
    }
    text
}

fn logical_rows<'a>(
    start: usize,
    end: usize,
    mut read: impl FnMut(usize, usize) -> Option<&'a [u8]>,
) -> Vec<LogicalRowFrame> {
    let mut rows = Vec::new();
    for at in (start..end).step_by(16) {
        let len = (end - at).min(16);
        let Some(bytes) = read(at, len) else {
            break;
        };
        rows.push(LogicalRowFrame {
            offset: format!("+{at:08X}"),
            bytes: bytes
                .iter()
                .map(|byte| format!("{byte:02X}"))
                .collect::<Vec<_>>()
                .join(" "),
            text: bytes
                .iter()
                .map(|byte| {
                    if byte.is_ascii_graphic() || *byte == b' ' {
                        char::from(*byte)
                    } else {
                        '.'
                    }
                })
                .collect(),
        });
    }
    rows
}

#[derive(Clone, Copy, Debug, Default, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub(crate) enum SearchAlignment {
    #[default]
    Even,
    Odd,
    Both,
}

impl From<SearchAlignment> for Utf16Alignment {
    fn from(alignment: SearchAlignment) -> Self {
        match alignment {
            SearchAlignment::Even => Self::Even,
            SearchAlignment::Odd => Self::Odd,
            SearchAlignment::Both => Self::Both,
        }
    }
}

#[derive(Clone, Copy)]
enum TextQuery {
    Interactive {
        alignment: Utf16Alignment,
        encoding: Option<TextEncoding>,
    },
    FileSet,
}

fn encoded_search_request(
    bytes: Vec<u8>,
    insensitive: bool,
    query: TextQuery,
    oem_case_map: fn() -> [u8; 256],
) -> Result<SearchRequest, hiewbie_core::Error> {
    if !insensitive {
        return SearchRequest::bytes(bytes);
    }
    let map = match query {
        TextQuery::Interactive { .. } => oem_case_map(),
        // The separate file-set review explicitly requests ASCII case only.
        TextQuery::FileSet => std::array::from_fn(|index| (index as u8).to_ascii_lowercase()),
    };
    SearchRequest::mapped_bytes(bytes, Arc::new(map))
}

fn overlaps_bytes(range: FileRange, offset: u64, len: u64) -> bool {
    len != 0
        && range.len != 0
        && offset < range.offset.get().saturating_add(range.len)
        && range.offset.get() < offset.saturating_add(len)
}

fn format_address(value: i128, width: usize) -> String {
    if value < 0 {
        format!("-{:0width$X}", value.unsigned_abs())
    } else {
        format!("{:0width$X}", value as u128)
    }
}

/// The rows of the current mode. Only Decode has destinations and the text of
/// the current row.
#[derive(Default)]
struct ViewLines {
    lines: Vec<Vec<Cell>>,
    inspector: Option<hiewbie_core::Inspector>,
    branches: Vec<BranchActionFrame>,
    code_row: Vec<(&'static str, String)>,
}

impl From<Vec<Vec<Cell>>> for ViewLines {
    fn from(lines: Vec<Vec<Cell>>) -> Self {
        Self {
            lines,
            ..Self::default()
        }
    }
}

#[derive(Debug, Serialize)]
struct InstructionRelocationFrame {
    address: String,
    warning: Option<&'static str>,
    rows: Vec<String>,
}

#[derive(Debug, Serialize)]
pub(crate) struct Frame {
    #[serde(skip_serializing_if = "Option::is_none")]
    member: Option<String>,
    inspector_enabled: bool,
    instruction_descriptions: bool,
    inspector: Option<hiewbie_core::Inspector>,
    mode: &'static str,
    cursor: String,
    address_copy: Option<String>,
    /// Only the answer to `copy_block` has it.
    #[serde(skip_serializing_if = "Option::is_none")]
    clipboard: Option<String>,
    profile: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    code_section: Option<String>,
    file_offsets: bool,
    display_base: String,
    editing: bool,
    dirty: bool,
    insert_mode: bool,
    generation: String,
    ascii_input: bool,
    low_nibble: bool,
    searching: bool,
    search_backward: bool,
    search_block: bool,
    can_go_last: bool,
    /// Only a hit or a completed miss commits the pending F7 pattern.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    search_completed: bool,
    decoder_indexing: bool,
    replaying: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    file_set_search: Option<FileSetSearchFrame>,
    #[serde(skip_serializing_if = "Option::is_none")]
    file_set_replace: Option<FileSetReplaceFrame>,
    reference_query: ReferenceQueryFrame,
    reference_page: Option<ReferencePage>,
    #[serde(skip_serializing_if = "Option::is_none")]
    instruction_relocations_unavailable: Option<&'static str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    instruction_relocations: Option<InstructionRelocationFrame>,
    branches: Vec<BranchActionFrame>,
    /// The complete parts of the current Decode row with their labels.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    code_row: Vec<(&'static str, String)>,
    /// What the file is. Only the answer to its request has it.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    file_information: Vec<(&'static str, String)>,
    #[serde(skip_serializing_if = "Option::is_none")]
    assembly_seed: Option<AssemblySeed>,
    assembly_review: Option<AssemblyReviewFrame>,
    #[serde(skip_serializing_if = "Option::is_none")]
    integer_review: Option<IntegerFrame>,
    block_transfer: Option<BlockTransferFrame>,
    #[serde(skip_serializing_if = "Option::is_none")]
    block_fill: Option<FillProgress>,
    #[serde(skip_serializing_if = "Option::is_none")]
    block_import: Option<BlockImportFrame>,
    patch_review: Option<PatchReviewFrame>,
    checksum_review: Option<ChecksumFrame>,
    strings: Option<StringsFrame>,
    logical: Option<LogicalFrame>,
    calculator: Option<CalculatorFrame>,
    /// The last successful result in hexadecimal, the value of `$`.
    calculator_last: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    crypt: Option<CryptFrame>,
    text: TextFrame,
    #[serde(skip_serializing_if = "Option::is_none")]
    text_detection: Option<TextDetectionFrame>,
    #[serde(skip_serializing_if = "Option::is_none")]
    text_index: Option<TextIndexFrame>,
    #[serde(skip_serializing_if = "Option::is_none")]
    text_patch: Option<TextPatchFrame>,
    analysis: Option<AnalysisFrame>,
    offset_table: Option<OffsetTableFrame>,
    bookmarks: [char; 8],
    #[serde(skip_serializing_if = "Option::is_none")]
    annotations: Option<AnnotationFrame>,
    status: String,
    request_failed: bool,
    extensions: Vec<ExtensionEntryFrame>,
    extension_commands: Vec<ExtensionCommandFrame>,
    #[serde(skip_serializing_if = "Option::is_none")]
    extension_run: Option<ExtensionRunFrame>,
    /// The worker steps the extension that follows the cursor.
    extension_follow_pending: bool,
    /// The extension to open instead of the executable inspection.
    format_reader: Option<usize>,
    /// F8 opens the format view of an extension, or says why it cannot.
    format_view: bool,
    extension_results: Option<ExtensionResultsFrame>,
    extension_screen: Option<ScreenFrame>,
    /// The page opens its executable inspection now.
    own_header: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    extension_resident: Option<ResidentExtensionFrame>,
    /// The action of the page that an accepted row names, present once.
    #[serde(skip_serializing_if = "Option::is_none")]
    extension_action: Option<&'static str>,
    /// The link of an accepted row, which the page opens after a question,
    /// present once.
    #[serde(skip_serializing_if = "Option::is_none")]
    extension_link: Option<String>,
    /// Repeat found no query: the page opens Search, present once.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    search_prompt: bool,
    /// HIEW's alert on opening this file that the page shows now.
    #[serde(skip_serializing_if = "Option::is_none")]
    open_alert: Option<OpenAlertFrame>,
    /// Every saved decision, present only after a change, for the page to
    /// store.
    #[serde(skip_serializing_if = "Option::is_none")]
    saved_extension_decisions: Option<Vec<hiewbie_core::extensions::SavedDecision>>,
    /// Private data an extension changed, present once, for the page to store.
    #[serde(skip_serializing_if = "Option::is_none")]
    extension_data: Option<ExtensionDataFrame>,
    #[serde(skip_serializing_if = "Option::is_none")]
    hem: Option<HemFrame>,
    block_marked: bool,
    block_offset: Option<String>,
    block_length: Option<String>,
    columns: usize,
    lines: Vec<Vec<Cell>>,
}

/// Encode the body that was visible when the browser accepted the command.
pub(crate) fn encode_screen_snapshot(input: &[u8]) -> Option<Vec<u8>> {
    #[derive(Deserialize)]
    struct ScreenBody {
        columns: usize,
        rows: Vec<String>,
    }

    if input.len() > MAX_SCREEN_BYTES {
        return None;
    }
    let body: ScreenBody = serde_json::from_slice(input).ok()?;
    encode_body(body.columns, body.rows.iter().map(|row| row.chars())).ok()
}

/// Text keeps a byte selected while the page can start on an earlier row.
/// Ctrl+End also gives a fresh query separate forward and backward origins.
#[derive(Clone, Copy)]
struct TextPlacement {
    cursor: FileOffset,
    from_end: bool,
}

pub(crate) struct Session<S: ByteSource> {
    member_parent: Option<Box<Self>>,
    /// Text that the next frame hands to the clipboard of the page.
    clipboard: Option<String>,
    inspector_enabled: bool,
    instruction_descriptions: bool,
    editor: Editor<S>,
    top: u64,
    columns: usize,
    rows: usize,
    low_nibble: bool,
    /// Where the rows of the last Decode page start.
    code_page: Vec<u64>,
    ascii_input: bool,
    text_options: TextOptions,
    text_detection: Option<TextDetectionFrame>,
    text_edit_encoding: Option<TextEncoding>,
    text_character_target: Option<TextCharacterTarget>,
    text_patch: Option<TextPatch>,
    text_horizontal: usize,
    text_placement: Option<TextPlacement>,
    text_rendered: std::ops::Range<u64>,
    center_text_hit: bool,
    file_information: Vec<(&'static str, String)>,
    text_index: Option<TextIndex>,
    text_index_ticket: u32,
    status: String,
    request_failed: bool,
    file_set_search: Option<FileSetSearch>,
    file_set_replace: Option<FileSetReplaceFrame>,
    extensions: Catalog,
    extension_plugins: Vec<LoadedPlugin>,
    /// Session and saved decisions about edit proposals, per module artifact.
    extension_grants: hiewbie_core::extensions::Grants,
    /// The page can store saved decisions; set by the first restore.
    /// Private data by extension ID, until the page reloads.
    extension_data: BTreeMap<String, Vec<u8>>,
    /// The extension whose private data changed since the last frame.
    extension_data_changed: Option<String>,
    extension_decision_storage: bool,
    /// Saved decisions changed since the last frame; the page stores them.
    extension_decisions_changed: bool,
    extension_run: Option<ExtensionRun>,
    extension_follower: Option<hiewbie_plugin::Follower>,
    extension_results: Option<ExtensionResults>,
    /// The open screen of a format view, and the instance behind a closed one.
    extension_screen: Option<Box<ScreenPanel>>,
    extension_screen_kept: Option<KeptScreen>,
    /// A format view asked for the editor's own header page instead.
    own_header: bool,
    extension_resident: Option<ResidentExtension>,
    extension_action: Option<&'static str>,
    extension_link: Option<String>,
    /// Repeat found no query, so the page opens Search as HIEW 8.63 does.
    search_prompt: bool,
    /// F4 can select Block even before the first query or completed mark.
    search_block_draft: Option<bool>,
    search_completed: bool,
    open_alerts: OpenAlerts,
    extension_ticket: u32,
    /// How much of a view the page shows, for the next run as well.
    extension_view: ViewSize,
    hem: Option<HemRun>,
    hem_ticket: u32,
    replay: Option<ScriptPlayback>,
    replay_text_entry: TextEntry,
    reference_visible: bool,
    instruction_relocations: Option<InstructionRelocations>,
    reference_return: Option<(FileOffset, ViewMode)>,
    reference_selected: usize,
    assembly_seed: Option<AssemblySeed>,
    assembly_review: Option<AssemblyReview>,
    integer_review: Option<IntegerReview>,
    block_transfer_review: Option<BlockTransferReview>,
    block_import: Option<BlockImportReview>,
    patch_review: Option<PatchReview>,
    patch_export: Option<PatchExport>,
    copy_export: Option<CopyExport>,
    checksum_review: Option<ChecksumReview>,
    strings_review: Option<StringsReview>,
    strings_return: Option<StringsReturn>,
    logical_review: Option<LogicalReview>,
    calculator: Option<CalculatorFrame>,
    calculator_last: u64,
    crypt_panel: Option<CryptPanel>,
    crypt_settings: TransformSource,
    crypt_changed_draft: bool,
    analysis_visible: bool,
    analysis_record_page: usize,
    analysis_selected: usize,
    analysis_return: Option<(FileOffset, ViewMode)>,
    analysis_resource_visible: bool,
    analysis_resource_page: usize,
    analysis_resource_return: bool,
    offsets_visible: bool,
    annotations_visible: bool,
    annotation_transfer: Option<AnnotationTransfer>,
    annotation_text_profile: Option<TextProfile>,
    /// The native Names file path, kept for the way back to the terminal.
    annotation_names_file: Option<NamesFile>,
}

impl<S: ByteSource> Session<S> {
    pub(crate) fn new(source: S) -> Self {
        Self::with_editor(Editor::new(Document::new(source), false))
    }

    fn with_editor(editor: Editor<S>) -> Self {
        let mut editor = editor.with_hiew_x86_decode();
        // Without the file start the default decoder stays. A later read of
        // the same bytes reports its error.
        let _ = editor.set_raw_detection(RawDetection::STANDARD);
        Self {
            member_parent: None,
            editor,
            top: 0,
            columns: 80,
            rows: 22,
            low_nibble: false,
            clipboard: None,
            inspector_enabled: false,
            instruction_descriptions: true,
            code_page: Vec::new(),
            ascii_input: false,
            text_options: TextOptions::default(),
            text_detection: None,
            text_edit_encoding: None,
            text_character_target: None,
            text_patch: None,
            text_horizontal: 0,
            text_placement: None,
            text_rendered: 0..0,
            center_text_hit: false,
            text_index: None,
            text_index_ticket: 0,
            status: String::new(),
            request_failed: false,
            file_set_search: None,
            file_set_replace: None,
            extensions: Catalog::default(),
            extension_plugins: Vec::new(),
            extension_grants: hiewbie_core::extensions::Grants::default(),
            extension_data: BTreeMap::new(),
            extension_data_changed: None,
            extension_decision_storage: false,
            extension_decisions_changed: false,
            extension_run: None,
            extension_follower: None,
            extension_results: None,
            extension_screen: None,
            extension_screen_kept: None,
            own_header: false,
            extension_resident: None,
            extension_action: None,
            extension_link: None,
            search_prompt: false,
            search_block_draft: None,
            search_completed: false,
            open_alerts: OpenAlerts::default(),
            extension_ticket: 0,
            extension_view: ViewSize::default(),
            hem: None,
            hem_ticket: 0,
            replay: None,
            replay_text_entry: TextEntry::default(),
            reference_visible: false,
            instruction_relocations: None,
            reference_return: None,
            reference_selected: 0,
            file_information: Vec::new(),
            assembly_seed: None,
            assembly_review: None,
            integer_review: None,
            block_transfer_review: None,
            block_import: None,
            patch_review: None,
            patch_export: None,
            copy_export: None,
            checksum_review: None,
            strings_review: None,
            strings_return: None,
            logical_review: None,
            calculator: None,
            calculator_last: 0,
            crypt_panel: None,
            crypt_settings: TransformSource::default(),
            crypt_changed_draft: false,
            analysis_visible: false,
            analysis_record_page: 0,
            analysis_selected: 0,
            analysis_return: None,
            analysis_resource_visible: false,
            analysis_resource_page: 0,
            analysis_resource_return: false,
            offsets_visible: false,
            annotations_visible: false,
            annotation_transfer: None,
            annotation_text_profile: None,
            annotation_names_file: None,
        }
    }

    pub(crate) fn error(&mut self, error: impl std::fmt::Display) {
        self.status = error.to_string();
        self.request_failed = true;
    }

    pub(crate) fn dirty(&self) -> bool {
        self.editor.document().is_dirty() || self.member_parent.as_ref().is_some_and(|p| p.dirty())
    }

    pub(crate) fn in_member(&self) -> bool {
        self.member_parent.is_some()
    }

    /// Finish the current edit transaction after the browser has materialized
    /// the exact logical bytes into its new in-memory source.
    pub(crate) fn complete_save(&mut self, source: S) {
        self.editor.complete_save(source);
        self.text_edit_encoding = None;
        self.text_character_target = None;
        self.text_patch = None;
        self.low_nibble = false;
        self.ascii_input = false;
        self.copy_export = None;
        self.patch_review = None;
        self.status =
            "Changes saved in this browser session; download a copy before closing".into();
    }

    /// Legacy fixed-length overwrite snapshot retained for focused tests.
    /// Browser downloads use the structural copy stream below.
    pub(crate) fn export(&mut self) -> Result<Vec<u8>, hiewbie_core::Error> {
        if self.replay.is_some() {
            return Err(hiewbie_core::Error::Analysis(
                "Finish or cancel the macro first".into(),
            ));
        }
        self.editor.dispatch(Command::Save)?;
        if self.editor.document().has_structural_edits() {
            return Err(hiewbie_core::Error::Analysis(
                "Use the structural patched-copy stream".into(),
            ));
        }
        let patches = self.editor.document().patches()?;
        let mut bytes = Vec::new();
        for patch in patches {
            bytes.extend_from_slice(&patch.offset.get().to_le_bytes());
            bytes.extend_from_slice(&(patch.bytes.len() as u32).to_le_bytes());
            bytes.extend_from_slice(&patch.bytes);
        }
        Ok(bytes)
    }

    pub(crate) fn request_screen(&mut self) -> bool {
        self.replay.is_none()
            && matches!(
                self.editor.dispatch(Command::ExportScreen),
                Ok(Effect::ExportScreen)
            )
    }

    /// Start a bounded logical-copy stream. Unchanged bytes remain source Blob
    /// slices in the browser; only replacement chunks cross WebAssembly memory.
    pub(crate) fn start_copy_export(&mut self) -> Result<u64, hiewbie_core::Error> {
        if self.replay.is_some() {
            return Err(hiewbie_core::Error::Analysis(
                "Finish or cancel the macro first".into(),
            ));
        }
        if !self.editor.is_editing() || !self.editor.document().is_dirty() {
            return Err(hiewbie_core::Error::Analysis(
                "Stage an edit before preparing a patched copy".into(),
            ));
        }
        let plan = PatchPlan::new(self.editor.document())?;
        let target_len = plan.target_len();
        self.copy_export = Some(CopyExport {
            plan,
            range: 0,
            source_at: 0,
            target_at: 0,
            replacement_at: 0,
        });
        Ok(target_len)
    }

    pub(crate) fn step_copy_export(&mut self) -> Result<CopyChunk, hiewbie_core::Error> {
        loop {
            let export = self.copy_export.as_mut().ok_or_else(|| {
                hiewbie_core::Error::Analysis("No patched-copy export is active".into())
            })?;
            export.plan.validate(self.editor.document())?;
            if let Some(range) = export.plan.ranges().get(export.range).copied() {
                if export.source_at < range.original.offset.get() {
                    let length = range.original.offset.get() - export.source_at;
                    if export.target_at.checked_add(length) != Some(range.current.offset.get()) {
                        return Err(hiewbie_core::Error::Analysis(
                            "Patched-copy plan has inconsistent source and target gaps".into(),
                        ));
                    }
                    let part = FileRange {
                        offset: FileOffset::new(export.source_at),
                        len: length,
                    };
                    export.source_at += length;
                    export.target_at += length;
                    return Ok(CopyChunk::Source(part));
                }
                if export.replacement_at < range.current.len {
                    if export.target_at != range.current.offset.get() + export.replacement_at {
                        return Err(hiewbie_core::Error::Analysis(
                            "Patched-copy replacement is out of target order".into(),
                        ));
                    }
                    let length = (range.current.len - export.replacement_at)
                        .min(MAX_READ_BYTES as u64) as usize;
                    let mut bytes = vec![0; length];
                    let offset =
                        FileOffset::new(range.current.offset.get() + export.replacement_at);
                    let read = self.editor.document_mut().read_at(offset, &mut bytes)?;
                    if read != length {
                        return Err(std::io::Error::new(
                            std::io::ErrorKind::UnexpectedEof,
                            "patched-copy bytes ended before the reviewed length",
                        )
                        .into());
                    }
                    export.replacement_at += length as u64;
                    export.target_at += length as u64;
                    return Ok(CopyChunk::Bytes(bytes));
                }
                export.source_at = range
                    .original
                    .offset
                    .get()
                    .checked_add(range.original.len)
                    .ok_or_else(|| {
                        hiewbie_core::Error::Analysis("Patched-copy source range overflowed".into())
                    })?;
                export.range += 1;
                export.replacement_at = 0;
                continue;
            }
            if export.source_at < export.plan.source_len() {
                let length = export.plan.source_len() - export.source_at;
                let part = FileRange {
                    offset: FileOffset::new(export.source_at),
                    len: length,
                };
                export.source_at += length;
                export.target_at = export.target_at.checked_add(length).ok_or_else(|| {
                    hiewbie_core::Error::Analysis("Patched-copy target length overflowed".into())
                })?;
                return Ok(CopyChunk::Source(part));
            }
            if export.target_at != export.plan.target_len() {
                return Err(hiewbie_core::Error::Analysis(
                    "Patched-copy output length differs from the reviewed document".into(),
                ));
            }
            self.copy_export = None;
            return Ok(CopyChunk::Complete);
        }
    }

    pub(crate) fn cancel_copy_export(&mut self) {
        self.copy_export = None;
    }

    pub(crate) fn start_patch_export(&mut self, ticket: u32) -> Result<(), hiewbie_core::Error> {
        let review = self.patch_review.as_ref().ok_or_else(|| {
            hiewbie_core::Error::Analysis("Open Pending patches before exporting".into())
        })?;
        if review.ticket != ticket {
            return Err(hiewbie_core::Error::Analysis(
                "Patch review ticket is stale".into(),
            ));
        }
        review.plan.validate(self.editor.document())?;
        if review.plan.ranges().is_empty() {
            return Err(hiewbie_core::Error::Analysis(
                "The document has no pending patch ranges".into(),
            ));
        }
        self.patch_export = Some(PatchExport {
            ticket,
            encoder: PatchEncoder::new(review.plan.clone()),
            progress: "Starting".into(),
        });
        self.status = "Preparing portable patch · Esc cancels".into();
        Ok(())
    }

    pub(crate) fn step_patch_export(&mut self) -> Result<(bool, Vec<u8>), hiewbie_core::Error> {
        let mut export = self.patch_export.take().ok_or_else(|| {
            hiewbie_core::Error::Analysis("No portable patch export is active".into())
        })?;
        let mut bytes = Vec::new();
        let progress = export
            .encoder
            .step(self.editor.document_mut(), &mut bytes)?;
        let complete = progress == PatchProgress::Complete;
        export.progress = match progress {
            PatchProgress::Progress {
                stage,
                completed,
                total,
            } => format!(
                "{} · {completed:X} / {total:X}",
                match stage {
                    PatchStage::SourceHash => "Source hash",
                    PatchStage::Preconditions => "Range precondition",
                    PatchStage::Replacement => "Replacement bytes",
                    PatchStage::TargetHash => "Target hash",
                }
            ),
            PatchProgress::Complete => "Complete".into(),
        };
        self.status = if complete {
            "Portable patch ready for download".into()
        } else {
            format!(
                "Preparing portable patch · {} · Esc cancels",
                export.progress
            )
        };
        if !complete {
            self.patch_export = Some(export);
        }
        Ok((complete, bytes))
    }

    pub(crate) fn cancel_patch_export(&mut self) {
        if self.patch_export.take().is_some() {
            self.status = "Portable patch export canceled".into();
        }
    }

    pub(crate) fn request(&mut self, request: Request) {
        // HIEW shows its open alerts before anything else, so no running
        // work holds them back and closing one changes nothing else.
        match request {
            Request::OpenAlerts => {
                self.request_failed = false;
                self.queue_open_alerts();
                return;
            }
            Request::OpenAlertClose { number } => {
                self.request_failed = false;
                self.close_open_alert(number);
                return;
            }
            _ => {}
        }
        match &request {
            Request::TextPatchStep { ticket }
                if self
                    .text_patch
                    .as_ref()
                    .is_none_or(|patch| patch.ticket != *ticket || !patch.is_preparing()) =>
            {
                return;
            }
            Request::TextPatchCancel { ticket }
                if self
                    .text_patch
                    .as_ref()
                    .is_none_or(|patch| patch.ticket != *ticket) =>
            {
                return;
            }
            _ => {}
        }
        match (&request, &self.text_index) {
            (Request::TextIndexStep { ticket }, index)
                if index.as_ref().is_none_or(|index| index.ticket != *ticket) =>
            {
                return;
            }
            (Request::TextIndexCancel, None) => return,
            _ => {}
        }
        // A resize and a restore of saved decisions can reach any session at
        // any time, so they leave its state and status alone.
        self.request_failed = false;
        self.extension_action = None;
        self.extension_link = None;
        self.search_prompt = false;
        self.assembly_seed = None;
        if self.text_index.is_some()
            && !matches!(
                request,
                Request::TextIndexStep { .. }
                    | Request::TextIndexCancel
                    | Request::Mode { .. }
                    | Request::Resize { .. }
                    | Request::ExtensionDecisionsRestore { .. }
            )
        {
            return;
        }
        if !matches!(
            request,
            Request::Resize { .. }
                | Request::ExtensionDecisionsRestore { .. }
                | Request::TextCharacterApply { .. }
                | Request::TextCharacterCancel { .. }
        ) {
            self.text_character_target = None;
        }
        if !matches!(
            request,
            Request::Resize { .. }
                | Request::ExtensionDecisionsRestore { .. }
                | Request::TextPatchStep { .. }
                | Request::TextPatchApply { .. }
                | Request::TextPatchCancel { .. }
        ) {
            self.text_patch = None;
        }
        if !matches!(
            request,
            Request::Resize { .. }
                | Request::ExtensionDecisionsRestore { .. }
                | Request::IntegerApply { .. }
        ) {
            self.integer_review = None;
        }
        if self.replay.is_some()
            && !matches!(
                request,
                Request::MacroStep
                    | Request::MacroCancel
                    | Request::Resize { .. }
                    | Request::ExtensionDecisionsRestore { .. }
            )
        {
            return;
        }
        // A running analysis owns the session until it finishes or the user
        // cancels it, as in the native editor.
        if self.extension_run.is_some()
            && !matches!(
                request,
                Request::ExtensionStep { .. }
                    | Request::ExtensionCancel
                    | Request::ExtensionRequestDecide { .. }
                    | Request::ExtensionRequestAnswer { .. }
                    | Request::ExtensionResidentClose
                    | Request::ExtensionResidentFocus { .. }
                    | Request::ExtensionResidentSize { .. }
                    | Request::Resize { .. }
                    | Request::ExtensionDecisionsRestore { .. }
            )
        {
            return;
        }
        if !matches!(
            request,
            Request::SearchStep
                | Request::FileSetSearchStep { .. }
                | Request::TextIndexStep { .. }
                | Request::TextPatchStep { .. }
                | Request::ReferenceStep
                | Request::BlockTransferStep { .. }
                | Request::BlockFillStep
                | Request::ChecksumStep { .. }
                | Request::CryptStep { .. }
                | Request::StringsStep { .. }
                | Request::MacroStep
                | Request::ExtensionStep { .. }
                | Request::ExtensionRequestAnswer { .. }
                | Request::Resize { .. }
                | Request::ExtensionDecisionsRestore { .. }
        ) {
            self.status.clear();
        }
        let may_need_text_context =
            matches!(request, Request::TextOptions { .. } | Request::SearchStep);
        let navigating = matches!(
            request,
            Request::Goto { .. }
                | Request::Move { .. }
                | Request::Point { .. }
                | Request::PointerSeek { .. }
                | Request::PointerScroll { .. }
        );
        if let Err(error) = self.apply(request) {
            if may_need_text_context {
                self.handle_text_index_error(error);
            } else {
                self.error(error);
            }
        } else if let Some(placement) = self.text_placement
            && (navigating
                || self.editor.mode() != ViewMode::Text
                || self.editor.is_editing()
                || self.editor.cursor() != placement.cursor)
        {
            self.text_placement = None;
        }
    }

    pub(crate) fn start_macro(&mut self, input: &[u8]) {
        if self.replay.is_some() {
            return;
        }
        match self.prepare_macro(input) {
            Ok(replay) => {
                self.replay = Some(replay);
                self.status = "Replaying macro · Esc cancels".into();
            }
            Err(error) => self.error(error),
        }
    }

    fn prepare_macro(&mut self, input: &[u8]) -> Result<ScriptPlayback, String> {
        if self.editor.is_editing() || self.editor.is_searching() {
            return Err("Finish the current edit or search before replaying the macro".into());
        }
        let script = CommandScript::decode(input)?;
        let commands = script.prepare()?;
        if script.read_only && !self.editor.is_read_only() {
            return Err("This macro requires a read-only editor".into());
        }
        for (index, command) in commands.iter().enumerate() {
            let unavailable = match support(command.id()) {
                Support::Unsupported(reason) => Some(reason),
                Support::Character => Some("Use the browser Write character dialog."),
                _ => None,
            };
            if let Some(reason) = unavailable {
                return Err(format!(
                    "command {} ({}): {reason}",
                    index + 1,
                    command.id()
                ));
            }
        }
        let start = script.start_commands(&mut self.editor, PlaybackStart::default())?;
        for (index, command) in start.iter().enumerate() {
            if let Support::Unsupported(reason) = support(command.id()) {
                return Err(format!(
                    "initial command {} ({}): {reason}",
                    index + 1,
                    command.id()
                ));
            }
        }
        for command in start {
            self.dispatch(command).map_err(|error| error.to_string())?;
        }
        self.replay_text_entry = TextEntry::default();
        Ok(ScriptPlayback::new(commands))
    }

    fn move_text_rows(&mut self, rows: i64) -> Result<(), hiewbie_core::Error> {
        let origin = if self.text_placement.is_some() {
            self.top
        } else {
            self.editor.cursor().get()
        };
        let options = self.active_text_options();
        let next = crate::text::move_rows(
            self.editor.document_mut(),
            origin,
            rows.signum() as i8,
            usize::try_from(rows.unsigned_abs()).unwrap_or(usize::MAX),
            self.columns.saturating_sub(1),
            options,
        )?;
        let last = self.editor.document().len().saturating_sub(1);
        self.editor.place_text_row(FileOffset::new(next.min(last)));
        self.top = next;
        Ok(())
    }

    fn play_command(&mut self, command: Command) -> Result<(), hiewbie_core::Error> {
        let before = (self.editor.mode(), self.editor.cursor());
        self.dispatch(command)?;
        let entered = before.0 != ViewMode::Text && self.editor.mode() == ViewMode::Text;
        let options = entered.then(|| self.active_text_options());
        let columns = self.columns.saturating_sub(1);
        self.replay_text_entry
            .follow(&mut self.editor, before, command, |editor, at| {
                let Some(options) = options else {
                    return Ok(at);
                };
                crate::text::align_row(editor.document_mut(), at.get(), columns, options)
                    .map(FileOffset::new)
            })?;
        if entered {
            self.top = self.editor.cursor().get();
        }
        Ok(())
    }

    fn step_macro(&mut self) {
        let Some(mut replay) = self.replay.take() else {
            return;
        };
        let step = replay.step(&mut self.editor).and_then(|step| match step {
            ScriptStep::Advance(command) => {
                self.play_command(command)
                    .map_err(|error| replay.error(error))?;
                Ok(false)
            }
            ScriptStep::Pending => Ok(false),
            ScriptStep::Finished => Ok(true),
        });
        match step {
            Ok(false) => {
                self.replay = Some(replay);
                self.status = "Replaying macro · Esc cancels".into();
            }
            Ok(true) => {
                self.status = format!("Replayed {} commands; source unchanged", replay.executed());
            }
            Err(error) => {
                replay.cancel(&mut self.editor);
                self.status = format!("{error}; earlier edits remain pending");
            }
        }
    }

    fn cancel_macro(&mut self) {
        if let Some(replay) = self.replay.take() {
            replay.cancel(&mut self.editor);
            self.status = "Macro canceled; earlier edits remain pending".into();
        }
    }

    fn apply(&mut self, request: Request) -> Result<(), hiewbie_core::Error> {
        let command = match request {
            Request::MacroStep => {
                self.step_macro();
                return Ok(());
            }
            Request::MacroCancel => {
                self.cancel_macro();
                return Ok(());
            }
            Request::ToggleInspector => {
                if self.editor.mode() != ViewMode::Text {
                    self.inspector_enabled = !self.inspector_enabled;
                }
                return Ok(());
            }
            Request::SetInstructionDescriptions { enabled } => {
                self.instruction_descriptions = enabled;
                return Ok(());
            }
            Request::FileInformation => {
                let mut rows = summary::rows(self.editor.document_mut());
                for (_, text) in &mut rows {
                    *text = printable_text(text).into_owned();
                }
                self.file_information = rows;
                return Ok(());
            }
            Request::CloseInstructionRelocations => {
                self.instruction_relocations = None;
                return Ok(());
            }
            Request::FollowInstructionRelocation { index } => {
                let selection = self
                    .instruction_relocations
                    .and_then(|query| self.editor.instruction_relocation_rows(query).nth(index))
                    .map(|row| row.selection)
                    .ok_or(hiewbie_core::Error::Unavailable(
                        "Select a current relocation record",
                    ))?;
                Command::GotoInstructionRelocation(selection)
            }
            Request::Named { id, arguments } => {
                let command = resolve_command(&id, &arguments)
                    .map_err(|error| hiewbie_core::Error::Analysis(error.to_string()))?;
                match support(command.id()) {
                    Support::Editor
                    | Support::Structural
                    | Support::Annotations
                    | Support::Addresses => {}
                    Support::Unsupported(reason) => {
                        return Err(hiewbie_core::Error::Analysis(reason.into()));
                    }
                    _ => {
                        return Err(hiewbie_core::Error::Analysis(
                            "Run this command through the browser dialog or download control."
                                .into(),
                        ));
                    }
                }
                command
            }
            Request::FillBlock { pattern } => {
                let pattern = parse_hex_text(&pattern).map_err(hiewbie_core::Error::InvalidHex)?;
                Command::FillBlock(hiewbie_core::BlockPattern::new(&pattern)?)
            }
            Request::AnnotationHide => {
                self.annotations_visible = false;
                return Ok(());
            }
            Request::AnnotationBookmarks { enabled } => return self.annotation_bookmarks(enabled),
            Request::CryptOpen {
                ticket,
                kind,
                draft,
            } => return self.crypt_open(ticket, &kind, draft),
            Request::CryptRun {
                ticket,
                draft,
                offset,
                length,
            } => return self.crypt_run(ticket, draft, &offset, &length),
            Request::CryptLoad { ticket, input } => return self.crypt_load(ticket, &input),
            Request::CryptStore { ticket, draft } => return self.crypt_store(ticket, draft),
            Request::CryptSaveSettings { ticket, draft } => {
                return self.crypt_save_settings(ticket, draft);
            }
            Request::CryptClear { ticket, program } => return self.crypt_clear(ticket, program),
            Request::CryptControl {
                ticket,
                command,
                source,
            } => {
                return self.crypt_control(ticket, command, source);
            }
            Request::CryptStep { ticket } => return self.crypt_step(ticket),
            Request::CryptApply { ticket } => return self.crypt_apply(ticket),
            Request::CryptCancel { close } => {
                self.crypt_cancel(close);
                return Ok(());
            }
            Request::BlockFillStep => return self.block_fill_step(),
            Request::BlockFillCancel => {
                self.editor.cancel_block_fill();
                self.status = "Block fill canceled".into();
                return Ok(());
            }
            Request::BlockImportReview {
                ticket,
                size,
                offset,
                length,
                insertion,
            } => {
                return self.block_import_review(ticket, size, &offset, &length, insertion);
            }
            Request::BlockImportCancel => {
                self.block_import = None;
                return Ok(());
            }
            Request::Resize { columns, rows } => {
                self.columns = usize::from(columns).clamp(28, 240);
                self.rows = usize::from(rows).clamp(1, 80);
                self.editor.set_decode_headers(self.columns > 100);
                self.code_page.clear();
                return Ok(());
            }
            Request::FileName { name } => {
                self.editor.set_file_name(&name);
                return Ok(());
            }
            Request::OpenAlerts => {
                self.queue_open_alerts();
                return Ok(());
            }
            Request::OpenAlertClose { number } => {
                self.close_open_alert(number);
                return Ok(());
            }
            Request::Mode { mode } => {
                let mode = match mode.as_str() {
                    "text" => ViewMode::Text,
                    "hex" => ViewMode::Hex,
                    "decode" => ViewMode::Code,
                    _ => return Err(hiewbie_core::Error::Analysis("invalid view mode".into())),
                };
                self.text_index = None;
                Command::SetMode(mode)
            }
            Request::Cycle => Command::CycleMode,
            Request::MarkBlock => Command::ToggleBlock,
            Request::RunExtension { index, arguments } => match self.extensions.entry(index) {
                Some(Entry::Operation { operation, .. }) => Command::RunExtension(operation),
                Some(Entry::Keys { .. }) => {
                    if let Some(message) = self.extensions.toggle_keys(index) {
                        self.status = message;
                    }
                    return Ok(());
                }
                Some(Entry::Analysis(manifest)) => {
                    let manifest = manifest.clone();
                    return self.start_extension(&manifest, arguments);
                }
                None => {
                    return Err(hiewbie_core::Error::Analysis(
                        "Extension is no longer available".into(),
                    ));
                }
            },
            Request::ConfigureDecoder { decoder } => return self.configure_decoder(&decoder),
            Request::RunExtensionCommand { id, arguments } => {
                return self.start_extension_command(&id, arguments);
            }
            Request::ExtensionStep { ticket, elapsed_ms } => {
                return self.step_extension(ticket, elapsed_ms);
            }
            Request::ExtensionCancel => {
                self.cancel_extension();
                return Ok(());
            }
            Request::ExtensionRequestDecide {
                ticket,
                allow,
                session,
                save,
            } => {
                let decision = if allow {
                    Decision::Allow
                } else {
                    Decision::Deny
                };
                let scope = extensions::decision_scope(session, save);
                return self.decide_extension_request(ticket, decision, scope);
            }
            Request::ExtensionRequestAnswer {
                ticket,
                number,
                outcome,
            } => {
                self.answer_extension_request(ticket, number, outcome);
                return Ok(());
            }
            Request::ExtensionFinding { ticket, index } => {
                return self.open_extension_finding(ticket, index);
            }
            Request::ExtensionViewRow {
                ticket,
                index,
                column,
            } => {
                return self.open_extension_view_row(ticket, index, column);
            }
            Request::ExtensionViewEvent {
                ticket,
                index,
                column,
                key,
            } => {
                return self.start_extension_view_event(ticket, index, column, &key, None);
            }
            Request::ExtensionViewValue {
                ticket,
                index,
                column,
                key,
                value,
            } => {
                let value = Some(value);
                return self.start_extension_view_event(ticket, index, column, &key, value);
            }
            Request::ExtensionViewSize {
                ticket,
                index,
                column,
                columns,
                rows,
            } => {
                let size = ViewSize {
                    columns: columns.max(1),
                    rows: rows.max(1),
                };
                return self.resize_extension_view(ticket, index, column, size);
            }
            Request::ExtensionResultsClose => {
                self.close_extension_results();
                return Ok(());
            }
            Request::ExtensionFormatView => return self.open_format_view(),
            Request::ExtensionScreen { ticket, event } => {
                return self.screen_event(ticket, event);
            }
            Request::ExtensionResidentClose => {
                self.close_resident_extension();
                return Ok(());
            }
            Request::ExtensionResidentFocus { focused } => {
                self.focus_resident_extension(focused);
                return Ok(());
            }
            Request::ExtensionResidentSize { columns, rows } => {
                self.resize_resident_extension(ViewSize {
                    columns: columns.max(1),
                    rows: rows.max(1),
                });
                return Ok(());
            }
            Request::ExtensionResidentSelect { row, column } => {
                self.select_resident_extension(row, column)?;
                return Ok(());
            }
            Request::ExtensionResidentAction { row, column, key } => {
                let mut characters = key.chars();
                let character = characters.next().ok_or_else(|| {
                    hiewbie_core::Error::Analysis("resident action needs one character".into())
                })?;
                if characters.next().is_some() {
                    return Err(hiewbie_core::Error::Analysis(
                        "resident action needs one character".into(),
                    ));
                }
                return self.resident_extension_action(row, column, character);
            }
            Request::ExtensionResidentOpen { row, column } => {
                return self.open_resident_extension_row(row, column);
            }
            Request::ExtensionApply {
                ticket,
                session,
                save,
            } => {
                return self
                    .apply_extension_edit(ticket, extensions::decision_scope(session, save));
            }
            Request::ExtensionForget { index } => return self.forget_extension(index),
            Request::ExtensionFollow { index } => return self.toggle_extension_follow(index),
            Request::ExtensionData { id, data } => return self.set_extension_data(&id, &data),
            Request::ExtensionDecisionsRestore { records } => {
                return self.restore_extension_decisions(&records);
            }
            Request::ExtensionKeep { ticket } => return self.keep_extension_findings(ticket),
            Request::ExtensionMark { ticket } => return self.toggle_extension_marks(ticket),
            Request::ExtensionDiscard {
                ticket,
                session,
                save,
            } => {
                return self
                    .discard_extension_edit(ticket, extensions::decision_scope(session, save));
            }
            Request::Boundary { end } => {
                let offset = if end { self.editor.document().len() } else { 0 };
                let text_top =
                    if end && self.editor.mode() == ViewMode::Text && !self.editor.is_editing() {
                        let options = self.active_text_options();
                        Some(crate::text::move_rows(
                            self.editor.document_mut(),
                            offset,
                            -1,
                            self.rows,
                            self.columns.saturating_sub(1),
                            options,
                        )?)
                    } else {
                        None
                    };
                // Goto clamps to the last byte in view and permits EOF in insert mode.
                self.dispatch(Command::Goto(FileOffset::new(offset)))?;
                self.editor.restart_search_at_boundary();
                if let Some(top) = text_top {
                    self.top = top;
                    self.text_placement = Some(TextPlacement {
                        cursor: self.editor.cursor(),
                        from_end: true,
                    });
                }
                return Ok(());
            }
            Request::Goto { input } => {
                self.capture_viewport();
                self.editor.goto_entry(&input)?;
                self.low_nibble = false;
                return Ok(());
            }
            Request::Point { hit, anchor } => return self.point(hit, anchor),
            Request::PointerEdit { hit } => {
                if self.editor.mode() != ViewMode::Hex
                    || self.editor.is_editing()
                    || hit.offset >= self.editor.document().len()
                    || self.assembly_review.is_some()
                    || self.reference_visible
                {
                    return Ok(());
                }
                self.point(hit, None)?;
                self.dispatch(Command::BeginEdit)?;
                return self.point(hit, None);
            }
            Request::PointerSeek { row } => return self.pointer_seek(row),
            Request::PointerScroll { hit, direction } => {
                return self.pointer_scroll(hit, direction);
            }
            Request::PointerReturn if !self.editor.is_editing() => Command::ReturnNavigation,
            Request::PointerReturn => return Ok(()),
            Request::Move {
                direction,
                row,
                page,
            } => {
                let direction = i64::from(direction.signum());
                if self.editor.mode() == ViewMode::Text && self.editor.is_editing() && !row && !page
                {
                    return self.dispatch(Command::Move(direction));
                }
                if self.editor.mode() == ViewMode::Text {
                    let count = if page { self.rows } else { 1 };
                    return self.dispatch(Command::MoveTextRows(direction * count as i64));
                } else if self.editor.mode() == ViewMode::Code {
                    if self.editor.is_editing() && !page {
                        if !row {
                            return self.dispatch(Command::Move(direction));
                        }
                        self.low_nibble = false;
                        if let Some(target) = self.neighbor_code_row(direction) {
                            let cursor = self.editor.cursor().get();
                            return self.dispatch(Command::Move(target as i64 - cursor as i64));
                        }
                    }
                    let count = if page { self.rows as i32 } else { 1 };
                    Command::MoveCode(direction as i32 * count)
                } else {
                    let count = if page {
                        self.rows * self.bytes_per_row()
                    } else if row {
                        self.bytes_per_row()
                    } else {
                        1
                    };
                    Command::Move(direction * count as i64)
                }
            }
            Request::Begin if self.editor.is_editing() => Command::RestoreByte,
            Request::Begin => Command::BeginEdit,
            Request::Discard => Command::DiscardEdit,
            Request::Undo => Command::Undo,
            Request::Redo => Command::Redo,
            Request::Restore => Command::RestoreByte,
            Request::RestorePrevious
                if self.editor.mode() != ViewMode::Text
                    && !self.typing_ascii()
                    && self.low_nibble =>
            {
                self.capture_viewport();
                self.editor.dispatch(Command::RestoreByte)?;
                self.low_nibble = false;
                return Ok(());
            }
            Request::RestorePrevious => Command::RestorePreviousByte,
            Request::InputColumn => {
                self.low_nibble = false;
                self.ascii_input = !self.ascii_input;
                return Ok(());
            }
            Request::InputNibble { low } => {
                if self.editor.is_editing()
                    && self.editor.mode() != ViewMode::Text
                    && !self.typing_ascii()
                {
                    self.low_nibble = low;
                }
                return Ok(());
            }
            Request::TextCharacterOpen { ticket } => {
                if self.text_edit_encoding.is_none() {
                    return Err(hiewbie_core::Error::Unavailable("Begin a Text edit first"));
                }
                self.text_character_target = Some(TextCharacterTarget {
                    ticket,
                    revision: self.editor.document().revision()?,
                });
                return Ok(());
            }
            Request::TextCharacterApply { ticket, input } => {
                if !self.text_character_target.as_ref().is_some_and(|target| {
                    target.ticket == ticket && target.revision.matches(self.editor.document())
                }) {
                    return Err(hiewbie_core::Error::Unavailable(
                        "The character target changed. Open Write character again.",
                    ));
                }
                self.write_text_character(input)?;
                self.text_character_target = None;
                return Ok(());
            }
            Request::TextCharacterCancel { ticket } => {
                if self
                    .text_character_target
                    .as_ref()
                    .is_some_and(|target| target.ticket == ticket)
                {
                    self.text_character_target = None;
                }
                return Ok(());
            }
            Request::TextPatchPrepare {
                ticket,
                offset,
                length,
                input,
            } => {
                return self.prepare_text_patch(ticket, &offset, &length, input);
            }
            Request::TextPatchStep { ticket } => {
                self.step_text_patch(ticket);
                return Ok(());
            }
            Request::TextPatchApply { ticket } => return self.apply_text_patch(ticket),
            Request::TextPatchCancel { .. } => {
                self.text_patch = None;
                return Ok(());
            }
            Request::Key { input }
                if self.editor.is_editing() && self.editor.mode() == ViewMode::Text =>
            {
                return self.write_text_character(self.extensions.typed(input));
            }
            Request::Key { input } if self.editor.is_editing() => {
                if self.typing_ascii() {
                    if !matches!(input, ' '..='~') {
                        return Ok(());
                    }
                    // The column shows bytes as CP437, so it takes the same.
                    let Some(byte) = encode_cp437(self.extensions.typed(input)) else {
                        return Err(hiewbie_core::Error::Unavailable(
                            "This character is no byte in Hex. Type it in Text.",
                        ));
                    };
                    if self.extends_file() {
                        self.append_byte(byte)?;
                        self.editor.dispatch(Command::GotoHexEof)?;
                        return Ok(());
                    }
                    Command::WriteByte(byte)
                } else {
                    let Some(digit) = input.to_digit(16) else {
                        return Ok(());
                    };
                    return self.type_digit(digit as u8);
                }
            }
            Request::Key { .. } => return Ok(()),
            Request::PasteBytes { text } => return self.paste_bytes(&text),
            Request::CopyBlock { characters } => {
                let bytes = self.editor.read_marked_block(CLIPBOARD_BLOCK_LIMIT)?;
                let (text, what) = if characters {
                    let text = bytes
                        .iter()
                        .map(|&byte| {
                            text_control_byte(char::from(byte))
                                .map_or_else(|| pc_glyph(byte), char::from)
                        })
                        .collect();
                    (text, "characters")
                } else {
                    (format_hex_text(&bytes), "hex digits")
                };
                self.clipboard = Some(text);
                self.status = format!("Copied {} bytes as {what}", bytes.len());
                return Ok(());
            }
            Request::Follow { label } => {
                let Some(index) = BRANCH_LABELS
                    .iter()
                    .position(|&byte| char::from(byte) == label)
                else {
                    return Ok(());
                };
                Command::FollowBranch(index + 1)
            }
            Request::ReturnBranch => Command::ReturnBranch,
            Request::Assembly { input } => {
                self.editor.dispatch(Command::OpenAssembly)?;
                let patch = self.editor.preview_assembly_patch(
                    &input,
                    0,
                    AssemblySpan::CurrentInstruction,
                    AssemblyPadding::Preserve,
                )?;
                self.editor.apply_assembly_patch(&patch)?;
                return Ok(());
            }
            Request::AssemblySeed { ticket } => {
                self.editor.dispatch(Command::OpenAssembly)?;
                let (_, instruction) = self.editor.assembly_site()?;
                self.assembly_seed = Some(AssemblySeed {
                    ticket,
                    source: instruction.text,
                });
                return Ok(());
            }
            Request::AssemblyReview {
                ticket,
                input,
                candidate,
                span,
                pad,
            } => {
                let mut view = AssemblyReviewFrame {
                    ticket,
                    ..AssemblyReviewFrame::default()
                };
                let patch =
                    match self.prepare_assembly_review(&mut view, &input, candidate, span, pad) {
                        Ok(patch) => Some(patch),
                        Err(error) => {
                            view.error = Some(error.to_string());
                            None
                        }
                    };
                self.assembly_review = Some(AssemblyReview { view, patch });
                return Ok(());
            }
            Request::AssemblyApply { ticket } => {
                let review = self
                    .assembly_review
                    .as_mut()
                    .filter(|review| review.view.ticket == ticket)
                    .ok_or(hiewbie_core::Error::Unavailable(
                        "Preview the instruction again",
                    ))?;
                let patch = review.patch.take().ok_or(hiewbie_core::Error::Unavailable(
                    "Preview the instruction again",
                ))?;
                review.view.comparison = None;
                match self.editor.apply_assembly_patch(&patch) {
                    Ok(()) => {
                        review.view.applied = true;
                        // Written between two row starts, it opens the page.
                        let start = patch.range().offset.get();
                        let end = start + patch.replacement().len() as u64;
                        review.view.more = end < self.editor.document().len();
                        if !self.code_page.contains(&start) {
                            self.code_page = vec![start];
                        }
                    }
                    Err(error) => review.view.error = Some(error.to_string()),
                }
                return Ok(());
            }
            Request::AssemblyCancel => {
                self.assembly_review = None;
                return Ok(());
            }
            Request::IntegerOpen {
                ticket,
                editor,
                big_endian,
            } => {
                let mut view = IntegerFrame {
                    ticket,
                    ..IntegerFrame::default()
                };
                let target = match self.prepare_integer(&mut view, editor, big_endian) {
                    Ok(target) => Some(target),
                    Err(error) => {
                        view.error = Some(error.to_string());
                        None
                    }
                };
                self.integer_review = Some(IntegerReview { view, target });
                return Ok(());
            }
            Request::IntegerApply { ticket, input } => {
                let review = self
                    .integer_review
                    .as_mut()
                    .filter(|review| review.view.ticket == ticket)
                    .ok_or(hiewbie_core::Error::Unavailable(
                        "Open the numeric field again",
                    ))?;
                let result = (|| {
                    let (target, _) = review
                        .target
                        .as_ref()
                        .filter(|(_, revision)| revision.matches(self.editor.document()))
                        .ok_or(hiewbie_core::Error::Unavailable(
                            "Open the numeric field again",
                        ))?;
                    if input.len() > 64 {
                        return Err(hiewbie_core::Error::Unavailable("Enter at most 64 bytes"));
                    }
                    let value = target.width.parse(&input)?;
                    let generation = self.editor.document().generation();
                    self.editor.dispatch(Command::WriteInteger {
                        target: *target,
                        value,
                    })?;
                    if self.editor.document().generation() != generation {
                        self.low_nibble = false;
                    }
                    Ok(())
                })();
                match result {
                    Ok(()) => {
                        review.target = None;
                        review.view.applied = true;
                        review.view.error = None;
                    }
                    Err(error) => review.view.error = Some(error.to_string()),
                }
                return Ok(());
            }
            Request::IntegerCancel => return Ok(()),
            Request::BlockTransferOpen {
                ticket,
                transfer,
                placement,
            } => {
                let transfer = match transfer.as_str() {
                    "copy" => BlockTransfer::Copy,
                    "move" => BlockTransfer::Move,
                    _ => {
                        return Err(hiewbie_core::Error::Analysis("Choose Copy or Move".into()));
                    }
                };
                let placement = match placement.as_str() {
                    "insert" => BlockPlacement::Insert,
                    "overwrite" => BlockPlacement::Overwrite,
                    _ => {
                        return Err(hiewbie_core::Error::Analysis(
                            "Choose Insert or Overwrite placement".into(),
                        ));
                    }
                };
                self.editor.start_block_transfer(transfer, placement)?;
                let position = self.editor.block_transfer_position();
                let no_op = position.is_none();
                let (checked, total) = position.unwrap_or((0, 0));
                self.block_transfer_review = Some(BlockTransferReview {
                    view: BlockTransferFrame {
                        ticket,
                        state: if no_op { "ready" } else { "scanning" },
                        transfer: if transfer == BlockTransfer::Copy {
                            "copy"
                        } else {
                            "move"
                        },
                        placement: if placement == BlockPlacement::Insert {
                            "insert"
                        } else {
                            "overwrite"
                        },
                        checked: checked.to_string(),
                        total: total.to_string(),
                        no_op,
                        ..BlockTransferFrame::default()
                    },
                });
                self.status = if no_op {
                    "Block transfer is a no-op; Apply preserves history".into()
                } else {
                    format!("Checking block transfer · {checked} / {total} bytes · Esc cancels")
                };
                return Ok(());
            }
            Request::BlockTransferStep { ticket } => {
                let review = self
                    .block_transfer_review
                    .as_ref()
                    .filter(|review| review.view.ticket == ticket)
                    .ok_or(hiewbie_core::Error::Unavailable(
                        "Start the block transfer again",
                    ))?;
                if review.view.state != "scanning" {
                    return Ok(());
                }
                let ready = self.editor.check_block_transfer()?;
                let (checked, total) = self.editor.block_transfer_position().ok_or(
                    hiewbie_core::Error::Unavailable("Start the block transfer again"),
                )?;
                let review = self
                    .block_transfer_review
                    .as_mut()
                    .expect("review retained");
                review.view.checked = checked.to_string();
                review.view.total = total.to_string();
                if ready {
                    review.view.state = "ready";
                    self.status = "Block transfer checked; Apply publishes one edit".into();
                } else {
                    self.status = format!(
                        "Checking block transfer · {checked} / {total} bytes · Esc cancels"
                    );
                }
                return Ok(());
            }
            Request::BlockTransferApply { ticket } => {
                let review = self
                    .block_transfer_review
                    .as_mut()
                    .filter(|review| review.view.ticket == ticket)
                    .ok_or(hiewbie_core::Error::Unavailable(
                        "Start the block transfer again",
                    ))?;
                if review.view.state != "ready" {
                    return Err(hiewbie_core::Error::Analysis(
                        "Wait for block validation to finish".into(),
                    ));
                }
                let changed = if review.view.no_op {
                    false
                } else {
                    self.editor.publish_block_transfer()?
                };
                review.view.state = "applied";
                review.view.applied = true;
                self.low_nibble = false;
                self.status = if changed {
                    "Block transfer staged as one undoable edit".into()
                } else {
                    "Block transfer made no change; history preserved".into()
                };
                return Ok(());
            }
            Request::BlockTransferCancel => {
                self.editor.cancel_block_transfer();
                self.block_transfer_review = None;
                self.status = "Block transfer canceled".into();
                return Ok(());
            }
            Request::PatchOpen { ticket } => {
                self.open_patch_review(ticket, 0)?;
                self.status = "Pending patch review".into();
                return Ok(());
            }
            Request::PatchTakeBack { ticket, index } => {
                let plan = self
                    .patch_review
                    .as_ref()
                    .filter(|review| review.ticket == ticket)
                    .map(|review| review.plan.clone())
                    .ok_or(hiewbie_core::Error::Unavailable(
                        "Open Pending patches again",
                    ))?;
                if index >= plan.ranges().len() {
                    return Err(hiewbie_core::Error::Analysis(
                        "No patch range at that index".into(),
                    ));
                }
                self.editor.take_back_changes(&plan, &[index].into())?;
                self.low_nibble = false;
                self.open_patch_review(ticket, index)?;
                self.status = "Took back 1 change. Ctrl+Z brings it again.".into();
                return Ok(());
            }
            Request::PatchReopen { ticket } => {
                let review = self
                    .patch_review
                    .as_mut()
                    .filter(|review| review.ticket == ticket)
                    .ok_or(hiewbie_core::Error::Unavailable(
                        "Open Pending patches again",
                    ))?;
                review.plan.validate(self.editor.document())?;
                review.visible = true;
                self.status = "Pending patch review".into();
                return Ok(());
            }
            Request::PatchSelect { ticket, index } => {
                let review = self
                    .patch_review
                    .as_mut()
                    .filter(|review| review.ticket == ticket)
                    .ok_or(hiewbie_core::Error::Unavailable(
                        "Open Pending patches again",
                    ))?;
                review.plan.validate(self.editor.document())?;
                if index >= review.plan.ranges().len() {
                    return Err(hiewbie_core::Error::Analysis(
                        "No patch range at that index".into(),
                    ));
                }
                review.selected = index;
                return Ok(());
            }
            Request::PatchNavigate { ticket, index } => {
                let (plan, target) = {
                    let review = self
                        .patch_review
                        .as_ref()
                        .filter(|review| review.ticket == ticket)
                        .ok_or(hiewbie_core::Error::Unavailable(
                            "Open Pending patches again",
                        ))?;
                    review.plan.validate(self.editor.document())?;
                    let range = review.plan.ranges().get(index).copied().ok_or_else(|| {
                        hiewbie_core::Error::Analysis("No patch range at that index".into())
                    })?;
                    let target = if range.current.len != 0 {
                        range.current.offset
                    } else if review.plan.target_len() == 0 {
                        FileOffset::new(0)
                    } else {
                        FileOffset::new(
                            range.current.offset.get().min(review.plan.target_len() - 1),
                        )
                    };
                    (review.plan.clone(), target)
                };
                plan.validate(self.editor.document())?;
                self.capture_viewport();
                self.editor.dispatch(Command::Goto(target))?;
                if let Some(review) = &mut self.patch_review {
                    review.selected = index;
                    review.visible = false;
                }
                self.status = "Ctrl+U returns to Pending patches".into();
                return Ok(());
            }
            Request::PatchHide => {
                if let Some(review) = &mut self.patch_review {
                    review.visible = false;
                }
                return Ok(());
            }
            Request::ChecksumOpen { ticket } => {
                self.editor.dispatch(Command::PreviewPeChecksum)?;
                let run = self.editor.begin_pe_checksum()?;
                let (scanned, total) = run.position();
                self.checksum_review = Some(ChecksumReview {
                    view: ChecksumFrame {
                        ticket,
                        state: "scanning",
                        scanned: scanned.to_string(),
                        total: total.to_string(),
                        read_only: self.editor.is_read_only(),
                        ..ChecksumFrame::default()
                    },
                    run: Some(run),
                    proposal: None,
                });
                self.status = format!("Calculating PE checksum · 0 / {total} bytes · Esc cancels");
                return Ok(());
            }
            Request::ChecksumStep { ticket } => {
                let review = self
                    .checksum_review
                    .as_mut()
                    .filter(|review| review.view.ticket == ticket)
                    .ok_or(hiewbie_core::Error::Unavailable(
                        "Start the checksum review again",
                    ))?;
                let Some(run) = review.run.take() else {
                    return Ok(());
                };
                match self.editor.step_pe_checksum(run) {
                    Ok(PeChecksumProgress::Pending(next)) => {
                        let (scanned, total) = next.position();
                        review.view.scanned = scanned.to_string();
                        review.view.total = total.to_string();
                        review.run = Some(next);
                        self.status = format!(
                            "Calculating PE checksum · {scanned} / {total} bytes · Esc cancels"
                        );
                    }
                    Ok(PeChecksumProgress::Ready(proposal)) => {
                        let stored = proposal.stored();
                        let proposed = proposal.proposed();
                        review.view.state = "ready";
                        review.view.scanned = proposal.length().to_string();
                        review.view.total = proposal.length().to_string();
                        review.view.format = Some(proposal.format().to_string());
                        review.view.offset =
                            Some(format!("{:016X}", proposal.range().offset.get()));
                        review.view.stored = Some(format!("{stored:08X}"));
                        review.view.proposed = Some(format!("{proposed:08X}"));
                        review.view.stored_bytes = Some(hex_bytes(&stored.to_le_bytes()));
                        review.view.proposed_bytes = Some(hex_bytes(&proposed.to_le_bytes()));
                        review.view.has_certificate = proposal.has_certificate();
                        review.proposal = Some(proposal);
                        self.status = "PE checksum review ready".into();
                    }
                    Err(error) => {
                        review.view.state = "error";
                        review.view.error = Some(error.to_string());
                        self.status = "PE checksum review failed".into();
                    }
                }
                return Ok(());
            }
            Request::ChecksumApply { ticket } => {
                let review = self
                    .checksum_review
                    .as_mut()
                    .filter(|review| review.view.ticket == ticket)
                    .ok_or(hiewbie_core::Error::Unavailable(
                        "Start the checksum review again",
                    ))?;
                let proposal = review
                    .proposal
                    .take()
                    .ok_or(hiewbie_core::Error::Unavailable(
                        "Wait for the checksum review",
                    ))?;
                match self.editor.apply_pe_checksum(&proposal) {
                    Ok(applied) => {
                        self.low_nibble = false;
                        review.view.applied = true;
                        review.view.error = None;
                        self.status = if applied {
                            "PE checksum staged · F9 saves the browser session"
                        } else {
                            "PE checksum is already current"
                        }
                        .into();
                    }
                    Err(error) => {
                        review.view.error = Some(error.to_string());
                        review.proposal = Some(proposal);
                    }
                }
                return Ok(());
            }
            Request::ChecksumCancel => {
                self.checksum_review = None;
                self.status = "PE checksum review canceled".into();
                return Ok(());
            }
            Request::StringsOpen {
                ticket,
                encoding,
                minimum,
                scope,
                policy,
                filter,
            } => {
                let encoding = match encoding.as_str() {
                    "ascii" => StringEncoding::Ascii,
                    "cp437" => StringEncoding::Cp437,
                    "cp866" => StringEncoding::Cp866,
                    "utf8" => StringEncoding::Utf8,
                    "utf16le" => StringEncoding::Utf16Le,
                    "utf16be" => StringEncoding::Utf16Be,
                    "A01" => StringEncoding::Hiew(HiewStringType::AsciiAndUnicode),
                    "A--" => StringEncoding::Hiew(HiewStringType::Ascii),
                    "-0-" => StringEncoding::Hiew(HiewStringType::Utf16Even),
                    "--1" => StringEncoding::Hiew(HiewStringType::Utf16Odd),
                    "-01" => StringEncoding::Hiew(HiewStringType::Utf16Both),
                    _ => StringEncoding::Native(hiewbie_core::encoding::resolve(&encoding).ok_or(
                        hiewbie_core::Error::InvalidPattern("choose a supported string encoding"),
                    )?),
                };
                let scope = match scope.as_str() {
                    "file" => StringScope::File,
                    "selection" => StringScope::Selection,
                    "image" => StringScope::Image,
                    _ => {
                        return Err(hiewbie_core::Error::InvalidPattern(
                            "choose File, Selection, or Image scope",
                        ));
                    }
                };
                let policy = match policy.as_str() {
                    "printable" => StringPolicy::Printable,
                    "alphanumeric" => StringPolicy::Alphanumeric,
                    _ => {
                        return Err(hiewbie_core::Error::InvalidPattern(
                            "choose Printable or Alphanumeric policy",
                        ));
                    }
                };
                let request = StringRequest {
                    encoding,
                    minimum,
                    scope,
                    policy,
                    filter,
                };
                self.editor.start_strings(&request)?;
                self.strings_review = Some(StringsReview {
                    ticket,
                    request,
                    visible: true,
                    selected: 0,
                });
                self.strings_return = None;
                self.status = "Collecting strings · Esc cancels".into();
                return Ok(());
            }
            Request::StringsStep { ticket } => {
                self.strings_review
                    .as_ref()
                    .filter(|review| review.ticket == ticket)
                    .ok_or(hiewbie_core::Error::Unavailable(
                        "Start string collection again",
                    ))?;
                let progress = self.editor.step_strings(32 * 1024)?;
                let scan = self
                    .editor
                    .strings()
                    .ok_or(hiewbie_core::Error::Unavailable(
                        "Start string collection again",
                    ))?;
                self.status = match progress {
                    StringProgress::Scanning => match scan.decoder_index_position() {
                        Some(position) => format!(
                            "Indexing string context · {:X} / {:X} · Esc cancels",
                            position.indexed_until, position.target
                        ),
                        None => format!(
                            "Collecting strings · {} / {} bytes · Esc cancels",
                            scan.scanned(),
                            scan.range().len
                        ),
                    },
                    StringProgress::More => {
                        "String page is full · open the next page to continue".into()
                    }
                    StringProgress::Complete => format!(
                        "String collection complete · {} rows on page {}",
                        scan.hits().len(),
                        scan.page()
                    ),
                };
                return Ok(());
            }
            Request::StringsPage { ticket, backward } => {
                self.strings_review
                    .as_ref()
                    .filter(|review| review.ticket == ticket)
                    .ok_or(hiewbie_core::Error::Unavailable(
                        "Start string collection again",
                    ))?;
                let changed = if backward {
                    self.editor.previous_string_page()?
                } else {
                    self.editor.next_string_page()?
                };
                if !changed {
                    return Err(hiewbie_core::Error::Unavailable(if backward {
                        "No previous retained string page"
                    } else {
                        "The current string page has no continuation"
                    }));
                }
                if let Some(review) = &mut self.strings_review {
                    review.selected = 0;
                }
                self.status = "Collecting string page · Esc cancels".into();
                return Ok(());
            }
            Request::StringsNavigate {
                ticket,
                index,
                references,
            } => {
                self.strings_review
                    .as_ref()
                    .filter(|review| review.ticket == ticket)
                    .ok_or(hiewbie_core::Error::Unavailable(
                        "Start string collection again",
                    ))?;
                if let Some(review) = &mut self.strings_review {
                    review.selected = index;
                }
                let mut origin = StringsReturn {
                    cursor: self.editor.cursor(),
                    mode: self.editor.mode(),
                    listing: self.editor.listing_mode(),
                    top: self.top,
                    horizontal: self.text_horizontal,
                    navigation_order: self.editor.navigation_order(),
                    reference_order: self.editor.navigation_order(),
                };
                let command = if references {
                    Command::FindStringReferences(index)
                } else {
                    Command::GotoString(index)
                };
                self.dispatch(command)?;
                let order = self.editor.navigation_order();
                origin.navigation_order = order;
                origin.reference_order = order;
                self.strings_return = Some(origin);
                if let Some(review) = &mut self.strings_review {
                    review.visible = false;
                }
                if references {
                    self.status = "Finding references to the selected string · Esc cancels".into();
                }
                return Ok(());
            }
            Request::StringsGoto { ticket, input } => {
                self.strings_review
                    .as_ref()
                    .filter(|review| review.ticket == ticket && review.visible)
                    .ok_or(hiewbie_core::Error::Unavailable(
                        "Start string collection again",
                    ))?;
                self.editor
                    .strings()
                    .ok_or(hiewbie_core::Error::Unavailable(
                        "The string collection is stale; collect again",
                    ))?;
                let mut origin = StringsReturn {
                    cursor: self.editor.cursor(),
                    mode: self.editor.mode(),
                    listing: self.editor.listing_mode(),
                    top: self.top,
                    horizontal: self.text_horizontal,
                    navigation_order: self.editor.navigation_order(),
                    reference_order: self.editor.navigation_order(),
                };
                self.capture_viewport();
                self.editor.goto_display_expression(&input)?;
                self.low_nibble = false;
                let order = self.editor.navigation_order();
                origin.navigation_order = order;
                origin.reference_order = order;
                self.strings_return = Some(origin);
                if let Some(review) = &mut self.strings_review {
                    review.visible = false;
                }
                return Ok(());
            }
            Request::StringsCancel => {
                self.editor.cancel_strings();
                self.strings_review = None;
                self.strings_return = None;
                self.status = "String collection canceled".into();
                return Ok(());
            }
            Request::LogicalOpen {
                ticket,
                index,
                role,
                token,
            } => {
                if self.editor.is_editing() {
                    return Err(hiewbie_core::Error::Unavailable(
                        "Finish or discard the current edit first",
                    ));
                }
                if token != self.analysis_token() {
                    return Err(hiewbie_core::Error::Analysis(
                        "The executable inspection selection is stale".into(),
                    ));
                }
                let source = match role.as_str() {
                    "default" | "target" => false,
                    "source" => true,
                    _ => {
                        return Err(hiewbie_core::Error::Analysis(
                            "Choose the logical source or destination".into(),
                        ));
                    }
                };
                self.editor.refresh_analysis();
                let image = self.editor.executable().ok_or_else(|| {
                    hiewbie_core::Error::Analysis("No executable logical view is available".into())
                })?;
                if role == "source" && image.logical_record(index).is_none() {
                    return Err(hiewbie_core::Error::Unavailable(
                        "The selected record has no logical source",
                    ));
                }
                if role == "target" && image.logical_target(index).is_none() {
                    return Err(hiewbie_core::Error::Unavailable(
                        "The selected record has no logical destination",
                    ));
                }
                let range = image.linear_range_at_record(index, source);
                let section = image.compressed_at_record(index, source);
                let focus = section.as_ref().map(|(_, offset)| *offset);
                let initial_page =
                    focus.map_or(0, |offset| offset.get() as usize / LOGICAL_PAGE_BYTES);
                let state = if let Some(reference) = range {
                    LogicalState::Decoding(LogicalJob::Range(
                        self.editor
                            .start_linear_range(reference)
                            .map_err(|error| hiewbie_core::Error::Analysis(error.to_string()))?,
                    ))
                } else if let Some((reference, _)) = section {
                    LogicalState::Decoding(LogicalJob::Section(
                        self.editor
                            .start_compressed_section(reference)
                            .map_err(|error| hiewbie_core::Error::Analysis(error.to_string()))?,
                    ))
                } else {
                    return Err(hiewbie_core::Error::Unavailable(
                        "The selected record has no supported logical view",
                    ));
                };
                self.analysis_selected = index;
                self.logical_review = Some(LogicalReview {
                    ticket,
                    record: index,
                    role,
                    focus,
                    page: initial_page,
                    state,
                });
                self.status = "Decoding read-only logical bytes · Esc cancels".into();
                return Ok(());
            }
            Request::LogicalStep { ticket } => {
                let review = self
                    .logical_review
                    .as_mut()
                    .filter(|review| review.ticket == ticket)
                    .ok_or(hiewbie_core::Error::Unavailable(
                        "Open the logical view again",
                    ))?;
                let state = std::mem::replace(
                    &mut review.state,
                    LogicalState::Failed("Logical decode was interrupted".into()),
                );
                let result = match state {
                    LogicalState::Decoding(LogicalJob::Section(mut job)) => {
                        match self.editor.step_compressed_section(&mut job) {
                            Ok(Some(view)) => Ok(LogicalState::Ready(LogicalReady::Section(view))),
                            Ok(None) => Ok(LogicalState::Decoding(LogicalJob::Section(job))),
                            Err(error) => Err(error.to_string()),
                        }
                    }
                    LogicalState::Decoding(LogicalJob::Range(mut job)) => {
                        match self.editor.step_linear_range(&mut job) {
                            Ok(Some(view)) => Ok(LogicalState::Ready(LogicalReady::Range(view))),
                            Ok(None) => Ok(LogicalState::Decoding(LogicalJob::Range(job))),
                            Err(error) => Err(error.to_string()),
                        }
                    }
                    state => Ok(state),
                };
                review.state = match result {
                    Ok(state) => state,
                    Err(error) => LogicalState::Failed(error),
                };
                self.status = match review.state {
                    LogicalState::Decoding(_) => {
                        "Decoding read-only logical bytes · Esc cancels".into()
                    }
                    LogicalState::Ready(_) => "Read-only logical view ready".into(),
                    LogicalState::Failed(_) => "Logical decode failed".into(),
                };
                return Ok(());
            }
            Request::LogicalPage { ticket, page } => {
                let review = self
                    .logical_review
                    .as_mut()
                    .filter(|review| review.ticket == ticket)
                    .ok_or(hiewbie_core::Error::Unavailable(
                        "Open the logical view again",
                    ))?;
                let len = match &review.state {
                    LogicalState::Ready(LogicalReady::Section(view)) => view.len(),
                    LogicalState::Ready(LogicalReady::Range(view)) => view.len(),
                    _ => {
                        return Err(hiewbie_core::Error::Unavailable(
                            "Wait for the logical decode",
                        ));
                    }
                };
                let pages = len.max(1).div_ceil(LOGICAL_PAGE_BYTES);
                if page >= pages {
                    return Err(hiewbie_core::Error::Unavailable(
                        "The logical page is outside the decoded view",
                    ));
                }
                review.page = page;
                return Ok(());
            }
            Request::LogicalNavigate {
                ticket,
                target,
                part,
            } => {
                let review = self
                    .logical_review
                    .as_ref()
                    .filter(|review| review.ticket == ticket)
                    .ok_or(hiewbie_core::Error::Unavailable(
                        "Open the logical view again",
                    ))?;
                let current = match &review.state {
                    LogicalState::Ready(LogicalReady::Section(view)) => {
                        self.editor.executable().is_some_and(|image| {
                            view.is_current(self.editor.document().generation(), image)
                        })
                    }
                    LogicalState::Ready(LogicalReady::Range(view)) => {
                        self.editor.executable().is_some_and(|image| {
                            view.is_current(self.editor.document().generation(), image)
                        })
                    }
                    _ => false,
                };
                if !current {
                    return Err(hiewbie_core::Error::Unavailable(
                        "The logical view is incomplete or stale; decode again",
                    ));
                }
                let range = match &review.state {
                    LogicalState::Ready(LogicalReady::Section(view)) => {
                        let source = view.source();
                        match target.as_str() {
                            "section-record" => Some(source.section_header),
                            "compression-record" => Some(source.compression_header),
                            "payload" => Some(source.payload),
                            _ => None,
                        }
                    }
                    LogicalState::Ready(LogicalReady::Range(view)) => {
                        let selected = part.and_then(|index| view.parts().get(index));
                        match (target.as_str(), selected) {
                            (
                                "part-record",
                                Some(hiewbie_core::formats::LinearRangePart {
                                    origin: LinearRangeOrigin::Page { record, .. },
                                    ..
                                }),
                            ) => Some(*record),
                            (
                                "part-record",
                                Some(hiewbie_core::formats::LinearRangePart {
                                    origin: LinearRangeOrigin::ZeroTail { object, .. },
                                    ..
                                }),
                            ) => Some(*object),
                            (
                                "part-raw",
                                Some(hiewbie_core::formats::LinearRangePart {
                                    backing: LinearRangeBacking::Stored(raw),
                                    ..
                                }),
                            ) => Some(*raw),
                            (
                                "part-raw",
                                Some(hiewbie_core::formats::LinearRangePart {
                                    backing: LinearRangeBacking::Packed(section),
                                    ..
                                }),
                            ) => Some(section.payload),
                            _ => None,
                        }
                    }
                    _ => None,
                }
                .ok_or(hiewbie_core::Error::Unavailable(
                    "The selected logical provenance has no stored bytes",
                ))?;
                let origin = (self.editor.cursor(), self.editor.mode());
                self.dispatch(Command::GotoFileTarget(range.offset))?;
                self.analysis_visible = false;
                self.analysis_return = Some(origin);
                self.logical_review = None;
                self.status = format!(
                    "Opened stored provenance {:016X}+{:X}",
                    range.offset.get(),
                    range.len
                );
                return Ok(());
            }
            Request::LogicalCancel => {
                self.logical_review = None;
                self.status = "Returned to executable inspection".into();
                return Ok(());
            }
            Request::Search {
                input,
                hex,
                backward,
                insensitive,
                alignment,
                encoding,
                block,
                count,
            } => {
                let request = if hex {
                    SearchRequest::hex(&HexSearchPattern::parse(&input)?)
                } else {
                    let query = TextQuery::Interactive {
                        alignment: alignment.into(),
                        encoding,
                    };
                    self.text_search_request(&input, insensitive, query)?
                };
                self.start_search(request, backward, block, count)?;
                self.status = "Searching · Esc cancels".into();
                return Ok(());
            }
            Request::SearchCount => {
                if !self.editor.start_last_search_count() {
                    self.search_prompt = true;
                }
                return Ok(());
            }
            Request::InstructionSearch {
                input,
                by_byte,
                backward,
                block,
                count,
            } => {
                self.editor.refresh_analysis();
                let mode = self.editor.decode_context().mode.ok_or_else(|| {
                    hiewbie_core::Error::Analysis("Select a decode profile first".into())
                })?;
                let request = self.editor.instruction_pattern_request(
                    &input,
                    mode,
                    if by_byte {
                        InstructionSearchStep::Byte
                    } else {
                        InstructionSearchStep::Command
                    },
                )?;
                self.start_search(request, backward, block, count)?;
                self.status = "Searching instructions · Esc cancels".into();
                return Ok(());
            }
            Request::SearchRepeat => {
                if !self.editor.is_editing() && !self.editor.is_searching() {
                    match self.editor.repeat_search() {
                        SearchRepeat::Started => {
                            self.center_text_hit =
                                self.editor.search_direction() == SearchDirection::Backward;
                            self.status = "Searching · Esc cancels".into();
                        }
                        // HIEW 8.63 opens Search when there is no query to repeat.
                        SearchRepeat::NoQuery => self.search_prompt = true,
                        SearchRepeat::AtLastRow => {
                            if let Some(hit) = self.editor.last_search_match() {
                                self.status = format!("Match at {:016X}", hit.offset.get());
                            }
                        }
                        SearchRepeat::Exhausted => {
                            self.status = "No further match; search does not wrap".into();
                        }
                    }
                }
                return Ok(());
            }
            Request::SearchReverse => {
                self.search_block_draft = None;
                let direction = self.editor.reverse_search_direction();
                self.status = format!(
                    "Search direction: {}",
                    match direction {
                        SearchDirection::Forward => "Forward",
                        SearchDirection::Backward => "Backward",
                    }
                );
                return Ok(());
            }
            Request::SearchDismiss { backward, block } => {
                if self.editor.is_editing() || self.editor.is_searching() {
                    return Err(hiewbie_core::Error::Unavailable(
                        "Finish the current edit or search first",
                    ));
                }
                let direction = if backward {
                    SearchDirection::Backward
                } else {
                    SearchDirection::Forward
                };
                self.editor.dismiss_search_prompt(direction, block)?;
                self.search_block_draft =
                    (self.editor.search_uses_block() != block).then_some(block);
                self.status = "Search dialog canceled".into();
                return Ok(());
            }
            Request::SearchDifferentByte => {
                if self.editor.is_searching() {
                    return Err(hiewbie_core::Error::Unavailable(
                        "Finish the current search first",
                    ));
                }
                self.capture_viewport();
                self.status = if self.editor.start_different_byte_search()? {
                    "Searching for a different byte · Esc cancels"
                } else {
                    "No different byte found"
                }
                .into();
                return Ok(());
            }
            Request::SearchStep => {
                let references = self.editor.is_searching_references();
                let different_byte = self.editor.is_searching_different_byte();
                let progress = self.editor.step_search(MAX_READ_BYTES)?;
                self.status = match progress {
                    Some(SearchProgress::Pending { next }) => {
                        if let Some(position) = self.editor.search_decoder_index_position() {
                            format!(
                                "Indexing search context · {:X} / {:X} · Esc cancels",
                                position.indexed_until, position.target
                            )
                        } else if let Some(bytes) =
                            self.editor.instruction_search_preparation_bytes_read()
                        {
                            format!("Preparing instruction mapping · {bytes} B read · Esc cancels")
                        } else {
                            self.editor
                                .reference_preparation_bytes_read()
                                .filter(|_| references)
                                .map_or_else(
                                    || format!("Searching {:016X} · Esc cancels", next.get()),
                                    |bytes| {
                                        format!(
                                            "Preparing references · {bytes} B read · Esc cancels"
                                        )
                                    },
                                )
                        }
                    }
                    Some(SearchProgress::Found(hit)) => {
                        self.position_search_hit(hit, !references && !different_byte)?;
                        if references && let Some(origin) = &mut self.strings_return {
                            origin.reference_order = self.editor.navigation_order();
                        }
                        if different_byte {
                            format!("Different byte at {:016X}", hit.get())
                        } else if references
                            && let Some(reference) = self.editor.reference_hit()
                            && let Some(record) = reference.kind.relocation_record()
                        {
                            format!(
                                "{} at {:016X} · record {:016X}",
                                reference.kind,
                                hit.get(),
                                record.offset.get(),
                            )
                        } else {
                            format!("Match at {:016X}", hit.get())
                        }
                    }
                    Some(SearchProgress::NotFound) if different_byte => {
                        self.position_search_hit(self.editor.cursor(), false)?;
                        "No different byte found".into()
                    }
                    Some(SearchProgress::NotFound) => "Target not found".into(),
                    Some(SearchProgress::Counted(total)) => format!("Total matches: {total}"),
                    Some(SearchProgress::DifferentByteMiss {
                        boundary: Some(boundary),
                    }) => format!("No different byte found · EOF {:016X}", boundary.get()),
                    Some(SearchProgress::DifferentByteMiss { boundary: None }) => {
                        "No different byte found".into()
                    }
                    None => return Ok(()),
                };
                // A worker turn can batch several steps before publishing.
                self.search_completed = !references
                    && !different_byte
                    && matches!(
                        progress,
                        Some(SearchProgress::Found(_) | SearchProgress::NotFound)
                    );
                return Ok(());
            }
            Request::FileSetSearchStart {
                ticket,
                input,
                hex,
                backward,
                insensitive,
            } => {
                return self.start_file_set_search(ticket, &input, hex, backward, insensitive);
            }
            Request::FileSetSearchStep { ticket } => {
                return self.step_file_set_search(ticket);
            }
            Request::FileSetSearchCancel { ticket } => {
                return self.cancel_file_set_search(ticket);
            }
            Request::FileSetNavigate {
                ticket,
                generation,
                offset,
                original,
            } => {
                return self.navigate_file_set_hit(ticket, &generation, &offset, &original);
            }
            Request::FileSetReplace {
                ticket,
                generation,
                replacement,
                hex,
                replacements,
            } => {
                return self.apply_file_set_replacements(
                    ticket,
                    &generation,
                    &replacement,
                    hex,
                    replacements,
                );
            }
            Request::ReferenceStep => {
                if self.reference_visible
                    && self
                        .editor
                        .reference_list()
                        .is_some_and(|list| list.progress() == ReferenceListProgress::Scanning)
                    && let Err(error) = self.editor.step_reference_list(4096)
                {
                    self.editor.dispatch(Command::CloseReferenceList)?;
                    self.reference_visible = false;
                    return Err(error);
                }
                return Ok(());
            }
            Request::ReferenceOpen {
                scope,
                bytewise,
                raw_pointers,
            } => {
                let scope = match scope.as_str() {
                    "image" => ReferenceScope::Image,
                    "selection" => ReferenceScope::Selection,
                    "region" => ReferenceScope::Region,
                    _ => {
                        return Err(hiewbie_core::Error::Analysis(
                            "Choose File/Image, Region, or Selection".into(),
                        ));
                    }
                };
                self.capture_viewport();
                let effect = self.editor.open_reference_list_with_alignment(
                    scope,
                    raw_pointers,
                    bytewise,
                )?;
                debug_assert_eq!(effect, Effect::OpenReferenceList);
                self.reference_visible = true;
                self.reference_return = None;
                self.reference_selected = 0;
                return Ok(());
            }
            Request::SearchCancel
                if let Some((total, reached)) = self.editor.running_search_count() =>
            {
                self.editor.cancel_search();
                self.status = format!(
                    "Count stopped at {:016X} · {total} matches so far",
                    reached.get()
                );
                return Ok(());
            }
            Request::SearchCancel => {
                self.editor.interrupt_search();
                self.status = "Search canceled".into();
                return Ok(());
            }
            Request::TextOptions {
                encoding,
                line_feed,
                wrap,
                tabs,
            } => {
                if self.editor.is_searching() {
                    return Err(hiewbie_core::Error::Unavailable(
                        "Finish or cancel the active search before changing Text presentation",
                    ));
                }
                if self.editor.mode() != ViewMode::Text || self.editor.is_editing() {
                    return Err(hiewbie_core::Error::Unavailable("Available in Text view"));
                }
                self.text_options = TextOptions {
                    encoding,
                    line_feed,
                    wrap,
                    tabs,
                };
                self.text_horizontal = 0;
                let cursor = self.editor.cursor().get();
                self.top = crate::text::align_row(
                    self.editor.document_mut(),
                    cursor,
                    self.columns.saturating_sub(1),
                    self.text_options,
                )?;
                return Ok(());
            }
            Request::TextDetect { selection } => {
                return self.detect_text_encoding(selection);
            }
            Request::TextIndexStep { ticket } => return self.step_text_index(ticket),
            Request::TextIndexCancel => {
                if self.text_index.take().is_some() {
                    self.dispatch(Command::SetMode(ViewMode::Hex))?;
                    self.status = "Text indexing canceled · Showing raw bytes".into();
                }
                return Ok(());
            }
            Request::TextHorizontal { direction } => {
                if self.editor.mode() == ViewMode::Text && !self.text_options.wrap {
                    if direction < 0 {
                        self.text_horizontal = self.text_horizontal.saturating_sub(20);
                    } else {
                        self.text_horizontal = (self.text_horizontal + 20).min(511);
                    }
                }
                return Ok(());
            }
            Request::Calculate {
                ticket,
                input,
                checked,
            } => {
                let result = if checked {
                    self.editor.calculate_checked(&input, self.calculator_last)
                } else {
                    self.editor.calculate(&input, self.calculator_last)
                };
                if let Ok(value) = result {
                    self.calculator_last = value;
                }
                self.calculator = Some(match result {
                    Ok(value) => CalculatorFrame {
                        ticket,
                        input,
                        checked,
                        value: Some(format!("{value:016X} · {}t", value as i64)),
                        ..CalculatorFrame::default()
                    },
                    Err(error) => CalculatorFrame {
                        ticket,
                        input,
                        checked,
                        error_column: error.expression_offset().map(|column| column + 1),
                        error: Some(error.to_string()),
                        ..CalculatorFrame::default()
                    },
                });
                return Ok(());
            }
            Request::Inspect {
                visible,
                record_page,
            } => {
                self.analysis_visible = visible;
                if let Some(page) = record_page {
                    self.analysis_record_page = page;
                    self.analysis_selected = page.saturating_mul(64);
                }
                if !visible {
                    self.analysis_return = None;
                    self.analysis_resource_visible = false;
                    self.analysis_resource_return = false;
                }
                return Ok(());
            }
            Request::InspectResources { visible, page } => {
                if !self.analysis_visible {
                    return Err(hiewbie_core::Error::Unavailable(
                        "Open executable inspection first",
                    ));
                }
                self.analysis_resource_visible = visible;
                if let Some(page) = page {
                    self.analysis_resource_page = page;
                }
                return Ok(());
            }
            Request::InspectNavigate {
                index,
                target,
                token,
                resource,
            } => {
                if token != self.analysis_token() {
                    return Err(hiewbie_core::Error::Analysis(
                        "The executable inspection selection is stale".into(),
                    ));
                }
                let origin = (self.editor.cursor(), self.editor.mode());
                let reference = self
                    .editor
                    .executable()
                    .and_then(|image| image.structure_ref(index))
                    .ok_or_else(|| {
                        hiewbie_core::Error::Analysis(
                            "The selected structure is stale or unavailable".into(),
                        )
                    })?;
                let command = if target {
                    Command::GotoStructureInHex(reference)
                } else {
                    Command::GotoStructureRecord(reference)
                };
                self.analysis_selected = index;
                self.dispatch(command)?;
                self.analysis_visible = false;
                self.analysis_resource_return = resource;
                self.analysis_resource_visible = false;
                self.analysis_return = Some(origin);
                return Ok(());
            }
            Request::OffsetTable { visible } => {
                self.offsets_visible = visible;
                return Ok(());
            }
            Request::OffsetNavigate {
                width,
                order,
                relative,
                decode,
            } => {
                let width = match width.as_str() {
                    "byte" => IntegerWidth::Byte,
                    "word" => IntegerWidth::Word,
                    "dword" => IntegerWidth::Dword,
                    "qword" => IntegerWidth::Qword,
                    _ => {
                        return Err(hiewbie_core::Error::Analysis("Unknown offset width".into()));
                    }
                };
                let source = self.editor.cursor();
                let order = match order.as_str() {
                    "little" => Endian::Little,
                    "big" => Endian::Big,
                    _ => return Err(hiewbie_core::Error::Analysis("Unknown byte order".into())),
                };
                let target = if relative {
                    CursorOffsetTarget::Relative { width, order }
                } else {
                    CursorOffsetTarget::Absolute {
                        width,
                        mode: if decode {
                            ViewMode::Code
                        } else {
                            ViewMode::Hex
                        },
                    }
                };
                self.offsets_visible = false;
                return self.dispatch(Command::FollowCursorOffset { source, target });
            }
            Request::Bookmark { operation, slot } => {
                let selected = || {
                    slot.filter(|slot| (1..=8).contains(slot)).ok_or_else(|| {
                        hiewbie_core::Error::Analysis("Bookmark slot must be 1 through 8".into())
                    })
                };
                let command = match operation.as_str() {
                    "store" => Command::Bookmark(BookmarkCommand::Store(BookmarkViewport {
                        top: FileOffset::new(self.top.min(self.editor.cursor().get())),
                        column: if self.editor.mode() == ViewMode::Text {
                            self.text_horizontal as u16
                        } else {
                            0
                        },
                    })),
                    "select" => Command::Bookmark(BookmarkCommand::Select(selected()?)),
                    "recall" => Command::Bookmark(BookmarkCommand::Recall),
                    "delete" => {
                        // An empty selection leaves the old slot current. Never
                        // let a deletion fall through to that unrelated slot.
                        let number = selected()?;
                        if self.editor.bookmark_marks()[usize::from(number - 1)]
                            == BookmarkMark::Empty
                        {
                            return Ok(());
                        }
                        self.dispatch(Command::Bookmark(BookmarkCommand::Select(number)))?;
                        Command::Bookmark(BookmarkCommand::Delete)
                    }
                    "clear" => Command::Bookmark(BookmarkCommand::Clear),
                    _ => {
                        return Err(hiewbie_core::Error::Analysis(
                            "Unknown bookmark operation".into(),
                        ));
                    }
                };
                return self.dispatch(command);
            }
        };
        self.dispatch(command)
    }

    fn start_file_set_search(
        &mut self,
        ticket: u32,
        input: &str,
        hex: bool,
        backward: bool,
        insensitive: bool,
    ) -> Result<(), hiewbie_core::Error> {
        if self.editor.is_searching() {
            return Err(hiewbie_core::Error::Unavailable(
                "Finish or cancel the interactive search first",
            ));
        }
        let mut request = if hex {
            SearchRequest::hex(&HexSearchPattern::parse(input)?)
        } else {
            self.text_search_request(input, insensitive, TextQuery::FileSet)?
        };
        if backward {
            request.direction = SearchDirection::Backward;
        }
        let generation = self.editor.document().generation();
        let stream = SearchStream::new(request, self.editor.document().len(), generation);
        let match_len = stream.match_len();
        if match_len > MAX_READ_BYTES as u64 {
            return Err(hiewbie_core::Error::LimitExceeded {
                resource: "file-set search match bytes",
                limit: MAX_READ_BYTES,
            });
        }
        self.file_set_replace = None;
        self.file_set_search = Some(FileSetSearch {
            ticket,
            generation,
            stream: Some(stream),
            stateful_text: match_len == 0,
            hits: 0,
            frame: FileSetSearchFrame {
                ticket,
                generation: generation.to_string(),
                state: "searching",
                hits: 0,
                next: Some("0".into()),
                hit: None,
            },
        });
        self.status = "Searching reviewed browser file set · Esc cancels".into();
        Ok(())
    }

    fn step_file_set_search(&mut self, ticket: u32) -> Result<(), hiewbie_core::Error> {
        let mut search = self
            .file_set_search
            .take()
            .ok_or_else(|| hiewbie_core::Error::Analysis("No file-set search is active".into()))?;
        if search.ticket != ticket {
            self.file_set_search = Some(search);
            return Err(hiewbie_core::Error::Analysis(
                "File-set search ticket is stale".into(),
            ));
        }
        let Some(stream) = search.stream.as_mut() else {
            self.file_set_search = Some(search);
            return Ok(());
        };
        let progress = match stream.step(self.editor.document_mut(), MAX_READ_BYTES) {
            Ok(progress) => progress,
            Err(error) => {
                search.stream = None;
                search.frame.state = "failed";
                search.frame.next = None;
                search.frame.hit = None;
                self.file_set_search = Some(search);
                return Err(error);
            }
        };
        match progress {
            SearchProgress::Pending { next } => {
                search.frame.state = "searching";
                search.frame.next = Some(next.get().to_string());
                search.frame.hit = None;
                self.status = format!("Searching reviewed file · {:016X}", next.get());
            }
            SearchProgress::Found(offset) => {
                if search.hits == MAX_FILE_SET_HITS {
                    search.stream = None;
                    search.frame.state = "partial";
                    search.frame.next = None;
                    search.frame.hit = None;
                    self.status =
                        format!("File-set search retained the first {MAX_FILE_SET_HITS} matches");
                } else {
                    let range = stream.last_match_range().ok_or_else(|| {
                        hiewbie_core::Error::Analysis(
                            "File-set search did not report its match range".into(),
                        )
                    })?;
                    let length = usize::try_from(range.len).map_err(|_| {
                        hiewbie_core::Error::LimitExceeded {
                            resource: "file-set search match bytes",
                            limit: MAX_READ_BYTES,
                        }
                    })?;
                    if length > MAX_READ_BYTES {
                        return Err(hiewbie_core::Error::LimitExceeded {
                            resource: "file-set search match bytes",
                            limit: MAX_READ_BYTES,
                        });
                    }
                    let mut original = vec![0; length];
                    let read = self.editor.document_mut().read_at(offset, &mut original)?;
                    if read != length {
                        search.stream = None;
                        search.frame.state = "failed";
                        search.frame.next = None;
                        search.frame.hit = None;
                        self.file_set_search = Some(search);
                        return Err(hiewbie_core::Error::Analysis(
                            "File-set match no longer has its complete source bytes".into(),
                        ));
                    }
                    search.hits += 1;
                    search.frame.state = "match";
                    search.frame.hits = search.hits;
                    search.frame.next = None;
                    search.frame.hit = Some(FileSetHitFrame {
                        offset: offset.get().to_string(),
                        display_offset: format!("{:016X}", offset.get()),
                        length: range.len.to_string(),
                        original,
                    });
                    self.status = format!("File-set match at {:016X}", offset.get());
                }
            }
            SearchProgress::NotFound => {
                search.stream = None;
                search.frame.state = "complete";
                search.frame.next = None;
                search.frame.hit = None;
                self.status = format!("File-set search complete · {} matches", search.hits);
            }
            SearchProgress::Counted(_) | SearchProgress::DifferentByteMiss { .. } => {
                search.stream = None;
                search.frame.state = "failed";
                search.frame.next = None;
                search.frame.hit = None;
                self.file_set_search = Some(search);
                return Err(hiewbie_core::Error::Analysis(
                    "Different-byte search is not a file-set query".into(),
                ));
            }
        }
        self.file_set_search = Some(search);
        Ok(())
    }

    fn cancel_file_set_search(&mut self, ticket: u32) -> Result<(), hiewbie_core::Error> {
        let search = self
            .file_set_search
            .as_mut()
            .ok_or_else(|| hiewbie_core::Error::Analysis("No file-set search is active".into()))?;
        if search.ticket != ticket {
            return Err(hiewbie_core::Error::Analysis(
                "File-set search ticket is stale".into(),
            ));
        }
        search.stream = None;
        search.frame.state = "canceled";
        search.frame.next = None;
        search.frame.hit = None;
        self.status = format!(
            "File-set search canceled · {} matches retained",
            search.hits
        );
        Ok(())
    }

    fn verify_file_set_bytes(
        &mut self,
        offset: FileOffset,
        expected: &[u8],
    ) -> Result<(), hiewbie_core::Error> {
        if expected.is_empty() || expected.len() > MAX_READ_BYTES {
            return Err(hiewbie_core::Error::LimitExceeded {
                resource: "file-set source precondition bytes",
                limit: MAX_READ_BYTES,
            });
        }
        let mut actual = vec![0; expected.len()];
        let read = self.editor.document_mut().read_at(offset, &mut actual)?;
        if read != expected.len() || actual != expected {
            return Err(hiewbie_core::Error::Analysis(format!(
                "File-set source changed at {:016X}; review the search results again",
                offset.get()
            )));
        }
        Ok(())
    }

    fn navigate_file_set_hit(
        &mut self,
        ticket: u32,
        generation: &str,
        offset: &str,
        original: &[u8],
    ) -> Result<(), hiewbie_core::Error> {
        let search = self.file_set_search.as_ref().ok_or_else(|| {
            hiewbie_core::Error::Analysis("Review a file-set search first".into())
        })?;
        if search.ticket != ticket {
            return Err(hiewbie_core::Error::Analysis(
                "File-set search ticket is stale".into(),
            ));
        }
        let generation = parse_file_set_number(generation, "generation")?;
        if generation != search.generation || generation != self.editor.document().generation() {
            return Err(hiewbie_core::Error::Analysis(
                "File-set result is stale; search the selected files again".into(),
            ));
        }
        let offset = FileOffset::new(parse_file_set_number(offset, "offset")?);
        self.verify_file_set_bytes(offset, original)?;
        self.dispatch(Command::GotoFileTarget(offset))?;
        self.status = format!("Opened reviewed file-set match at {:016X}", offset.get());
        Ok(())
    }

    fn file_set_replacement_bytes(
        &mut self,
        input: &str,
        hex: bool,
    ) -> Result<Vec<u8>, hiewbie_core::Error> {
        if hex {
            if input.trim().is_empty() {
                return Ok(Vec::new());
            }
            return parse_hex_text(input).map_err(hiewbie_core::Error::InvalidHex);
        }
        let encoding =
            crate::text::resolved_encoding(self.text_options, self.editor.document_mut())?;
        match encoding {
            TextEncoding::Auto => unreachable!("resolved text encoding cannot be automatic"),
            TextEncoding::Native(id) => {
                if id.is_stateful() {
                    return Err(hiewbie_core::Error::Unavailable(
                        "Stateful text replacements require a checked patch; use Hex for raw byte replacements",
                    ));
                }
                let id = hiewbie_core::encoding::decoder_at(self.editor.document_mut(), id, 0)?
                    .resolved_encoding();
                hiewbie_core::encoding::encode(id, input)
                    .map_err(|error| hiewbie_core::Error::Analysis(error.to_string()))
            }
            TextEncoding::Utf8 => Ok(input.as_bytes().to_vec()),
            TextEncoding::Utf16Le | TextEncoding::Utf16Be => Ok(input
                .encode_utf16()
                .flat_map(|word| {
                    if encoding == TextEncoding::Utf16Le {
                        word.to_le_bytes()
                    } else {
                        word.to_be_bytes()
                    }
                })
                .collect()),
            TextEncoding::Cp437 => input
                .chars()
                .map(|character| {
                    encode_cp437(character).ok_or(hiewbie_core::Error::InvalidPattern(
                        "the replacement contains a character outside CP437",
                    ))
                })
                .collect(),
            TextEncoding::Cp866 => {
                let id = hiewbie_core::encoding::resolve("cp866")
                    .ok_or(hiewbie_core::Error::InvalidPattern("CP866 is unavailable"))?;
                hiewbie_core::encoding::encode(id, input)
                    .map_err(|error| hiewbie_core::Error::Analysis(error.to_string()))
            }
        }
    }

    fn apply_file_set_replacements(
        &mut self,
        ticket: u32,
        generation: &str,
        replacement: &str,
        hex: bool,
        inputs: Vec<FileSetReplacementInput>,
    ) -> Result<(), hiewbie_core::Error> {
        if self
            .file_set_replace
            .as_ref()
            .is_some_and(|frame| frame.ticket == ticket)
        {
            return Err(hiewbie_core::Error::Analysis(
                "This file-set replacement ticket was already applied".into(),
            ));
        }
        let search = self.file_set_search.as_ref().ok_or_else(|| {
            hiewbie_core::Error::Analysis("Review a file-set search first".into())
        })?;
        if search.ticket != ticket {
            return Err(hiewbie_core::Error::Analysis(
                "File-set search ticket is stale".into(),
            ));
        }
        if search.stateful_text {
            return Err(hiewbie_core::Error::Unavailable(
                "ISO-2022-JP search results require a checked text patch",
            ));
        }
        let generation = parse_file_set_number(generation, "generation")?;
        if generation != search.generation || generation != self.editor.document().generation() {
            return Err(hiewbie_core::Error::Analysis(
                "File-set replacement plan is stale; search and review it again".into(),
            ));
        }
        if inputs.is_empty() {
            return Err(hiewbie_core::Error::Analysis(
                "Select at least one reviewed replacement".into(),
            ));
        }
        if inputs.len() > MAX_FILE_SET_REPLACEMENTS {
            return Err(hiewbie_core::Error::LimitExceeded {
                resource: "file-set replacement count",
                limit: MAX_FILE_SET_REPLACEMENTS,
            });
        }
        let replacement = self.file_set_replacement_bytes(replacement, hex)?;
        let mut bytes = 0usize;
        let mut replacements = Vec::with_capacity(inputs.len());
        for input in inputs {
            bytes = bytes
                .checked_add(input.original.len())
                .and_then(|total| total.checked_add(replacement.len()))
                .ok_or(hiewbie_core::Error::LimitExceeded {
                    resource: "file-set replacement bytes",
                    limit: MAX_FILE_SET_REPLACEMENT_BYTES,
                })?;
            if bytes > MAX_FILE_SET_REPLACEMENT_BYTES {
                return Err(hiewbie_core::Error::LimitExceeded {
                    resource: "file-set replacement bytes",
                    limit: MAX_FILE_SET_REPLACEMENT_BYTES,
                });
            }
            let offset = FileOffset::new(parse_file_set_number(&input.offset, "offset")?);
            self.verify_file_set_bytes(offset, &input.original)?;
            replacements.push(LiteralReplacement {
                offset,
                removed: input.original.len() as u64,
                bytes: replacement.clone(),
            });
        }
        let began = !self.editor.is_editing();
        if began {
            self.dispatch(Command::BeginEdit)?;
        }
        let changed = match self.editor.replace_many_literal(&replacements) {
            Ok(changed) => changed,
            Err(error) => {
                if began {
                    let _ = self.dispatch(Command::DiscardEdit);
                }
                return Err(error);
            }
        };
        let generation = self.editor.document().generation().to_string();
        self.file_set_replace = Some(FileSetReplaceFrame {
            ticket,
            generation,
            state: if changed { "applied" } else { "unchanged" },
            replacements: replacements.len(),
        });
        self.status = if changed {
            format!(
                "Applied {} reviewed replacements; download the patched copy",
                replacements.len()
            )
        } else {
            "Reviewed replacements already match the current bytes".into()
        };
        Ok(())
    }

    fn start_search(
        &mut self,
        mut request: SearchRequest,
        backward: bool,
        block: bool,
        count: bool,
    ) -> Result<(), hiewbie_core::Error> {
        if backward {
            request.direction = SearchDirection::Backward;
        }
        if block {
            let range = self
                .editor
                .block_selection()
                .filter(|selection| !selection.is_marking)
                .ok_or(hiewbie_core::Error::Block("Mark a block with * first"))?
                .range;
            let end = range
                .end()
                .map_err(|error| hiewbie_core::Error::Analysis(error.to_string()))?;
            request.scope = Some(range.offset..end);
        }
        if count {
            self.editor.start_search_count(request);
            return Ok(());
        }
        self.search_block_draft = None;
        self.search_completed = false;
        // The browser keeps the physical last byte selected on Ctrl+End.
        // A fresh Text scan uses the visible page or EOF, independently of repeat.
        let from_end = self
            .text_placement
            .is_some_and(|placement| placement.from_end);
        self.center_text_hit = from_end && backward;
        let origin = if from_end {
            FileOffset::new(if backward {
                self.editor.document().len()
            } else {
                self.top
            })
        } else {
            self.editor.cursor()
        };
        self.editor
            .start_search_at(request.with_non_overlapping_forward_repeat(), origin);
        Ok(())
    }

    fn text_search_request(
        &mut self,
        input: &str,
        insensitive: bool,
        query: TextQuery,
    ) -> Result<SearchRequest, hiewbie_core::Error> {
        // Hex and Decode have no Text encoding. A new character query there
        // is UTF-8 unless the form names another one. A file-set review
        // always uses each document's own Text profile.
        let (encoding, alignment) = match query {
            TextQuery::Interactive { encoding, .. } if self.editor.mode() != ViewMode::Text => {
                let encoding = encoding.unwrap_or(TextEncoding::Utf8);
                if !TextEncoding::OUTSIDE_TEXT.contains(&encoding) {
                    return Err(hiewbie_core::Error::InvalidPattern(
                        "Hex and Decode search text as UTF-8 or UTF-16",
                    ));
                }
                (encoding, Utf16Alignment::Both)
            }
            query => {
                let encoding =
                    crate::text::resolved_encoding(self.text_options, self.editor.document_mut())?
                        .search_profile();
                let utf16 = matches!(encoding, TextEncoding::Utf16Le | TextEncoding::Utf16Be);
                let alignment = match query {
                    TextQuery::Interactive { alignment, .. }
                        if !utf16 && alignment != Utf16Alignment::Even =>
                    {
                        return Err(hiewbie_core::Error::InvalidPattern(
                            "This alignment requires UTF-16 Text",
                        ));
                    }
                    TextQuery::Interactive {
                        encoding: Some(_), ..
                    } => {
                        return Err(hiewbie_core::Error::InvalidPattern(
                            "Search in Text uses the encoding of the view",
                        ));
                    }
                    TextQuery::Interactive { alignment, .. } => alignment,
                    TextQuery::FileSet => Utf16Alignment::Both,
                };
                (encoding, alignment)
            }
        };
        let case = if insensitive {
            SearchCase::AsciiInsensitive
        } else {
            SearchCase::Exact
        };
        match encoding {
            TextEncoding::Auto => unreachable!("resolved text encoding cannot be automatic"),
            TextEncoding::Native(id) => {
                let id = hiewbie_core::encoding::decoder_at(self.editor.document_mut(), id, 0)?
                    .resolved_encoding();
                SearchRequest::encoded(input.to_owned(), id, case)
            }
            TextEncoding::Utf8 => SearchRequest::utf8(input.to_owned(), case),
            TextEncoding::Utf16Le | TextEncoding::Utf16Be => {
                let order = if encoding == TextEncoding::Utf16Le {
                    Endian::Little
                } else {
                    Endian::Big
                };
                let bytes = input
                    .encode_utf16()
                    .flat_map(|word| match order {
                        Endian::Little => word.to_le_bytes(),
                        Endian::Big => word.to_be_bytes(),
                    })
                    .collect();
                SearchRequest::utf16(bytes, order, alignment, case)
            }
            TextEncoding::Cp437 => {
                let bytes = input
                    .chars()
                    .map(|character| {
                        encode_cp437(character).ok_or(hiewbie_core::Error::InvalidPattern(
                            "the query contains a character outside CP437",
                        ))
                    })
                    .collect::<Result<Vec<_>, _>>()?;
                encoded_search_request(bytes, insensitive, query, cp437_case_map)
            }
            TextEncoding::Cp866 => {
                let id = hiewbie_core::encoding::resolve("cp866")
                    .ok_or(hiewbie_core::Error::InvalidPattern("CP866 is unavailable"))?;
                let bytes = hiewbie_core::encoding::encode(id, input)
                    .map_err(|error| hiewbie_core::Error::Analysis(error.to_string()))?;
                encoded_search_request(bytes, insensitive, query, cp866_case_map)
            }
        }
    }

    fn text_frame(&mut self) -> TextFrame {
        let selection = self.text_options.encoding;
        let text_view = self.editor.mode() == ViewMode::Text;
        let resolved_encoding = if let Some(encoding) = self.text_edit_encoding {
            encoding
        } else if text_view {
            crate::text::resolved_encoding(self.text_options, self.editor.document_mut())
                .unwrap_or(selection)
        } else {
            selection
        };
        let detection_evidence =
            (text_view && self.text_edit_encoding.is_none() && selection == TextEncoding::Auto)
                .then(|| self.editor.document_mut().auto_text_detection().ok())
                .flatten()
                .map(encoding::Detection::explanation);
        let profile = if text_view {
            resolved_encoding.search_profile()
        } else {
            TextEncoding::Utf8
        };
        TextFrame {
            encoding: selection,
            resolved_encoding,
            search_encoding: profile,
            search_case: match profile {
                TextEncoding::Cp437 | TextEncoding::Cp866 => "oem",
                TextEncoding::Native(id)
                    if matches!(
                        id.profile().backend,
                        encoding::CodecBackend::MultiByte(_)
                            | encoding::CodecBackend::EncodingRs(_)
                    ) =>
                {
                    "exact"
                }
                _ => "ascii",
            },
            search_alignment: matches!(profile, TextEncoding::Utf16Le | TextEncoding::Utf16Be),
            detection_evidence,
            can_edit: resolved_encoding.edit_encoding().is_some(),
            can_patch: !self.editor.is_read_only()
                && matches!(resolved_encoding, TextEncoding::Native(id) if encoding::IsoPatchDraft::supports_encoding(id)),
            encoding_label: self.text_options.encoding.label(),
            line_feed: self.text_options.line_feed,
            line_feed_label: self.text_options.line_feed.label(),
            wrap: self.text_options.wrap,
            tabs: self.text_options.tabs,
            horizontal: self.text_horizontal,
        }
    }

    fn detect_text_encoding(&mut self, selection: bool) -> Result<(), hiewbie_core::Error> {
        if self.editor.mode() != ViewMode::Text
            || self.editor.is_editing()
            || self.editor.is_searching()
        {
            return Err(hiewbie_core::Error::Unavailable("Available in Text view"));
        }
        let scope = if selection {
            self.editor
                .block_selection()
                .filter(|block| !block.is_marking)
                .ok_or(hiewbie_core::Error::Block(
                    "Mark a block before detecting its encoding",
                ))?
                .range
        } else {
            FileRange {
                offset: FileOffset::new(0),
                len: self.editor.document().len(),
            }
        };
        let document = self.editor.document_mut();
        let report = encoding::detect_range(document, scope, encoding::MAX_DETECTION_BYTES)?;
        self.text_detection = Some(TextDetectionFrame {
            generation: document.generation().to_string(),
            profile: self.text_options.encoding,
            selection,
            offset: format!("{:016X}", report.sample.offset.get()),
            length: format!("{:X}", report.scope.len),
            sampled_bytes: report.result.sampled_bytes,
            complete: report.complete,
            encoding: report.result.encoding.map(encoding::EncodingId::as_str),
            evidence: report.result.explanation(),
        });
        Ok(())
    }

    fn strings_frame(&self) -> Option<StringsFrame> {
        let review = self.strings_review.as_ref()?;
        if !review.visible {
            return None;
        }
        let encoding = review.request.encoding.to_string();
        let scope = match review.request.scope {
            StringScope::File => "File",
            StringScope::Selection => "Selection",
            StringScope::Image => "Image",
            StringScope::Range(_) => "Range",
        };
        let policy = match review.request.policy {
            StringPolicy::Printable => "Printable",
            StringPolicy::Alphanumeric => "Alphanumeric",
        };
        let Some(scan) = self.editor.strings() else {
            return Some(StringsFrame {
                ticket: review.ticket,
                state: "stale",
                encoding,
                scope,
                policy,
                minimum: review.request.minimum.to_string(),
                filter: review.request.filter.clone(),
                range_start: String::new(),
                range_length: String::new(),
                scanned: String::new(),
                index_status: None,
                page: String::new(),
                selected: review.selected,
                has_previous: false,
                has_next: false,
                rows: Vec::new(),
                error: Some(
                    "The document generation, selected image, or source changed; collect again."
                        .into(),
                ),
            });
        };
        let progress = scan.progress();
        Some(StringsFrame {
            ticket: review.ticket,
            state: match progress {
                StringProgress::Scanning => "scanning",
                StringProgress::More => "more",
                StringProgress::Complete => "complete",
            },
            encoding,
            scope,
            policy,
            minimum: review.request.minimum.to_string(),
            filter: review.request.filter.clone(),
            range_start: format!("{:016X}", scan.range().offset.get()),
            range_length: format!("{:X}", scan.range().len),
            scanned: scan.scanned().to_string(),
            index_status: scan.decoder_index_position().map(|position| {
                format!(
                    "Indexing text context {:X} / {:X} · Esc cancels",
                    position.indexed_until, position.target
                )
            }),
            page: scan.page().to_string(),
            selected: review.selected,
            has_previous: scan.has_previous_page(),
            has_next: progress == StringProgress::More,
            rows: scan
                .hits()
                .iter()
                .enumerate()
                .map(|(index, hit)| StringRowFrame {
                    index,
                    offset: format!("{:016X}", hit.range.offset.get()),
                    length: format!("{:X}", hit.range.len),
                    characters: hit.characters.to_string(),
                    encoding: hit.encoding.to_string(),
                    preview: hit.preview.clone(),
                })
                .collect(),
            error: None,
        })
    }

    fn logical_frame(&self) -> Option<LogicalFrame> {
        let review = self.logical_review.as_ref()?;
        let empty = |state, title, progress, error| LogicalFrame {
            ticket: review.ticket,
            record: review.record,
            state,
            title,
            role: review.role.clone(),
            page: review.page,
            pages: 0,
            length: String::new(),
            logical_start: String::new(),
            progress,
            section_record: None,
            compression_record: None,
            payload: None,
            parts: Vec::new(),
            rows: Vec::new(),
            error,
        };
        match &review.state {
            LogicalState::Decoding(LogicalJob::Section(job)) => {
                let progress = job.progress();
                Some(empty(
                    "scanning",
                    "Logical section".into(),
                    format!(
                        "Stored {}/{} · decoded {}/{}",
                        progress.input_read,
                        progress.input_len,
                        progress.output_ready,
                        progress.output_len
                    ),
                    None,
                ))
            }
            LogicalState::Decoding(LogicalJob::Range(job)) => {
                let (ready, total) = job.progress();
                Some(empty(
                    "scanning",
                    "Logical range".into(),
                    format!("Decoded {ready}/{total}"),
                    None,
                ))
            }
            LogicalState::Failed(error) => Some(empty(
                "error",
                "Logical view".into(),
                String::new(),
                Some(error.clone()),
            )),
            LogicalState::Ready(LogicalReady::Section(view)) => {
                let current = self.editor.executable().is_some_and(|image| {
                    view.is_current(self.editor.document().generation(), image)
                });
                if !current {
                    return Some(empty(
                        "stale",
                        "Logical section".into(),
                        String::new(),
                        Some(
                            "The document generation or selected image changed; decode again."
                                .into(),
                        ),
                    ));
                }
                let source = view.source();
                let pages = view.len().max(1).div_ceil(LOGICAL_PAGE_BYTES);
                let page = review.page.min(pages - 1);
                let start = page * LOGICAL_PAGE_BYTES;
                let end = (start + LOGICAL_PAGE_BYTES).min(view.len());
                let rows = logical_rows(start, end, |at, len| {
                    view.read(LogicalOffset::new(at as u64), len)
                });
                Some(LogicalFrame {
                    ticket: review.ticket,
                    record: review.record,
                    state: "ready",
                    title: format!("{} logical bytes", source.encoding),
                    role: review.role.clone(),
                    page,
                    pages,
                    length: format!("{:X}", view.len()),
                    logical_start: format!("{:016X}", review.focus.map_or(0, LogicalOffset::get)),
                    progress: format!("{} decoded bytes", view.len()),
                    section_record: Some(source.section_header.into()),
                    compression_record: Some(source.compression_header.into()),
                    payload: Some(source.payload.into()),
                    parts: Vec::new(),
                    rows,
                    error: None,
                })
            }
            LogicalState::Ready(LogicalReady::Range(view)) => {
                let current = self.editor.executable().is_some_and(|image| {
                    view.is_current(self.editor.document().generation(), image)
                });
                if !current {
                    return Some(empty(
                        "stale",
                        "Logical range".into(),
                        String::new(),
                        Some(
                            "The document generation or selected image changed; decode again."
                                .into(),
                        ),
                    ));
                }
                let pages = view.len().max(1).div_ceil(LOGICAL_PAGE_BYTES);
                let page = review.page.min(pages - 1);
                let start = page * LOGICAL_PAGE_BYTES;
                let end = (start + LOGICAL_PAGE_BYTES).min(view.len());
                let rows = logical_rows(start, end, |at, len| view.read(at, len));
                let parts = view
                    .parts()
                    .iter()
                    .enumerate()
                    .filter(|(_, part)| part.offset < end && part.offset + part.len > start)
                    .map(|(index, part)| {
                        let (origin, record) = match part.origin {
                            LinearRangeOrigin::Page {
                                number,
                                offset,
                                record,
                            } => (format!("Page {number} +{offset:X}"), record),
                            LinearRangeOrigin::ZeroTail { offset, object } => {
                                (format!("Object zero tail +{offset:X}"), object)
                            }
                        };
                        let (backing, raw) = match part.backing {
                            LinearRangeBacking::Stored(raw) => ("stored", Some(raw.into())),
                            LinearRangeBacking::Packed(section) => {
                                ("packed", Some(section.payload.into()))
                            }
                            LinearRangeBacking::ZeroFill => ("zero-fill", None),
                        };
                        LogicalPartFrame {
                            index,
                            logical_offset: format!("{:X}", part.offset),
                            length: format!("{:X}", part.len),
                            origin,
                            record: record.into(),
                            backing,
                            raw,
                        }
                    })
                    .collect();
                let location = view.location();
                Some(LogicalFrame {
                    ticket: review.ticket,
                    record: review.record,
                    state: "ready",
                    title: "LE/LX logical range".into(),
                    role: review.role.clone(),
                    page,
                    pages,
                    length: format!("{:X}", view.len()),
                    logical_start: format!("P{}+{:X}", location.section, location.offset.get()),
                    progress: format!("{} decoded bytes", view.len()),
                    section_record: None,
                    compression_record: None,
                    payload: None,
                    parts,
                    rows,
                    error: None,
                })
            }
        }
    }

    fn analysis_frame(&mut self) -> Option<AnalysisFrame> {
        if !self.analysis_visible {
            return None;
        }
        const FIELD_LIMIT: usize = 256;
        const RECORD_PAGE_SIZE: usize = 64;

        let token = self.analysis_token();
        let context = self.editor.decode_context();
        let mut profile = context.mode.map_or_else(String::new, |mode| {
            context
                .arm_revision
                .map_or_else(|| mode.to_string(), |revision| format!("{mode} {revision}"))
        });
        let cpu_profile = self
            .editor
            .cpu_profile_override()
            .map(|cpu| cpu.to_string());
        if let Some(cpu) = context.cpu {
            profile.push_str(&format!(" {cpu}"));
        }
        let profile_overridden = self.editor.decode_mode_override().is_some()
            || context.cpu.is_some()
            || self.editor.arm_revision_override().is_some()
            || self.editor.endian_override().is_some();
        let profile_mode = self
            .editor
            .decode_mode_override()
            .map(|mode| mode.to_string());
        let arm_revision = self
            .editor
            .arm_revision_override()
            .map(|revision| revision.to_string());
        let instruction_order = self.editor.endian_override().map(|order| order.to_string());
        let generation = self.editor.document().generation().to_string();
        let problem = self.editor.analysis_problem().map(str::to_owned);
        let architectures = self
            .editor
            .contributed_architectures()
            .iter()
            .map(|architecture| ArchitectureFrame {
                mode: architecture.name.to_string(),
                title: architecture.title.clone(),
                profiles: architecture
                    .profiles
                    .iter()
                    .map(|profile| (profile.name.to_string(), profile.title.clone()))
                    .collect(),
                file: self.decoder_file(architecture),
            })
            .collect();
        let machine_decoder = self.editor.machine_decoder().map(|architecture| {
            let profile = self.editor.machine_profile();
            (
                architecture.name.to_string(),
                profile.map(|profile| profile.title.clone()),
            )
        });
        let Some(image) = self.editor.executable() else {
            self.analysis_record_page = 0;
            self.analysis_selected = 0;
            return Some(AnalysisFrame {
                token,
                generation,
                format: None,
                machine: None,
                endian: String::new(),
                bitness: None,
                entry: None,
                entry_code: None,
                slice_offset: "0000000000000000".into(),
                slice_length: format!("{:016X}", self.editor.document().len()),
                selected_slice: None,
                profile,
                profile_overridden,
                profile_mode,
                cpu_profile,
                architectures,
                machine_decoder,
                arm_revision,
                instruction_order,
                raw: true,
                problem,
                fields: Vec::new(),
                records: Vec::new(),
                resource_strings: ResourceStringsFrame {
                    visible: false,
                    page: 0,
                    pages: 0,
                    total: 0,
                    rows: Vec::new(),
                },
                record_page: 0,
                record_pages: 0,
                record_total: 0,
                selected_record: 0,
                slices: Vec::new(),
                truncated_fields: 0,
                truncated_records: 0,
            });
        };
        let fields = image
            .header_fields()
            .take(FIELD_LIMIT)
            .map(|field| AnalysisFieldFrame {
                name: field.name.to_owned(),
                value: match field.value {
                    HeaderFieldValue::Number(value) => format!("{value:X}"),
                    HeaderFieldValue::Bytes(bytes) => hex_bytes(bytes),
                },
                offset: format!("{:016X}", field.range.offset.get()),
                length: format!("{:X}", field.range.len),
            })
            .collect();
        let record_total = image.structure_count();
        let record_pages = record_total.div_ceil(RECORD_PAGE_SIZE);
        let record_page = self
            .analysis_record_page
            .min(record_pages.saturating_sub(1));
        self.analysis_record_page = record_page;
        let first_record = record_page.saturating_mul(RECORD_PAGE_SIZE);
        let selected_record = self
            .analysis_selected
            .clamp(first_record, record_total.saturating_sub(1));
        self.analysis_selected = selected_record;
        let records = image
            .structure_rows_from(first_record)
            .take(RECORD_PAGE_SIZE)
            .map(|(index, record)| AnalysisRecordFrame {
                index,
                name: record.name.clone(),
                kind: record.kind.to_string(),
                detail: record.detail.clone(),
                record_offset: format!("{:016X}", record.record.offset.get()),
                record_length: format!("{:X}", record.record.len),
                target_offset: record
                    .target
                    .map(|target| target.offset)
                    .or_else(|| record.target_point())
                    .map(|offset| format!("{:016X}", offset.get())),
                target_length: record.target.map(|target| format!("{:X}", target.len)),
                status: record.status.to_string(),
                logical_default: image.compressed_at_record(index, false).is_some()
                    || image.linear_range_at_record(index, false).is_some(),
                logical_source: image.logical_record(index).is_some(),
                logical_target: image.logical_target(index).is_some(),
            })
            .collect();
        let resource_total = image
            .records
            .iter()
            .filter(|record| matches!(record.kind, StructureKind::ResourceString { .. }))
            .count();
        let resource_pages = resource_total.div_ceil(RECORD_PAGE_SIZE);
        let resource_page = self
            .analysis_resource_page
            .min(resource_pages.saturating_sub(1));
        self.analysis_resource_page = resource_page;
        let first_resource = resource_page.saturating_mul(RECORD_PAGE_SIZE);
        let resource_rows = image
            .records
            .iter()
            .enumerate()
            .filter_map(|(index, record)| match record.kind {
                StructureKind::ResourceString { id, language } => {
                    Some((index, record, id, language))
                }
                _ => None,
            })
            .skip(first_resource)
            .take(RECORD_PAGE_SIZE)
            .map(|(index, record, id, language)| ResourceStringFrame {
                index,
                id,
                language,
                value: record.detail.clone(),
                record_offset: format!("{:016X}", record.record.offset.get()),
                record_length: format!("{:X}", record.record.len),
                target_offset: record
                    .target
                    .map(|target| format!("{:016X}", target.offset.get())),
                target_length: record.target.map(|target| format!("{:X}", target.len)),
                status: record.status.to_string(),
            })
            .collect();
        let slices = image
            .slices
            .iter()
            .map(|slice| AnalysisSliceFrame {
                index: slice.index,
                machine: slice.machine.to_string(),
                offset: format!("{:016X}", slice.file.offset.get()),
                length: format!("{:X}", slice.file.len),
                selected: image.selected_slice == Some(slice.index),
            })
            .collect();
        Some(AnalysisFrame {
            token,
            generation,
            format: Some(image.format.to_string()),
            machine: Some(image.machine.to_string()),
            endian: image.endian.to_string(),
            bitness: Some(image.bitness),
            entry: image.entry.map(|entry| format!("{:016X}", entry.get())),
            entry_code: image.entry_descriptor().map(|code| {
                code.map_or_else(
                    |_| "unresolved".to_owned(),
                    |code| format!("{:016X}", code.get()),
                )
            }),
            slice_offset: format!("{:016X}", image.slice.offset.get()),
            slice_length: format!("{:X}", image.slice.len),
            selected_slice: image.selected_slice,
            profile,
            profile_overridden,
            profile_mode,
            cpu_profile,
            architectures,
            machine_decoder,
            arm_revision,
            instruction_order,
            raw: false,
            problem,
            fields,
            records,
            resource_strings: ResourceStringsFrame {
                visible: self.analysis_resource_visible,
                page: resource_page,
                pages: resource_pages,
                total: resource_total,
                rows: resource_rows,
            },
            record_page,
            record_pages,
            record_total,
            selected_record,
            slices,
            truncated_fields: image.header_field_count().saturating_sub(FIELD_LIMIT),
            truncated_records: record_total.saturating_sub(RECORD_PAGE_SIZE),
        })
    }

    fn analysis_token(&mut self) -> String {
        self.editor.refresh_analysis();
        let generation = self.editor.document().generation();
        let mode = self
            .editor
            .decode_mode_override()
            .map(|value| value.to_string())
            .unwrap_or_default();
        let cpu = self
            .editor
            .cpu_profile_override()
            .map(|cpu| cpu.to_string())
            .unwrap_or_default();
        let revision = self
            .editor
            .arm_revision_override()
            .map(|value| value.to_string())
            .unwrap_or_default();
        let order = self
            .editor
            .endian_override()
            .map(|value| value.to_string())
            .unwrap_or_default();
        // The architecture list changes when an extension loads.
        let decoders: Vec<String> = self
            .editor
            .contributed_architectures()
            .iter()
            .map(|architecture| {
                let setup = self.editor.decoder_setup(architecture.name);
                let title = setup.map_or("", |(setup, _)| &setup.title);
                format!("{}={title}", architecture.name)
            })
            .collect();
        let order = format!("{order}|{}", decoders.join(","));
        self.editor.executable().map_or_else(
            || format!("{generation}|raw|{mode}|{revision}|{cpu}|{order}"),
            |image| {
                format!(
                    "{generation}|{}|{}|{}|{:?}|{mode}|{revision}|{cpu}|{order}|{}",
                    image.format,
                    image.slice.offset.get(),
                    image.slice.len,
                    image.selected_slice,
                    image.structure_count(),
                )
            },
        )
    }

    fn offset_table_frame(&mut self) -> Option<OffsetTableFrame> {
        if !self.offsets_visible {
            return None;
        }
        let source = self.editor.cursor();
        let rows = [
            ("Byte", IntegerWidth::Byte),
            ("Word", IntegerWidth::Word),
            ("Dword", IntegerWidth::Dword),
            ("Qword", IntegerWidth::Qword),
        ]
        .into_iter()
        .map(|(label, width)| OffsetRowFrame {
            width: label,
            bytes: width.bytes(),
            little: self
                .editor
                .read_cursor_offset(IntegerTarget {
                    offset: source,
                    width,
                    order: Endian::Little,
                })
                .ok()
                .map(|value| format!("{value:016X}")),
            big: self
                .editor
                .read_cursor_offset(IntegerTarget {
                    offset: source,
                    width,
                    order: Endian::Big,
                })
                .ok()
                .map(|value| format!("{value:016X}")),
        })
        .collect();
        Some(OffsetTableFrame {
            source: format!("{:016X}", source.get()),
            rows,
        })
    }

    fn open_patch_review(
        &mut self,
        ticket: u32,
        selected: usize,
    ) -> Result<(), hiewbie_core::Error> {
        let plan = PatchPlan::new(self.editor.document())?;
        let signature_impact = plan
            .signature_impact(self.editor.document_mut(), None)?
            .map(|impact| impact.to_string());
        self.patch_review = Some(PatchReview {
            ticket,
            selected: selected.min(plan.ranges().len().saturating_sub(1)),
            plan,
            visible: true,
            signature_impact,
            error: None,
        });
        Ok(())
    }

    fn patch_review_frame(&mut self) -> Option<PatchReviewFrame> {
        let review = self.patch_review.as_ref()?;
        let ticket = review.ticket;
        let plan = review.plan.clone();
        let visible = review.visible;
        let selected = review.selected.min(plan.ranges().len().saturating_sub(1));
        let signature_impact = review.signature_impact.clone();
        let mut error = review.error.clone();
        let valid = match plan.validate(self.editor.document()) {
            Ok(()) => true,
            Err(problem) => {
                error = Some(problem.to_string());
                false
            }
        };
        let total = plan.ranges().len();
        let pages = total.max(1).div_ceil(PATCH_PAGE_RANGES);
        let page = selected / PATCH_PAGE_RANGES;
        let start = page * PATCH_PAGE_RANGES;
        let rows = plan
            .ranges()
            .iter()
            .enumerate()
            .skip(start)
            .take(PATCH_PAGE_RANGES)
            .map(|(index, range)| PatchRangeFrame {
                index,
                original_offset: format!("{:016X}", range.original.offset.get()),
                original_length: format!("{:X}", range.original.len),
                current_offset: format!("{:016X}", range.current.offset.get()),
                current_length: format!("{:X}", range.current.len),
            })
            .collect();
        let mut original_preview = String::new();
        let mut current_preview = String::new();
        if valid && let Some(range) = plan.ranges().get(selected).copied() {
            let original_len = range.original.len.min(16) as usize;
            let current_len = range.current.len.min(16) as usize;
            let mut original = vec![0; original_len];
            let mut current = vec![0; current_len];
            let preview = (|| -> Result<(), hiewbie_core::Error> {
                if original_len != 0
                    && self
                        .editor
                        .document_mut()
                        .read_source_at(range.original.offset, &mut original)?
                        != original_len
                {
                    return Err(std::io::Error::new(
                        std::io::ErrorKind::UnexpectedEof,
                        "patch source preview ended early",
                    )
                    .into());
                }
                if current_len != 0
                    && self
                        .editor
                        .document_mut()
                        .read_at(range.current.offset, &mut current)?
                        != current_len
                {
                    return Err(std::io::Error::new(
                        std::io::ErrorKind::UnexpectedEof,
                        "patch target preview ended early",
                    )
                    .into());
                }
                Ok(())
            })();
            match preview {
                Ok(()) => {
                    original_preview = if original.is_empty() {
                        "—".into()
                    } else {
                        hex_bytes(&original)
                    };
                    current_preview = if current.is_empty() {
                        "—".into()
                    } else {
                        hex_bytes(&current)
                    };
                }
                Err(problem) => error = Some(problem.to_string()),
            }
        }
        let export = self
            .patch_export
            .as_ref()
            .filter(|export| export.ticket == ticket);
        Some(PatchReviewFrame {
            ticket,
            visible,
            state: if error.is_some() {
                "stale"
            } else if total == 0 {
                "clean"
            } else {
                "ready"
            },
            page,
            pages,
            total,
            selected,
            source_length: format!("{:X}", plan.source_len()),
            target_length: format!("{:X}", plan.target_len()),
            length_delta: format!(
                "{:+}",
                i128::from(plan.target_len()) - i128::from(plan.source_len())
            ),
            rows,
            original_preview,
            current_preview,
            signature_impact,
            exporting: export.is_some(),
            export_progress: export.map_or_else(String::new, |export| export.progress.clone()),
            error,
        })
    }

    fn prepare_assembly_review(
        &mut self,
        view: &mut AssemblyReviewFrame,
        input: &str,
        candidate: usize,
        span: Option<usize>,
        pad: bool,
    ) -> Result<AssemblyPatch, hiewbie_core::Error> {
        let (mode, instruction) = self.editor.assembly_site()?;
        view.address = format!(
            "{mode} · FO {:016X} · Address {:016X}",
            self.editor.cursor().get(),
            instruction.address.get()
        );
        view.length = instruction.length;
        view.candidates = self
            .editor
            .assemble_patch_candidates(input)?
            .iter()
            .map(|bytes| hex_bytes(bytes))
            .collect();
        let padding = if pad {
            AssemblyPadding::Nop
        } else {
            AssemblyPadding::Preserve
        };
        let patch = self.editor.preview_assembly_patch(
            input,
            candidate,
            span.map_or(AssemblySpan::CurrentInstruction, AssemblySpan::Explicit),
            padding,
        )?;
        view.comparison = Some(format!(
            "Before\n{}\nAfter\n{}",
            hex_bytes(patch.original()),
            hex_bytes(&patch.result())
        ));
        view.following = patch.following();
        Ok(patch)
    }

    fn point(&mut self, hit: PointerHit, anchor: Option<u64>) -> Result<(), hiewbie_core::Error> {
        let len = self.editor.document().len();
        if hit.offset >= len || self.assembly_review.is_some() || self.reference_visible {
            return Ok(());
        }
        if let Some(anchor) = anchor
            && (anchor >= len || self.editor.is_editing() || self.editor.mode() == ViewMode::Text)
        {
            return Ok(());
        }
        let offset = FileOffset::new(hit.offset);
        if self.editor.cursor() != offset {
            // The rows stay, and so does the instruction set that a symbol or a
            // branch chose for them.
            let mode = self.editor.listing_mode();
            self.dispatch(Command::GotoFileTarget(offset))?;
            self.editor.keep_listing_mode(mode);
        }
        if let Some(anchor) = anchor {
            let start = hit.offset.min(anchor);
            self.dispatch(Command::SelectFileBlock(FileRange {
                offset: FileOffset::new(start),
                len: hit.offset.abs_diff(anchor) + 1,
            }))?;
            // A scrolled drag can start above the visible rows. Leave the
            // cursor at the visible endpoint instead of jumping to the start.
            if self.editor.mode() == ViewMode::Hex && start < self.top {
                self.editor.dispatch(Command::Goto(offset))?;
            }
            return Ok(());
        }
        if self.editor.is_editing() && self.editor.mode() == ViewMode::Hex {
            let ascii = hit.column == PointerColumn::Ascii;
            self.ascii_input = ascii;
            self.low_nibble = hit.column == PointerColumn::Low;
        } else if self.editor.is_editing() && self.editor.mode() == ViewMode::Code {
            self.low_nibble = hit.column == PointerColumn::Low;
        }
        Ok(())
    }

    fn pointer_seek(&mut self, row: usize) -> Result<(), hiewbie_core::Error> {
        let length = self.editor.document().len();
        if self.editor.is_editing()
            || length == 0
            || !(1..self.rows.saturating_sub(1)).contains(&row)
        {
            return Ok(());
        }
        let track = self.rows.saturating_sub(3).max(1);
        let offset = u128::from(length - 1) * (row - 1) as u128 / track as u128;
        self.dispatch(Command::GotoFileTarget(FileOffset::new(offset as u64)))
    }

    fn pointer_scroll(
        &mut self,
        hit: PointerHit,
        direction: i8,
    ) -> Result<(), hiewbie_core::Error> {
        let length = self.editor.document().len();
        if self.editor.is_editing() || self.editor.mode() != ViewMode::Hex || hit.offset >= length {
            return Ok(());
        }
        let width = self.bytes_per_row() as u64;
        let offset = match direction {
            -1 if hit.offset >= width => hit.offset - width,
            1 if hit.offset / width < (length - 1) / width => {
                hit.offset.saturating_add(width).min(length - 1)
            }
            _ => return Ok(()),
        };
        self.dispatch(Command::Goto(FileOffset::new(offset)))
    }

    fn capture_viewport(&mut self) {
        let cursor = self.editor.cursor().get();
        self.editor.set_navigation_viewport(BookmarkViewport {
            top: FileOffset::new(self.top.min(cursor)),
            column: if self.editor.mode() == ViewMode::Text {
                self.text_horizontal as u16
            } else {
                0
            },
        });
    }

    fn prepare_integer(
        &mut self,
        view: &mut IntegerFrame,
        editor: String,
        big_endian: bool,
    ) -> Result<(IntegerTarget, DocumentRevision), hiewbie_core::Error> {
        let arguments = Map::from_iter([("editor".into(), Value::String(editor))]);
        let command = resolve_command("edit.open-integer", &arguments)
            .map_err(|error| hiewbie_core::Error::Analysis(error.to_string()))?;
        let Command::OpenIntegerEdit(kind) = command else {
            return Err(hiewbie_core::Error::Unavailable(
                "Open the numeric field again",
            ));
        };
        let target = IntegerTarget {
            offset: self.editor.cursor(),
            width: kind.width(),
            order: if big_endian {
                Endian::Big
            } else {
                Endian::Little
            },
        };
        let value = self.editor.read_integer(target)?;
        let start = target.offset.get();
        let width = target.width.bytes();
        view.start = format!("{start:016X}");
        view.end = format!("{:016X}", start + width as u64 - 1);
        view.width = target.width.bits();
        view.order = if big_endian { "BE" } else { "LE" };
        view.value = format!("{value:0width$X}", width = width * 2);
        Ok((target, self.editor.document().revision()?))
    }

    fn position_search_hit(
        &mut self,
        hit: FileOffset,
        pattern: bool,
    ) -> Result<(), hiewbie_core::Error> {
        self.text_placement = None;
        match self.editor.mode() {
            ViewMode::Text => {
                self.top = if pattern
                    && !self.center_text_hit
                    && self.text_rendered.contains(&hit.get())
                {
                    self.text_rendered.start
                } else {
                    crate::text::move_rows(
                        self.editor.document_mut(),
                        hit.get(),
                        -1,
                        self.rows / 2,
                        self.columns.saturating_sub(1),
                        self.text_options,
                    )?
                };
                if pattern {
                    self.text_placement = Some(TextPlacement {
                        cursor: hit,
                        from_end: false,
                    });
                }
            }
            ViewMode::Hex => {
                let width = self.bytes_per_row() as u64;
                let row = hit.get() / width;
                self.top = row.saturating_sub(self.rows as u64 / 2) * width;
            }
            ViewMode::Code => {}
        }
        Ok(())
    }

    fn active_text_options(&self) -> TextOptions {
        TextOptions {
            encoding: self
                .text_edit_encoding
                .unwrap_or(self.text_options.encoding),
            ..self.text_options
        }
    }

    fn write_text_character(&mut self, input: char) -> Result<(), hiewbie_core::Error> {
        let id = self
            .text_edit_encoding
            .and_then(TextEncoding::edit_encoding)
            .ok_or(hiewbie_core::Error::Unavailable("Begin a Text edit first"))?;
        if encoding::is_character_entry_control(input) {
            return Err(hiewbie_core::Error::Unavailable(
                "Use Hex to enter control or formatting bytes",
            ));
        }
        let bytes = encoding::encode(id, input.encode_utf8(&mut [0; 4]))
            .map_err(|error| hiewbie_core::Error::Analysis(error.to_string()))?;
        let encoded = EncodedCharacter::new(&bytes).ok_or(hiewbie_core::Error::Unavailable(
            "The selected Text encoding does not support this character",
        ))?;
        let cursor = self.editor.cursor();
        let inserting = self.editor.is_inserting();
        let replaced =
            encoding::character_edit_span(self.editor.document_mut(), id, cursor, inserting)?;
        self.dispatch(Command::WriteCharacter { encoded, replaced })
    }

    fn dispatch(&mut self, command: Command) -> Result<(), hiewbie_core::Error> {
        if self.editor.is_searching() {
            return Err(hiewbie_core::Error::Analysis(
                "Finish or cancel the active search first".into(),
            ));
        }
        let begin_text_encoding = if command == Command::BeginEdit
            && self.editor.mode() == ViewMode::Text
            && !self.editor.is_editing()
        {
            let resolved =
                crate::text::resolved_encoding(self.text_options, self.editor.document_mut())?;
            if resolved.edit_encoding().is_none() {
                return Err(hiewbie_core::Error::Unavailable(
                    "The selected Text encoding is read-only. Switch to an editable profile or Hex.",
                ));
            }
            Some(resolved)
        } else {
            None
        };
        if self.editor.mode() == ViewMode::Text
            && matches!(
                command,
                Command::WriteByte(_)
                    | Command::RestoreByte
                    | Command::RestorePreviousByte
                    | Command::InsertFill { .. }
                    | Command::DeleteBytes(_)
                    | Command::Truncate
            )
        {
            return Err(hiewbie_core::Error::Unavailable(
                "Switch to Hex for raw byte editing",
            ));
        }
        if command == Command::CycleMode && self.editor.is_editing() {
            return Ok(());
        }
        if matches!(command, Command::SetMode(_)) && self.editor.is_editing() {
            return Err(hiewbie_core::Error::Analysis(
                "Finish or discard the edit before switching modes".into(),
            ));
        }
        if command != Command::ReturnNavigation {
            self.analysis_return = None;
        }
        self.capture_viewport();
        if command == Command::ReturnNavigation
            && !self.editor.is_editing()
            && let Some(origin) = self.strings_return.as_ref()
        {
            let navigation_order = origin.navigation_order;
            let reference_order = origin.reference_order;
            let effect = self
                .editor
                .return_navigation_after(navigation_order, reference_order)?;
            if let Some(effect) = effect {
                match effect {
                    Effect::RestoreBookmark(viewport) | Effect::RestoreNavigation(viewport) => {
                        self.top = viewport.top.get();
                        self.text_horizontal = usize::from(viewport.column);
                    }
                    Effect::PositionViewport(offset) => self.top = offset.get(),
                    Effect::None => {}
                    _ => {
                        return Err(hiewbie_core::Error::Analysis(
                            "String return produced an unsupported browser effect".into(),
                        ));
                    }
                }
                return Ok(());
            }
            let origin = self
                .strings_return
                .take()
                .ok_or(hiewbie_core::Error::Unavailable(
                    "String return is no longer available",
                ))?;
            self.editor.dispatch(Command::SetMode(origin.mode))?;
            self.editor.dispatch(Command::Goto(origin.cursor))?;
            self.editor.keep_listing_mode(origin.listing);
            self.top = origin.top;
            self.text_horizontal = origin.horizontal;
            if let Some(review) = &mut self.strings_review {
                review.visible = true;
            }
            self.status = "Returned to string collection".into();
            return Ok(());
        }
        let origin = (self.editor.cursor(), self.editor.mode());
        let effect = if command == Command::ReturnNavigation && self.in_member() {
            let Some(effect) = self.editor.return_navigation_after(0, 0)? else {
                self.return_from_member();
                return Ok(());
            };
            effect
        } else {
            self.editor.dispatch(command)?
        };
        match effect {
            Effect::ShowAddresses => {
                let rows = self.editor.cursor_addresses();
                let rows = rows.iter().map(|(name, text)| format!("{name}: {text}"));
                self.status = rows.collect::<Vec<_>>().join(" · ");
            }
            Effect::OpenAnnotations(_) => self.annotations_visible = true,
            Effect::OpenInstructionRelocations(query) => self.instruction_relocations = Some(query),
            Effect::OpenReferenceList => {
                self.reference_visible = true;
                self.reference_return = None;
                self.reference_selected = 0;
            }
            Effect::None => {}
            Effect::RestoreBookmark(viewport) | Effect::RestoreNavigation(viewport) => {
                self.top = viewport.top.get();
                self.text_horizontal = usize::from(viewport.column);
            }
            Effect::PositionViewport(offset) => self.top = offset.get(),
            Effect::MoveTextRows(rows) => self.move_text_rows(rows)?,
            _ => {
                return Err(hiewbie_core::Error::Analysis(
                    "This command returned an unsupported browser effect".into(),
                ));
            }
        }
        if let Some(resolved) = begin_text_encoding {
            self.text_edit_encoding = Some(resolved);
        } else if !self.editor.is_editing() {
            self.text_edit_encoding = None;
        }
        self.low_nibble = false;
        match command {
            Command::Goto(_) => self.text_placement = None,
            Command::GotoLastSearchHit => {
                let hit = self.editor.cursor();
                self.center_text_hit = false;
                self.position_search_hit(hit, true)?;
                self.status = format!("Last match at {:016X}", hit.get());
            }
            Command::GotoEntry if origin.1 == ViewMode::Code => {
                if let Some(problem) = self.editor.entry_problem() {
                    self.status = problem.into();
                }
            }
            Command::GotoInterruptedSearch => {
                let position = self.editor.cursor();
                self.center_text_hit = false;
                self.position_search_hit(position, true)?;
                self.status = format!("The search stopped at {:016X}", position.get());
            }
            Command::FollowReferenceHit(index) => {
                self.reference_visible = false;
                self.reference_return = Some(origin);
                self.reference_selected = index;
            }
            Command::GotoInstructionRelocation(_) => self.instruction_relocations = None,
            Command::ChangeReferencePage(_) => self.reference_selected = 0,
            Command::CloseReferenceList => {
                self.reference_visible = false;
                self.reference_return = None;
            }
            Command::ReturnNavigation
                if self.reference_return == Some((self.editor.cursor(), self.editor.mode()))
                    && self.editor.reference_list().is_some() =>
            {
                self.reference_return = None;
                self.reference_visible = true;
            }
            Command::ReturnNavigation
                if self.analysis_return == Some((self.editor.cursor(), self.editor.mode())) =>
            {
                self.analysis_return = None;
                self.analysis_visible = true;
                self.analysis_resource_visible = self.analysis_resource_return;
                self.analysis_resource_return = false;
            }
            Command::SetDecodeMode(_)
            | Command::SetCpuProfile(_)
            | Command::SetArmRevision(_)
            | Command::SetEndian(_)
            | Command::SelectSlice(_) => {
                self.analysis_record_page = 0;
                self.analysis_selected = 0;
            }
            _ => {}
        }
        if matches!(command, Command::ToggleBlock | Command::SelectFileBlock(_)) {
            self.status = match self.editor.block_selection() {
                Some(block) if block.is_marking => "Move to the last byte and press *",
                Some(_) => "Block marked",
                None => "Block cleared",
            }
            .into();
        } else if matches!(command, Command::FillBlockRandom { .. }) {
            self.status = "Random bytes staged".into();
        } else if matches!(command, Command::RunExtension(_)) && self.editor.is_editing() {
            self.ascii_input = false;
            self.status =
                "Block staged · F9 saves the browser session · Edit > Discard changes discards"
                    .into();
        } else if self.editor.is_searching() {
            self.status = "Searching · Esc cancels".into();
        }
        Ok(())
    }

    fn bytes_per_row(&self) -> usize {
        if self.editor.mode() == ViewMode::Text {
            return self.columns.saturating_sub(2);
        }
        let address_width = self.hex_address_width();
        let length = self.editor.document().len();
        hiewbie_core::hex_row_bytes(self.columns, address_width, true, |width, available| {
            let top = self.first_hex_offset(width);
            (0..self.rows).all(|row| {
                let Some(offset) = top.checked_add((row * width) as u64) else {
                    return true;
                };
                if offset >= length {
                    return true;
                }
                let (address, _) = self.editor.presentation_address(FileOffset::new(offset));
                format_address(address, address_width).len() <= available
            })
        })
    }

    fn hex_address_width(&self) -> usize {
        if self.editor.document().len() > u64::from(u32::MAX) {
            16
        } else {
            8
        }
    }

    fn first_hex_offset(&self, width: usize) -> u64 {
        let width = width as u64;
        let row = self.editor.cursor().get() / width;
        let current_top = self.top / width;
        let first_row = if row < current_top {
            row
        } else if row - current_top >= self.rows as u64 {
            row - (self.rows as u64 - 1)
        } else {
            current_top
        };
        first_row * width
    }

    pub(crate) fn frame(&mut self) -> Frame {
        self.fit_extension_screen();
        self.schedule_resident_extension();
        let mode = self.editor.mode();
        let cursor = self.editor.cursor().get();
        let result = match mode {
            ViewMode::Code => self.code_lines(),
            ViewMode::Text if self.text_index.is_none() => self.text_lines().map(ViewLines::from),
            ViewMode::Text => Ok(ViewLines::default()),
            ViewMode::Hex => self.hex_lines(),
        };
        let ViewLines {
            lines,
            branches,
            code_row,
            inspector,
        } = match result {
            Ok(view) => view,
            Err(error) => {
                self.handle_text_index_error(error);
                ViewLines::default()
            }
        };
        let context = self.editor.decode_context();
        let mut profile = match (context.mode, context.arm_revision) {
            (Some(mode), Some(revision)) => format!("{mode} {revision}"),
            (Some(mode), None) => mode.to_string(),
            (None, _) => String::new(),
        };
        if let Some(cpu) = context.cpu {
            profile.push_str(&format!(" {cpu}"));
        }
        let strings = self.strings_frame();
        let logical = self.logical_frame();
        let text = self.text_frame();
        let analysis = self.analysis_frame();
        let offset_table = self.offset_table_frame();
        let patch_review = self.patch_review_frame();
        let block = self
            .editor
            .block_selection()
            .filter(|block| !block.is_marking);
        let bookmarks = self.editor.bookmark_marks().map(|mark| match mark {
            BookmarkMark::Empty => ' ',
            BookmarkMark::Stored => '+',
            BookmarkMark::Current => '*',
        });
        let extension_commands = self.extension_command_frames();
        let mut frame = Frame {
            member: self
                .editor
                .member_origin()
                .map(|origin| format!("{}  {}", origin.label(), origin.caption())),
            inspector_enabled: self.inspector_enabled,
            instruction_descriptions: self.instruction_descriptions,
            inspector,
            mode: match mode {
                ViewMode::Text => "Text",
                ViewMode::Hex => "Hex",
                ViewMode::Code => "Decode",
            },
            cursor: format!("{cursor:016X}"),
            address_copy: self.editor.address_for_copy().ok(),
            clipboard: self.clipboard.take(),
            profile,
            file_offsets: self.editor.shows_file_offsets(),
            display_base: format!("{:+X}", self.editor.display_base().delta()),
            editing: self.editor.is_editing(),
            dirty: self.dirty(),
            insert_mode: self.editor.is_inserting(),
            generation: self.editor.document().generation().to_string(),
            ascii_input: self.typing_ascii(),
            low_nibble: self.low_nibble,
            searching: self.editor.is_searching() && self.replay.is_none(),
            search_backward: self.editor.search_direction() == SearchDirection::Backward,
            can_go_last: self.editor.last_search_hit().is_some(),
            search_block: self
                .search_block_draft
                .unwrap_or_else(|| self.editor.search_uses_block()),
            search_completed: std::mem::take(&mut self.search_completed),
            decoder_indexing: self.editor.search_decoder_index_position().is_some()
                || strings
                    .as_ref()
                    .is_some_and(|frame| frame.index_status.is_some()),
            replaying: self.replay.is_some(),
            file_set_search: self
                .file_set_search
                .as_ref()
                .map(|search| search.frame.clone()),
            file_set_replace: self.file_set_replace.clone(),
            reference_query: ReferenceQueryFrame {
                image_scope: if context.raw { "File" } else { "Image" },
                bytewise: self.editor.reference_bytewise(),
                selection_ready: self
                    .editor
                    .block_selection()
                    .is_some_and(|block| !block.is_marking),
                raw_pointers_available: context.raw,
            },
            reference_page: self
                .editor
                .reference_list()
                .filter(|_| self.reference_visible)
                .map(|list| {
                    ReferencePage::new(
                        list,
                        self.reference_selected,
                        self.editor.reference_preparation_bytes_read(),
                    )
                }),
            branches,
            code_row,
            instruction_relocations_unavailable: self
                .editor
                .analysis_command_unavailable(Command::OpenInstructionRelocations),
            instruction_relocations: self.instruction_relocations.map(|query| {
                InstructionRelocationFrame {
                    address: format!("{:08X}", query.instruction.offset.get()),
                    warning: query.warning(),
                    rows: self
                        .editor
                        .instruction_relocation_rows(query)
                        .map(|row| row.label())
                        .collect(),
                }
            }),
            code_section: self
                .editor
                .code_section(self.editor.cursor())
                .map(|(_, section)| {
                    let name = format!("{} > {}", section.segment, section.name);
                    hiewbie_core::listing::shorten_name(&name, 34).into_owned()
                }),
            file_information: std::mem::take(&mut self.file_information),
            assembly_seed: self.assembly_seed.take(),
            assembly_review: self
                .assembly_review
                .as_ref()
                .map(|review| review.view.clone()),
            integer_review: self
                .integer_review
                .as_ref()
                .map(|review| review.view.clone()),
            block_transfer: self
                .block_transfer_review
                .as_ref()
                .map(|review| review.view.clone()),
            block_fill: self.block_fill_frame(),
            block_import: self.block_import_frame(),
            patch_review,
            checksum_review: self
                .checksum_review
                .as_ref()
                .map(|review| review.view.clone()),
            strings,
            logical,
            calculator: self.calculator.clone(),
            calculator_last: format!("{:X}", self.calculator_last),
            crypt: self.crypt_frame(),
            text,
            text_detection: self.text_detection.take(),
            text_index: self.text_index.as_ref().map(|index| TextIndexFrame {
                ticket: index.ticket,
                indexed_until: format!("{:016X}", index.indexed_until),
            }),
            text_patch: self.text_patch.as_ref().map(TextPatch::frame),
            analysis,
            offset_table,
            bookmarks,
            annotations: self.annotation_frame(),
            status: self.cursor_status(),
            request_failed: self.request_failed,
            extensions: self.extension_entries(),
            extension_commands,
            extension_run: self.extension_run_frame(),
            extension_follow_pending: self.extension_follow_pending(),
            format_reader: self.format_reader(),
            format_view: self.format_view(),
            extension_results: self.extension_results_frame(),
            extension_screen: self.screen_frame(),
            own_header: std::mem::take(&mut self.own_header),
            extension_resident: self.resident_extension_frame(),
            extension_action: self.extension_action,
            extension_link: self.extension_link.clone(),
            search_prompt: self.search_prompt,
            open_alert: self.open_alert_frame(),
            saved_extension_decisions: std::mem::take(&mut self.extension_decisions_changed)
                .then(|| self.extension_grants.saved()),
            extension_data: self.changed_extension_data(),
            hem: self.hem_frame(),
            block_marked: block.is_some(),
            block_offset: block.map(|block| format!("{:016X}", block.range.offset.get())),
            block_length: block.map(|block| format!("{:X}", block.range.len)),
            columns: self.columns,
            lines,
        };
        frame.lines.resize_with(self.rows, Vec::new);
        let length = self.editor.document().len();
        let track = self.rows.saturating_sub(3);
        let thumb = (length > 0).then(|| {
            1 + (u128::from(cursor.min(length - 1)) * track as u128
                / u128::from((length - 1).max(1))) as usize
        });
        for (index, line) in frame.lines.iter_mut().enumerate() {
            let indicator = if index == 0 {
                "↑"
            } else if index + 1 == self.rows {
                "↓"
            } else if thumb == Some(index) {
                "▓"
            } else {
                "░"
            };
            line.insert(0, cell(indicator, Style::Edge));
        }
        frame
    }

    fn handle_text_index_error(&mut self, error: hiewbie_core::Error) {
        if self.editor.mode() != ViewMode::Text
            || self.editor.is_editing()
            || self.editor.is_searching()
            || self.replay.is_some()
            || self.extension_run.is_some()
        {
            self.error(error);
            return;
        }
        let hiewbie_core::Error::DecoderCheckpointRequired {
            encoding,
            offset: target,
        } = error
        else {
            self.error(error);
            return;
        };
        let revision = match self.editor.document().revision() {
            Ok(revision) => revision,
            Err(error) => {
                self.error(error);
                return;
            }
        };
        let Some(ticket) = self.text_index_ticket.checked_add(1) else {
            self.error("Reopen the file to start another Text index");
            return;
        };
        self.text_index_ticket = ticket;
        self.text_index = Some(TextIndex {
            ticket,
            encoding,
            target,
            indexed_until: 0,
            revision,
        });
        self.status = format!("Indexing {} Text · Esc shows raw bytes", encoding.as_str());
    }

    fn step_text_index(&mut self, ticket: u32) -> Result<(), hiewbie_core::Error> {
        let Some(index) = self
            .text_index
            .as_mut()
            .filter(|index| index.ticket == ticket)
        else {
            return Ok(());
        };
        let document = self.editor.document_mut();
        let result = if index.revision.matches(document) {
            encoding::index_decoder_step(
                document,
                index.encoding,
                index.target.get(),
                16 * 1024,
                || false,
            )
        } else {
            Err(hiewbie_core::Error::Unavailable(
                "The document changed during Text indexing",
            ))
        };
        match result {
            Ok(encoding::DecoderIndexProgress::Pending { indexed_until }) => {
                index.indexed_until = indexed_until;
                self.status = format!(
                    "Indexing {} Text · {indexed_until:X} / {:X} · Esc shows raw bytes",
                    index.encoding.as_str(),
                    index.target.get(),
                );
            }
            Ok(encoding::DecoderIndexProgress::Ready(_)) => {
                self.text_index = None;
                self.status.clear();
            }
            Err(error) => {
                self.text_index = None;
                self.dispatch(Command::SetMode(ViewMode::Hex))?;
                return Err(error);
            }
        }
        Ok(())
    }

    fn text_lines(&mut self) -> Result<Vec<Vec<Cell>>, hiewbie_core::Error> {
        let columns = self.columns.saturating_sub(1);
        let cursor = self.editor.cursor().get();
        let options = self.active_text_options();
        let editing = self.editor.is_editing();
        let mut top = self.top;
        if cursor < top {
            top = crate::text::align_row(self.editor.document_mut(), cursor, columns, options)?;
        }
        let mut rendered = crate::text::render(
            self.editor.document_mut(),
            top,
            columns,
            self.rows,
            self.text_horizontal,
            options,
        )?;
        if cursor >= rendered.end && rendered.rows.len() >= self.rows {
            let row = crate::text::align_row(self.editor.document_mut(), cursor, columns, options)?;
            top = crate::text::move_rows(
                self.editor.document_mut(),
                row,
                -1,
                self.rows.saturating_sub(1),
                columns,
                options,
            )?;
            rendered = crate::text::render(
                self.editor.document_mut(),
                top,
                columns,
                self.rows,
                self.text_horizontal,
                options,
            )?;
        }
        self.top = top;
        self.text_rendered = top..rendered.end;
        Ok(rendered
            .rows
            .into_iter()
            .map(|row| {
                row.into_iter()
                    .map(|source| {
                        let style = if self.search_overlaps(source.offset, source.len) {
                            Style::Search
                        } else if cursor
                            .checked_sub(source.offset)
                            .is_some_and(|delta| delta < source.len)
                        {
                            if editing {
                                Style::Caret
                            } else {
                                Style::Selected
                            }
                        } else if self.block_overlaps(source.offset, source.len) {
                            Style::Marked
                        } else if editing
                            && (source.offset..source.offset.saturating_add(source.len)).any(
                                |offset| {
                                    self.editor
                                        .document()
                                        .is_byte_modified(FileOffset::new(offset))
                                },
                            )
                        {
                            Style::Changed
                        } else {
                            self.annotation_style(FileOffset::new(source.offset))
                                .unwrap_or(Style::Plain)
                        };
                        let mut result =
                            cell(source.text, style).at(source.offset, PointerColumn::Byte);
                        result.columns = Some(source.columns);
                        result
                    })
                    .collect()
            })
            .collect())
    }

    fn hex_lines(&mut self) -> Result<ViewLines, hiewbie_core::Error> {
        let mut view = ViewLines::from(self.byte_lines()?);
        if self.inspector_enabled && self.extension_resident.is_none() {
            // The first cell is a space, formatted address, marker and two spaces.
            let address = view
                .lines
                .iter()
                .filter_map(|row| row.first())
                .map(|cell| cell.text.len().saturating_sub(4))
                .max()
                .unwrap_or_else(|| self.hex_address_width());
            if let Some(space) = hiewbie_core::InspectorSpace::hex(
                self.columns,
                self.rows,
                address,
                self.bytes_per_row(),
            ) {
                view.inspector = Some(self.editor.inspect_hex(space, None));
            }
        }
        Ok(view)
    }

    fn byte_lines(&mut self) -> Result<Vec<Vec<Cell>>, hiewbie_core::Error> {
        // The address map of an extension that was just loaded, or of an edited file.
        self.editor.refresh_analysis();
        let width = self.bytes_per_row();
        self.top = self.first_hex_offset(width);
        let address_width = self.hex_address_width();
        let mut bytes = vec![0; self.rows * width];
        let count = self
            .editor
            .document_mut()
            .read_at(FileOffset::new(self.top), &mut bytes)?;
        Ok(bytes[..count]
            .chunks(width)
            .enumerate()
            .map(|(row, bytes)| {
                let offset = self.top + (row * width) as u64;
                let (address, mapped) = self.editor.presentation_address(FileOffset::new(offset));
                let address = format_address(address, address_width);
                let marker = if mapped { '`' } else { ':' };
                let mut cells = vec![cell(format!(" {address}{marker}  "), Style::Plain)];
                let relocated = self.editor.relocation_marks(FileRange {
                    offset: FileOffset::new(offset),
                    len: bytes.len() as u64,
                });
                for (index, &marked) in relocated.iter().take(width).enumerate() {
                    let style = self
                        .byte_style(offset + index as u64, false)
                        .relocated(marked);
                    if let Some(&byte) = bytes.get(index) {
                        let at = offset + index as u64;
                        if matches!(style, Style::Caret) {
                            if self.low_nibble {
                                cells.push(
                                    cell(format!("{:X}", byte >> 4), Style::Changed)
                                        .at(at, PointerColumn::High),
                                );
                                cells.push(
                                    cell(format!("{:X}", byte & 15), Style::Caret)
                                        .at(at, PointerColumn::Low),
                                );
                            } else {
                                cells.push(
                                    cell(format!("{:X}", byte >> 4), Style::Caret)
                                        .at(at, PointerColumn::High),
                                );
                                cells.push(
                                    cell(
                                        format!("{:X}", byte & 15),
                                        Style::Plain.relocated(marked),
                                    )
                                    .at(at, PointerColumn::Low),
                                );
                            }
                        } else {
                            cells.push(
                                cell(format!("{byte:02X}"), style).at(at, PointerColumn::High),
                            );
                        }
                    } else {
                        cells.push(cell("  ", Style::Plain));
                    }
                    cells.push(cell(
                        if (index + 1) % 4 == 0 && index + 1 < width {
                            "-"
                        } else {
                            " "
                        },
                        Style::Plain,
                    ));
                }
                cells.push(cell(" ", Style::Plain));
                for (index, &byte) in bytes.iter().enumerate() {
                    cells.push(
                        cell(pc_glyph(byte), self.byte_style(offset + index as u64, true))
                            .at(offset + index as u64, PointerColumn::Ascii),
                    );
                }
                cells
            })
            .collect())
    }

    fn byte_style(&self, offset: u64, ascii: bool) -> Style {
        // H09 selects just the first byte in each Hex column. Text and
        // repeat still need the complete source range.
        if !self.editor.is_editing()
            && self
                .editor
                .highlighted_search_match()
                .is_some_and(|hit| hit.len != 0 && hit.offset.get() == offset)
        {
            return Style::Search;
        }
        if offset == self.editor.cursor().get() {
            if !self.editor.is_editing() {
                return Style::Selected;
            }
            if ascii == self.typing_ascii() {
                return Style::Caret;
            }
        }
        if self.block_overlaps(offset, 1) {
            return Style::Marked;
        }
        if self
            .editor
            .document()
            .is_byte_modified(FileOffset::new(offset))
        {
            Style::Changed
        } else {
            self.annotation_style(FileOffset::new(offset))
                .unwrap_or(Style::Plain)
        }
    }

    fn block_overlaps(&self, offset: u64, len: u64) -> bool {
        !self.editor.is_editing()
            && self
                .editor
                .block_selection()
                .is_some_and(|block| overlaps_bytes(block.range, offset, len))
    }

    fn search_overlaps(&self, offset: u64, len: u64) -> bool {
        self.editor
            .highlighted_search_match()
            .is_some_and(|range| overlaps_bytes(range, offset, len))
    }

    /// Whether a typed byte goes behind the last one of the file.
    fn extends_file(&self) -> bool {
        self.edits_at_end() && !self.editor.is_inserting()
    }

    /// The digits or characters of a clipboard text at the cursor, all of them
    /// or none, as the native editor takes them.
    fn paste_bytes(&mut self, text: &str) -> Result<(), hiewbie_core::Error> {
        let invalid = |reason| Err(hiewbie_core::Error::Unavailable(reason));
        if !self.editor.is_editing() || self.editor.mode() != ViewMode::Hex {
            return invalid("Bytes can be pasted in Hex edit (F3)");
        }
        let too_long = "Paste holds up to 64 KiB of bytes";
        if text.len() > HEX_TEXT_LIMIT {
            return invalid(too_long);
        }
        if has_control_data(text) {
            return invalid("The pasted text has control characters");
        }
        let bytes = if self.typing_ascii() {
            let bytes: Option<Vec<u8>> = text.chars().map(encode_pc_glyph).collect();
            let Some(bytes) = bytes else {
                return invalid("A pasted character is no byte in Hex");
            };
            bytes
        } else {
            parse_hex_text(text).map_err(|error| {
                hiewbie_core::Error::Analysis(format!("Nothing pasted: {error}"))
            })?
        };
        if bytes.is_empty() {
            return invalid("Nothing to paste");
        }
        if bytes.len() > MAX_EDIT_BYTES {
            return invalid(too_long);
        }
        self.capture_viewport();
        self.editor.paste_bytes(self.editor.cursor(), &bytes)?;
        self.low_nibble = false;
        self.status = format!("Pasted {} bytes", bytes.len());
        Ok(())
    }

    fn append_byte(&mut self, byte: u8) -> Result<(), hiewbie_core::Error> {
        self.capture_viewport();
        self.editor
            .dispatch(if self.editor.mode() == ViewMode::Hex {
                Command::AppendHexByte(byte)
            } else {
                Command::InsertFill { length: 1, byte }
            })?;
        Ok(())
    }

    /// Write one digit of the byte at the cursor. The first digit of a new byte
    /// adds it with a zero for the second one.
    fn type_digit(&mut self, digit: u8) -> Result<(), hiewbie_core::Error> {
        if self.edits_at_end() || (self.editor.is_inserting() && !self.low_nibble) {
            let byte = if self.low_nibble { digit } else { digit << 4 };
            if self.editor.is_inserting() {
                self.capture_viewport();
                self.editor.dispatch(Command::WriteByte(byte))?;
                self.editor.dispatch(Command::Move(-1))?;
            } else {
                self.append_byte(byte)?;
            }
            if self.low_nibble {
                self.editor.dispatch(Command::GotoHexEof)?;
            }
            self.low_nibble = !self.low_nibble;
            return Ok(());
        }
        let mut byte = [0];
        let cursor = self.editor.cursor();
        if self.editor.document_mut().read_at(cursor, &mut byte)? != 1 {
            return Err(hiewbie_core::Error::Analysis(
                "Cannot read the selected byte".into(),
            ));
        }
        let [byte] = byte;
        self.capture_viewport();
        let value = if self.low_nibble {
            byte & 0xf0 | digit
        } else {
            digit << 4 | byte & 0x0f
        };
        self.editor.dispatch(if self.editor.is_inserting() {
            // `WriteByte` would add a second byte.
            Command::PutInteger {
                width: IntegerWidth::Byte,
                order: Endian::Little,
                value: value.into(),
            }
        } else {
            Command::WriteByte(value)
        })?;
        if !self.low_nibble {
            self.editor.dispatch(Command::Move(-1))?;
        }
        self.low_nibble = !self.low_nibble;
        Ok(())
    }

    /// Whether typed characters go into the character column. Only Hex has one,
    /// and its next edit starts in the column of the last one.
    fn typing_ascii(&self) -> bool {
        self.ascii_input && self.editor.mode() == ViewMode::Hex
    }

    /// Whether an edit has its cursor after the last byte. No row of Decode
    /// holds that place.
    fn edits_at_end(&self) -> bool {
        self.editor.is_editing() && self.editor.cursor().get() == self.editor.document().len()
    }

    /// The rows of Decode. The row of the cursor is the first one, or in the
    /// first bundle. During an edit the page stays in place while the cursor is
    /// on it, so the result of an edit remains visible.
    fn code_rows(&mut self) -> Result<Vec<CodeRow>, hiewbie_core::Error> {
        let cursor = self.editor.cursor();
        let contains = |row: &CodeRow| {
            (row.offset.get()..row.offset.get() + row.instruction.length as u64)
                .contains(&cursor.get())
        };
        let mut rows = Vec::new();
        let end = |rows: &[CodeRow]| {
            rows.last()
                .map(|row| row.offset.get() + row.instruction.length as u64)
        };
        if self.editor.is_editing()
            && let Some(top) = self.code_page.first().copied()
            && top <= cursor.get()
        {
            rows = self.editor.code_viewport(FileOffset::new(top), self.rows)?;
            // The next row after the page scrolls it by one row. The empty row
            // at the end of the file also takes a free row of a short page.
            if let [_, second, ..] = rows.as_slice()
                && end(&rows) == Some(cursor.get())
                && (rows.len() == self.rows || !self.edits_at_end())
            {
                rows = self.editor.code_viewport(second.offset, self.rows)?;
            }
        }
        let shown =
            rows.iter().any(contains) || (self.edits_at_end() && end(&rows) == Some(cursor.get()));
        if !shown {
            // The cursor can be at any byte of a bundle or a record, and on the
            // last byte of the file.
            let start = self.editor.code_row_start(cursor)?;
            rows = self.editor.code_viewport(start, self.rows)?;
        }
        self.code_page = rows.iter().map(|row| row.offset.get()).collect();
        Ok(rows)
    }

    /// The row before or after the one that holds the cursor on the last page.
    fn neighbor_code_row(&self, direction: i64) -> Option<u64> {
        let cursor = self.editor.cursor().get();
        let after = self.code_page.partition_point(|&start| start <= cursor);
        if direction > 0 {
            self.code_page.get(after).copied()
        } else {
            // The row before the end of the file is the last one of the page.
            let back = if self.edits_at_end() { 1 } else { 2 };
            self.code_page.get(after.checked_sub(back)?).copied()
        }
    }

    /// The bytes of a Decode row. An edit has the caret on one digit.
    fn code_byte_cells(
        &self,
        row: &CodeRow,
        window: ByteWindow,
        columns: usize,
        style: Style,
    ) -> Vec<Cell> {
        let start = row.offset.get();
        let editing = self.editor.is_editing();
        let cursor = self.editor.cursor().get();
        let mut cells = Vec::with_capacity(columns + 3);
        let mark = |text: String| cell(text, style).at(start, PointerColumn::Byte);
        if window.cut_start {
            cells.push(mark(" …".into()));
        }
        let bytes = &row.instruction.bytes()[window.start..window.end];
        let relocated = self.editor.relocation_marks(FileRange {
            offset: row.offset,
            len: row.instruction.length as u64,
        });
        let marked = &relocated[window.start..window.end];
        if editing {
            for (index, &byte) in bytes.iter().enumerate() {
                let offset = start + (window.start + index) as u64;
                let high = format!("{:X}", byte >> 4);
                let low = format!("{:X}", byte & 15);
                if offset == cursor {
                    let (left, right) = if self.low_nibble {
                        (Style::Changed, Style::Caret)
                    } else {
                        (Style::Caret, Style::Plain.relocated(marked[index]))
                    };
                    cells.push(cell(high, left).at(offset, PointerColumn::High));
                    cells.push(cell(low, right).at(offset, PointerColumn::Low));
                } else {
                    let style = self.byte_style(offset, false).relocated(marked[index]);
                    cells.push(cell(format!("{high}{low}"), style).at(offset, PointerColumn::High));
                }
            }
        } else if marked.contains(&true) && matches!(style, Style::Plain | Style::Selected) {
            // Keep the row's click target. Selection on the actual cursor
            // byte and explicit marks still take precedence over a relocation.
            for (index, byte) in bytes.iter().enumerate() {
                let offset = start + (window.start + index) as u64;
                let ink = if marked[index] {
                    self.byte_style(offset, false).relocated(true)
                } else {
                    style
                };
                cells.push(cell(format!("{byte:02X}"), ink).at(start, PointerColumn::Byte));
            }
        } else if !bytes.is_empty() {
            cells.push(mark(
                bytes.iter().map(|byte| format!("{byte:02X}")).collect(),
            ));
        }
        let rest = " ".repeat(2 * columns.saturating_sub(window.cells()));
        let end = if window.cut_end { "… " } else { "" };
        cells.push(mark(format!("{end}{rest}")));
        cells
    }

    fn code_lines(&mut self) -> Result<ViewLines, hiewbie_core::Error> {
        let current = self.editor.cursor();
        self.editor.set_immediate_keys(true);
        let rows = self.code_rows()?;
        let unit = self.editor.address_unit();
        let branches = rows
            .iter()
            .flat_map(|row| {
                let default_label = |number: usize| {
                    number
                        .checked_sub(1)
                        .and_then(|index| BRANCH_LABELS.get(index))
                        .copied()
                        .map(char::from)
                };
                let arm = matches!(row.mode, Some(DecodeMode::Arm | DecodeMode::Thumb));
                let main = row.branch_number.and_then(|number| {
                    let label = row.branch_label.or_else(|| default_label(number))?;
                    // An ARM literal key opens its slot; the pointer key below
                    // follows the destination.
                    let target = row
                        .branch_target()
                        .map(|branch| {
                            format!("{:016X} ({})", branch.address.get() / unit, branch.mode)
                        })
                        .or_else(|| {
                            row.indirect_target.zip(row.mode).filter(|_| !arm).map(
                                |(address, mode)| format!("{:016X} ({mode})", address.get() / unit),
                            )
                        })
                        .or_else(|| {
                            row.header_target
                                .map(|offset| format!("{:016X} (Hex)", offset.get()))
                        });
                    let slot = match row.operand {
                        Some(AddressOperand::Indirect { slot, width }) => {
                            Some(format!("{:016X} ({width} bytes)", slot.get()))
                        }
                        _ => None,
                    };
                    Some(BranchActionFrame {
                        number,
                        label,
                        source: format!("{:016X}", row.offset.get()),
                        instruction: row.instruction.text.clone(),
                        target,
                        slot,
                        problem: row.branch_problem().map(str::to_owned),
                    })
                });
                // The entry of a branch through a cell already names the cell.
                let second = row.pointer.filter(|_| !row.pointer_opens_address_cell());
                let pointer = second.and_then(|pointer| {
                    Some(BranchActionFrame {
                        number: pointer.number,
                        label: pointer.label.or_else(|| default_label(pointer.number))?,
                        source: format!("{:016X}", row.offset.get()),
                        instruction: row.instruction.text.clone(),
                        target: Some(format!(
                            "{:016X} ({})",
                            pointer.target.address.get() / unit,
                            pointer.target.mode
                        )),
                        slot: None,
                        problem: None,
                    })
                });
                main.into_iter().chain(pointer)
            })
            .collect();
        let names = read_names(&mut self.editor, true, true, &rows);
        let settings = RowSettings {
            symbolic: true,
            readable_names: true,
            ordinals: &(),
        };
        let view = CodeRows::new(&self.editor, settings, names);
        let columns = view.columns(self.columns, None);
        let code_row = rows
            .iter()
            .find(|row| row.contains(current) && !view.editing)
            .map(|row| view.details(row))
            .unwrap_or_default();
        let mut lines: Vec<Vec<Cell>> = rows
            .iter()
            .map(|row| {
                let columns = view.row_columns(row, columns);
                let start = row.offset.get();
                let style = if row.contains(current) && !view.editing {
                    Style::Selected
                } else if self.block_overlaps(start, 1) {
                    Style::Marked
                } else {
                    self.annotation_style(row.offset).unwrap_or(Style::Plain)
                };
                // A mark of the whole row takes the place of its colors.
                let piece = |part: TextPart| {
                    let style = match style {
                        Style::Plain => Style::Code(part.kind),
                        style => style,
                    };
                    cell(part.text, style).at(start, PointerColumn::Byte)
                };
                let head = view.start(row, &columns, current);
                let mut cells = head.parts.into_iter().map(piece).collect::<Vec<_>>();
                if !head.covers_bytes {
                    cells.extend(self.code_byte_cells(
                        row,
                        head.bytes,
                        columns.opcode_bytes,
                        style,
                    ));
                }
                let label = incoming_label(&rows, row).filter(|_| !view.editing);
                cells.push(piece(label.map_or_else(
                    || TextPart::plain(" "),
                    |label| TextPart::new(label.to_string(), TextKind::Key),
                )));
                if let Some(section) = view.section_label(row) {
                    let section = hiewbie_core::listing::shorten_name(&section, 34);
                    cells.push(piece(TextPart::new(format!("{section}: "), TextKind::Name)));
                }
                let mut text = view.instruction(row, columns.layout);
                append_cpu_note(row, &mut text, columns.layout.text_width);
                cells.extend(text.into_iter().map(piece));
                cells
            })
            .collect();
        if self.edits_at_end() {
            let address = display_address(view.base.apply(current.get()), ' ', columns.wide_row);
            let caret = |low| {
                if low == self.low_nibble {
                    Style::Caret
                } else {
                    Style::Plain
                }
            };
            lines.push(vec![
                cell(format!(" {address}: "), Style::Plain),
                cell(" ", caret(false)),
                cell(" ", caret(true)),
            ]);
        }
        let mut inspector = None;
        if self.inspector_enabled && self.extension_resident.is_none() {
            use unicode_width::UnicodeWidthStr;
            let widest = lines
                .iter()
                .map(|line| {
                    line.iter()
                        .map(|cell| cell.columns.unwrap_or_else(|| cell.text.width()))
                        .sum::<usize>()
                })
                .max()
                .unwrap_or_default()
                + 1; // Position bar added by frame().
            if let Some(space) = hiewbie_core::InspectorSpace::code(self.columns, self.rows, widest)
            {
                let selected = rows.iter().find(|row| row.contains(current));
                inspector = Some(self.editor.inspect_code_with_descriptions(
                    space,
                    selected,
                    false,
                    self.instruction_descriptions,
                ));
            }
        }
        Ok(ViewLines {
            lines,
            branches,
            code_row,
            inspector,
        })
    }
}

#[cfg(test)]
#[path = "../../../tests/fixtures/macho_dyld.rs"]
mod reference_fixture;

#[cfg(test)]
#[path = "../../../tests/fixtures/macho_names.rs"]
mod macho_names_fixture;

#[cfg(test)]
#[allow(
    dead_code,
    reason = "The shared PE fixture exposes scenarios for several crates"
)]
#[path = "../../../tests/fixtures/pe_directories.rs"]
mod pe_checksum_fixture;

#[cfg(test)]
#[allow(dead_code, reason = "Shared executable fixture coverage is selective")]
#[path = "../../../tests/fixtures/elf_compression.rs"]
mod elf_compression_fixture;

#[cfg(test)]
#[allow(dead_code, reason = "Shared executable fixture coverage is selective")]
#[path = "../../../tests/fixtures/linear_images.rs"]
mod linear_fixture;

#[cfg(test)]
#[path = "../../../tests/fixtures/avr_images.rs"]
mod avr_images;

#[cfg(test)]
#[path = "../../../tests/fixtures/gameboy_images.rs"]
mod gameboy_images;

#[cfg(test)]
#[path = "../../../tests/fixtures/esp_images.rs"]
#[allow(dead_code, reason = "shared fixtures")]
mod esp_images;

#[cfg(test)]
#[path = "../../../tests/fixtures/gba_images.rs"]
#[allow(dead_code, reason = "shared fixtures")]
mod gba_images;

#[cfg(test)]
#[allow(dead_code, reason = "Shared executable fixture coverage is selective")]
#[path = "../../../tests/fixtures/isa_images.rs"]
mod isa_images;

#[cfg(test)]
#[allow(dead_code, reason = "Shared executable fixture coverage is selective")]
#[path = "../../../tests/fixtures/descriptor_images.rs"]
mod descriptor_images;

#[cfg(test)]
#[path = "../../../tests/fixtures/coff_objects.rs"]
#[allow(dead_code, reason = "shared fixtures")]
mod coff_objects;

#[cfg(test)]
#[path = "../../../tests/fixtures/object_images.rs"]
#[allow(dead_code, reason = "shared fixtures")]
mod object_images;

#[cfg(test)]
#[allow(dead_code, reason = "Shared executable fixture coverage is selective")]
#[path = "../../../tests/fixtures/toy_machine_images.rs"]
mod toy_machine_images;

#[cfg(test)]
#[allow(dead_code, reason = "Shared executable fixture coverage is selective")]
#[path = "../../../tests/fixtures/ne_images.rs"]
mod ne_fixture;

#[cfg(test)]
mod tests {
    mod search;
    mod search_encoding;

    use super::*;
    use hiewbie_core::formats::VirtualAddress;
    use hiewbie_core::instructions::DecodeMode;
    use hiewbie_core::{DisplayBaseRequest, MemorySource, RowKey};

    /// The rows of the frame with one space in place of each gap.
    fn decode_rows(frame: &Frame) -> Vec<String> {
        let text = |line: &Vec<Cell>| {
            let cells = line.iter().map(|cell| cell.text.as_str());
            let row = cells.collect::<String>();
            row.split_whitespace().collect::<Vec<_>>().join(" ")
        };
        frame.lines.iter().map(text).collect()
    }

    #[test]
    fn sass_is_explicit_and_uses_the_browsers_normal_decode_navigation() {
        let plugin = include_bytes!("../../../plugins/sass/sass.hxe");
        let bytes = include_bytes!("../../../tests/fixtures/gpu/sass-sm90.cubin");
        for image in [
            &include_bytes!("../../../tests/fixtures/gpu/sass-sm80.cubin")[..],
            &include_bytes!("../../../tests/fixtures/gpu/sass-sm90a.cubin")[..],
            &bytes[..],
        ] {
            let mut session = Session::new(MemorySource::new(image.to_vec()));
            session.register_extension(plugin);
            session.request(Request::Inspect {
                visible: true,
                record_page: None,
            });
            let frame = session.frame();
            assert!(frame.analysis.unwrap().machine_decoder.is_none());
            assert!(!frame.profile.contains("sass"));
            if image != bytes {
                request(
                    &mut session,
                    r#"{"action":"named","id":"analysis.set-architecture","arguments":{"mode":"sass.sm90"}}"#,
                );
                request(&mut session, r#"{"action":"mode","mode":"decode"}"#);
                session.request(Request::Goto {
                    input: "B70".into(),
                });
                let frame = session.frame();
                let rows = decode_rows(&frame);
                assert!(
                    !rows.is_empty() && !rows.iter().any(|row| row.contains("BRA")),
                    "{rows:?}"
                );
                assert!(frame.extension_results.is_none());
            }
        }
        let mut session = Session::new(MemorySource::new(bytes.to_vec()));
        session.register_extension(plugin);
        request(
            &mut session,
            r#"{"action":"named","id":"analysis.set-architecture","arguments":{"mode":"sass.sm90"}}"#,
        );
        request(&mut session, r#"{"action":"mode","mode":"decode"}"#);
        session.request(Request::Goto {
            input: "B70".into(),
        });
        let frame = session.frame();
        let rows = decode_rows(&frame);
        assert!(
            rows.iter()
                .any(|row| row.contains("@P1 BRA") && row.contains("00000AF0")),
            "{rows:?}"
        );
        session.request(Request::Resize {
            columns: 175,
            rows: 34,
        });
        session.request(Request::ToggleInspector);
        let panel = session.frame().inspector.unwrap();
        let text = panel.lines.join("\n");
        assert!(text.contains("│ 00000AF0  81 79 06 04 04 00 00 00"));
        assert!(text.contains("│           00 59 1F 0C 00 A8 2E 00"));
        assert!(text.contains("│ LDG.E.STRONG.SYS R6,desc[UR4][R4.64]"));
        assert!(text.contains("│ 00000B10"));
        assert!(!text.contains("│ 00000B20"));
        assert_eq!(panel.byte_spans.len(), 6);
        assert_eq!(session.editor.cursor().get(), 0xb70);
        for (command, offset) in [
            (
                Request::Move {
                    direction: 1,
                    row: true,
                    page: false,
                },
                0xb80,
            ),
            (
                Request::Move {
                    direction: -1,
                    row: true,
                    page: false,
                },
                0xb70,
            ),
            (Request::Follow { label: '1' }, 0xaf0),
            (Request::ReturnBranch, 0xb70),
        ] {
            session.request(command);
            let frame = session.frame();
            assert!(!frame.request_failed, "{}", frame.status);
            assert_eq!(frame.mode, "Decode");
            assert_eq!(session.editor.cursor().get(), offset);
            assert!(frame.extension_results.is_none());
        }
        // The target of the next branch has an ISETP and a conditional
        // branch. Do not preview the instruction past the end of the block.
        session.request(Request::Goto {
            input: "B90".into(),
        });
        let text = session.frame().inspector.unwrap().lines.join("\n");
        assert!(text.contains("│ 00000C00"));
        assert!(text.contains("│ 00000C10"));
        assert!(!text.contains("│ 00000C20"));
        assert!(!session.dirty());
    }

    #[test]
    fn browser_decode_renders_rust_names_and_keeps_raw_row_details() {
        use macho_names_fixture::{LONG, RUST_NAME, RUST_SYMBOL, START, program_with_long_name};

        let mut session = Session::new(MemorySource::new(program_with_long_name(RUST_SYMBOL)));
        session.request(Request::Resize {
            columns: 220,
            rows: 25,
        });
        request(&mut session, r#"{"action":"mode","mode":"decode"}"#);
        request(
            &mut session,
            &format!(r#"{{"action":"goto","input":"{START:X}"}}"#),
        );
        let rows = decode_rows(&session.frame());
        assert!(
            rows.iter()
                .any(|row| row.contains(&format!("call {RUST_NAME} --"))),
            "{rows:#?}"
        );
        request(
            &mut session,
            &format!(r#"{{"action":"goto","input":"{LONG:X}"}}"#),
        );
        let frame = session.frame();
        assert_eq!(frame.cursor, format!("{LONG:016X}"));
        let rows = decode_rows(&frame);
        assert!(
            rows.iter().any(|row| row.contains("hiew_…ction_target:")),
            "{rows:#?}"
        );
        assert!(
            frame
                .code_row
                .iter()
                .any(|(label, name)| *label == "Name" && name == RUST_SYMBOL)
        );
    }

    #[test]
    fn browser_qualifies_compiler_symbols_and_retains_the_originals() {
        use macho_names_fixture::{LONG, READABLE_BINARY_LABELS, START, program_with_long_name};
        for (symbol, readable) in READABLE_BINARY_LABELS {
            let mut session = Session::new(MemorySource::new(program_with_long_name(symbol)));
            session.request(Request::Resize {
                columns: 235,
                rows: 25,
            });
            request(&mut session, r#"{"action":"mode","mode":"decode"}"#);
            request(
                &mut session,
                &format!(r#"{{"action":"goto","input":"{START:X}"}}"#),
            );
            let rows = decode_rows(&session.frame());
            assert!(
                rows.iter().any(|row| row.contains("call")
                    && row.contains(readable)
                    && row.contains("--↓")),
                "{rows:#?}"
            );
            request(
                &mut session,
                &format!(r#"{{"action":"goto","input":"{LONG:X}"}}"#),
            );
            assert!(
                session
                    .frame()
                    .code_row
                    .iter()
                    .any(|(label, name)| *label == "Name" && name == symbol)
            );
        }
    }

    #[test]
    fn browser_wide_decode_formats_headers_and_follows_checked_offsets() {
        let mut session = Session::new(MemorySource::new(macho_names_fixture::program()));
        session.request(Request::Resize {
            columns: 220,
            rows: 25,
        });
        session.inspector_enabled = true;
        request(&mut session, r#"{"action":"mode","mode":"decode"}"#);
        let frame = session.frame();
        let rows = decode_rows(&frame);
        assert!(rows[0].contains("Mach-O magic"), "{rows:#?}");
        assert!(
            rows.iter().any(|row| row.contains("LC_SEGMENT_64")),
            "{rows:#?}"
        );
        assert!(frame.branches.iter().all(|branch| {
            branch
                .target
                .as_ref()
                .is_some_and(|target| target.ends_with("(Hex)"))
        }));
        let inspector = frame.inspector.unwrap();
        assert!(inspector.lines[0].contains("Mach-O header"));
        assert!(inspector.lines.iter().any(|line| line.contains("FEEDFACF")));
        session
            .editor
            .dispatch(Command::Goto(FileOffset::new(0x73)))
            .unwrap();
        let frame = session.frame();
        let rows = decode_rows(&frame);
        assert!(rows[0].contains("00000068:"), "{rows:#?}");
        assert!(rows[0].contains("5F5F7465787400000000000000000000"));
        assert!(rows[0].contains("Section[1].Name"));
        assert_eq!(session.editor.cursor().get(), 0x73);
        let inspector = frame.inspector.unwrap();
        assert!(inspector.lines.contains(&"│ Value \"__text\"".into()));
        assert!(
            inspector
                .lines
                .contains(&"│ Bytes 5F5F7465787400000000000000000000".into())
        );
        let field = FileOffset::new(0x99);
        session.editor.dispatch(Command::Goto(field)).unwrap();
        let frame = session.frame();
        let destination = frame
            .branches
            .iter()
            .find(|branch| branch.source == "0000000000000098")
            .unwrap();
        assert_eq!(
            destination.target.as_deref(),
            Some("0000000000000470 (Hex)")
        );
        session.request(Request::Follow {
            label: destination.label,
        });
        assert_eq!(session.editor.cursor().get(), 0x470);
        assert_eq!(session.editor.mode(), ViewMode::Hex);
        session.request(Request::ReturnBranch);
        assert_eq!(session.editor.cursor(), field);

        session
            .editor
            .dispatch(Command::Goto(FileOffset::new(0x470)))
            .unwrap();
        let frame = session.frame();
        assert_eq!(frame.code_section.as_deref(), Some("__TEXT > __text"));
        let rows = decode_rows(&frame);
        assert!(rows[0].contains("__TEXT,__text:"), "{rows:#?}");
    }

    /// The section of the code has 90h bytes in memory and 200h in the file.
    /// Two loads and a jump into the section without file bytes stand behind
    /// the 90h bytes.
    fn image_with_a_cave() -> Vec<u8> {
        let mut image = vec![0; 0x800];
        let mut put = |at: usize, bytes: &[u8]| image[at..at + bytes.len()].copy_from_slice(bytes);
        put(0, b"MZ");
        put(0x3c, &0x80_u32.to_le_bytes());
        put(0x80, b"PE\0\0");
        for (at, value) in [
            (0x84, 0x8664_u16),
            (0x86, 2),
            (0x94, 0xf0),
            (0x96, 0x22),
            (0x98, 0x20b),
            (0xdc, 3),
        ] {
            put(at, &value.to_le_bytes());
        }
        for (at, value) in [
            (0xa8, 0x1000_u32),
            (0xb0, 0x4000_0000),
            (0xb4, 1),
            (0xb8, 0x1000),
            (0xbc, 0x200),
            (0xd0, 0x3000),
            (0xd4, 0x400),
            (0x104, 16),
        ] {
            put(at, &value.to_le_bytes());
        }
        for (at, name, words) in [
            (0x188, b".text", [0x90_u32, 0x1000, 0x200, 0x400]),
            (0x1b0, b".data", [0x1000, 0x2000, 0x200, 0x600]),
        ] {
            put(at, name);
            for (index, word) in words.into_iter().enumerate() {
                put(at + 8 + 4 * index, &word.to_le_bytes());
            }
            put(at + 36, &0x6000_0020_u32.to_le_bytes());
        }
        let code = [
            0x48, 0x8b, 0x05, 0x09, 0x0f, 0, 0, // mov rax,[.140002010]
            0x48, 0x8b, 0x05, 0xf2, 0x11, 0, 0, // mov rax,[.140002300]
            0xe9, 0xed, 0x11, 0, 0, // jmp .140002300
        ];
        put(0x500, &code);
        image
    }

    /// The rows of a view with file offsets and those of Edit agree (#1424,
    /// #1506, #1510).
    #[test]
    fn rows_beside_file_offsets_show_the_place_of_the_data_and_of_a_target() {
        // EB 04 at 204h jumps to 20Ah.
        let mut program = ne_fixture::ne();
        program[0x204..0x206].copy_from_slice(&[0xeb, 4]);
        for (image, at, expected) in [
            (program, 0x204, &["jmps 00000020A"][..]),
            (
                image_with_a_cave(),
                0x500,
                &[
                    "mov rax,[000000610]",
                    "mov rax,[.1`40002300]",
                    "jmp .00000001`40002300",
                ],
            ),
        ] {
            let mut session = Session::new(MemorySource::new(image));
            session.dispatch(Command::SetMode(ViewMode::Code)).unwrap();
            let goto = Command::Goto(FileOffset::new(at));
            session.dispatch(goto).unwrap();
            session.dispatch(Command::ToggleFileOffsets).unwrap();
            for editing in [false, true] {
                if editing {
                    session.dispatch(Command::BeginEdit).unwrap();
                }
                assert_eq!(session.editor.is_editing(), editing);
                let rows = decode_rows(&session.frame());
                for (row, text) in rows.iter().zip(expected) {
                    assert!(row.contains(text), "{text}: {rows:?}");
                }
            }
        }
    }

    /// HIEW 8.63 opens Search when Shift+F7 has no query to repeat; the
    /// browser frame asks the page to do so once, without a status.
    #[test]
    fn entry_from_decode_follows_a_function_descriptor() {
        use descriptor_images::{CODE, CODE_AT, DATA, DATA_AT, descriptor, pe};
        let open = |code| {
            let image = pe(DATA, &descriptor(code, false));
            let mut session = Session::new(MemorySource::new(image));
            session.dispatch(Command::SetMode(ViewMode::Code)).unwrap();
            session.dispatch(Command::GotoEntry).unwrap();
            session.analysis_visible = true;
            let entry = session.analysis_frame().unwrap().entry_code;
            let place = (session.editor.cursor().get(), session.editor.mode());
            (place, entry.unwrap(), session.status)
        };
        let (place, entry, status) = open(CODE + 0x10);
        assert_eq!(place, (CODE_AT + 0x10, ViewMode::Code));
        assert_eq!(entry, "0000000000401010");
        assert!(!status.contains("descriptor"), "{status}");
        let (place, entry, status) = open(DATA);
        assert_eq!(place, (DATA_AT, ViewMode::Hex));
        assert_eq!(entry, "unresolved");
        assert!(status.ends_with("names data"), "{status}");
    }

    #[test]
    fn search_repeat_without_a_query_asks_the_page_for_search() {
        let mut session = Session::new(MemorySource::new(b"a--a--a".to_vec()));
        request(&mut session, r#"{"action":"search_repeat"}"#);
        let frame = session.frame();
        assert!(frame.search_prompt);
        assert!(
            !frame.status.contains("No previous search"),
            "{}",
            frame.status
        );
        assert!(!session.editor.is_searching());
        request(&mut session, r#"{"action":"goto","input":"1"}"#);
        assert!(!session.frame().search_prompt);
        request(
            &mut session,
            r#"{"action":"search","input":"61","hex":true,"backward":false,"insensitive":false,"block":false}"#,
        );
        while session.editor.is_searching() {
            session.request(Request::SearchStep);
        }
        request(&mut session, r#"{"action":"search_repeat"}"#);
        assert!(!session.frame().search_prompt);
        assert!(session.editor.is_searching());
    }

    fn request<S: ByteSource>(session: &mut Session<S>, json: &str) {
        session.request(serde_json::from_str(json).unwrap());
    }

    fn file_set_hits<S: ByteSource>(session: &mut Session<S>, ticket: u32) -> Vec<FileSetHitFrame> {
        let mut hits = Vec::new();
        for _ in 0..128 {
            session.request(Request::FileSetSearchStep { ticket });
            let frame = session.frame().file_set_search.unwrap();
            if let Some(hit) = frame.hit {
                hits.push(hit);
            }
            if matches!(frame.state, "complete" | "partial" | "canceled" | "failed") {
                return hits;
            }
        }
        panic!("file-set search did not finish within the bounded test steps");
    }

    const PLUGIN_ARTIFACT: &[u8] =
        include_bytes!("../../../examples/plugins/int3-runs/int3-runs.hxe");

    fn repack_extension(bytes: &[u8], update: impl FnOnce(&str) -> String) -> Vec<u8> {
        let artifact = hiewbie_core::extensions::Artifact::parse(bytes).unwrap();
        hiewbie_core::extensions::pack(&update(artifact.manifest()), Some(&artifact.module_bytes()))
            .unwrap()
    }

    fn padding_sample() -> Vec<u8> {
        let mut bytes = vec![0x90; 0x40];
        bytes[0x10..0x14].fill(0xcc);
        bytes[0x20..0x23].fill(0xcc);
        bytes[0x38..0x40].fill(0xcc);
        bytes
    }

    fn session_with_plugin() -> Session<MemorySource> {
        let mut session = Session::new(MemorySource::new(padding_sample()));
        session.register_extension(PLUGIN_ARTIFACT);
        let frame = session.frame();
        assert!(!frame.request_failed, "{}", frame.status);
        session
    }

    #[test]
    fn browser_starts_raw_code_in_its_detected_architecture() {
        const CODE: &[u8] = include_bytes!("../../../tests/fixtures/raw_code/aarch64.bin");
        let mut session = Session::new(MemorySource::new(CODE.to_vec()));
        request(&mut session, r#"{"action":"mode","mode":"decode"}"#);
        assert_eq!(session.frame().profile, "aarch64");
        request(
            &mut session,
            r#"{"action":"named","id":"analysis.set-architecture","arguments":{"mode":"x86-64"}}"#,
        );
        assert_eq!(session.frame().profile, "x86-64");
    }

    #[test]
    fn browser_lists_and_uses_an_extension_decoder_once_it_is_loaded() {
        const CHIP8: &[u8] =
            include_bytes!("../../../examples/plugins/chip8-decoder/chip8-decoder.hxe");
        let program = vec![0x00, 0xe0, 0xa2, 0x06, 0x12, 0x00, 0xf0, 0x90];
        let mut session = Session::new(MemorySource::new(program));
        session.request(Request::Inspect {
            visible: true,
            record_page: None,
        });
        assert!(session.frame().analysis.unwrap().architectures.is_empty());
        request(
            &mut session,
            r#"{"action":"named","id":"analysis.set-architecture","arguments":{"mode":"chip8-decoder.chip8"}}"#,
        );
        let refused = session.frame();
        assert!(refused.request_failed);
        assert!(
            refused
                .status
                .contains("No loaded extension decodes chip8-decoder.chip8"),
            "{}",
            refused.status
        );

        session.register_extension(CHIP8);
        let frame = session.frame();
        assert!(!frame.request_failed, "{}", frame.status);
        let analysis = frame.analysis.unwrap();
        let [architecture] = &analysis.architectures[..] else {
            panic!("expected one architecture: {:?}", analysis.architectures);
        };
        assert_eq!(architecture.mode, "chip8-decoder.chip8");
        assert_eq!(architecture.title, "CHIP-8");
        assert_eq!(
            architecture.profiles[1],
            (
                "chip8-decoder.chip8.schip".to_owned(),
                "SUPER-CHIP 1.1".to_owned()
            )
        );
        request(
            &mut session,
            r#"{"action":"named","id":"analysis.set-raw-base","arguments":{"address":"0x200"}}"#,
        );
        request(
            &mut session,
            r#"{"action":"named","id":"analysis.set-architecture","arguments":{"mode":"chip8-decoder.chip8"}}"#,
        );
        request(
            &mut session,
            r#"{"action":"named","id":"analysis.set-cpu-profile","arguments":{"profile":"chip8-decoder.chip8.schip"}}"#,
        );
        request(&mut session, r#"{"action":"mode","mode":"decode"}"#);
        let frame = session.frame();
        assert!(!frame.request_failed, "{}", frame.status);
        assert_eq!(
            frame.profile,
            "chip8-decoder.chip8 chip8-decoder.chip8.schip"
        );
        let text = decode_rows(&frame);
        for expected in ["CLS", "LD I, #206", "JP #200"] {
            assert!(
                text.iter().any(|line| line.contains(expected)),
                "{expected}: {text:#?}"
            );
        }
        session.request(Request::Resize {
            columns: 180,
            rows: 25,
        });
        session.request(Request::ToggleInspector);
        let description = session.frame().inspector.unwrap();
        assert!(
            description
                .lines
                .iter()
                .any(|line| line.contains("Clears the display."))
        );
        session.request(Request::SetInstructionDescriptions { enabled: false });
        let description = session.frame().inspector.unwrap();
        assert!(
            !description
                .lines
                .iter()
                .any(|line| line.contains("Clears the display."))
        );
        assert_eq!(
            session.frame().analysis.unwrap().profile_mode.as_deref(),
            Some("chip8-decoder.chip8")
        );
    }

    #[test]
    fn browser_decodes_a_raw_6502_image_with_the_plugin() {
        const MOS6502: &[u8] = include_bytes!("../../../plugins/mos6502/mos6502.hxe");
        let image = vec![0x20, 6, 8, 0xd0, 0xfe, 0xea, 0x80, 0xf8];
        let mut session = Session::new(MemorySource::new(image));
        session.register_extension(MOS6502);
        for command in [
            r#"{"action":"named","id":"analysis.set-raw-base","arguments":{"address":"0x800"}}"#,
            r#"{"action":"named","id":"analysis.set-architecture","arguments":{"mode":"mos6502.mos6502"}}"#,
            r#"{"action":"named","id":"analysis.set-cpu-profile","arguments":{"profile":"mos6502.mos6502.65c02"}}"#,
            r#"{"action":"mode","mode":"decode"}"#,
        ] {
            request(&mut session, command);
            let frame = session.frame();
            assert!(!frame.request_failed, "{command}: {}", frame.status);
        }
        let text = decode_rows(&session.frame());
        for expected in ["JSR $0806", "BNE $0803", "NOP", "BRA $0800"] {
            assert!(
                text.iter().any(|line| line.contains(expected)),
                "{expected}: {text:#?}"
            );
        }
    }

    #[test]
    fn browser_decodes_a_game_boy_cartridge_through_the_selected_bank() {
        use super::gameboy_images;
        const GAMEBOY: &[u8] = include_bytes!("../../../plugins/gameboy/gameboy.hxe");
        let mut session = Session::new(MemorySource::new(gameboy_images::cartridge(1, 4)));
        let goto = |session: &mut Session<MemorySource>, input: &str| {
            session.request(Request::Goto {
                input: input.into(),
            });
            session.frame()
        };
        let choose = r#"{"action":"named","id":"analysis.set-architecture","arguments":{"mode":"gameboy.sm83"}}"#;
        request(&mut session, choose);
        assert!(session.frame().request_failed);
        session.register_extension(GAMEBOY);
        request(&mut session, choose);
        let frame = session.frame();
        assert!(!frame.request_failed, "{}", frame.status);

        let frame = goto(&mut session, ".4000");
        assert!(frame.request_failed);
        assert!(
            frame.status.contains("has no file bytes"),
            "{}",
            frame.status
        );
        let bank =
            r#"{"action":"named","id":"analysis.select-bank","arguments":{"slot":0,"bank":3}}"#;
        request(&mut session, bank);
        let frame = goto(&mut session, ".4000");
        assert!(!frame.request_failed, "{}", frame.status);
        assert_eq!(frame.cursor, "000000000000C000");

        goto(&mut session, ".150");
        request(&mut session, r#"{"action":"mode","mode":"decode"}"#);
        let text = decode_rows(&session.frame());
        for expected in ["CALL $4000", "LDH ($FF44),A", "LD (HL+),A", "SWAP A"] {
            assert!(
                text.iter().any(|line| line.contains(expected)),
                "{expected}: {text:#?}"
            );
        }
    }

    /// The address map gives the file offsets of a cartridge (#1432).
    #[test]
    fn browser_rows_of_a_cartridge_have_file_offsets_from_its_map() {
        const GBA: &[u8] = include_bytes!("../../../plugins/gba/gba.hxe");
        let mut session = Session::new(MemorySource::new(super::gba_images::image()));
        session.register_extension(GBA);
        session.dispatch(Command::SetMode(ViewMode::Code)).unwrap();
        let goto = Command::Goto(FileOffset::new(0xec));
        session.dispatch(goto).unwrap();
        let mut check = |command, literal: &str, address: &str, branch: &str| {
            session.dispatch(command).unwrap();
            let rows = decode_rows(&session.frame());
            assert!(rows[0].contains(literal), "{literal}: {rows:?}");
            assert!(rows[1].contains(address), "{address}: {rows:?}");
            assert!(rows[3].contains(branch), "{branch}: {rows:?}");
        };
        check(
            Command::BeginEdit,
            "[000000104]",
            "r2,0000000FD",
            "b .08001000",
        );
        check(
            Command::DiscardEdit,
            "[008000104]",
            "r2,0080000FD",
            "b 008001000",
        );
    }

    #[test]
    fn browser_assembles_with_the_address_of_a_bookmark() {
        let mut session = Session::new(MemorySource::new(vec![0x90; 64]));
        for command in [
            r#"{"action":"named","id":"analysis.set-architecture","arguments":{"mode":"x86-32"}}"#,
            r#"{"action":"mode","mode":"decode"}"#,
            r#"{"action":"goto","input":"20"}"#,
            r#"{"action":"bookmark","operation":"store"}"#,
            r#"{"action":"goto","input":"0"}"#,
            r#"{"action":"begin"}"#,
        ] {
            request(&mut session, command);
            let frame = session.frame();
            assert!(!frame.request_failed, "{command}: {}", frame.status);
        }
        let mut review = |input: &str| {
            session.request(Request::AssemblyReview {
                ticket: 1,
                input: input.into(),
                candidate: 0,
                span: None,
                pad: false,
            });
            session.frame().assembly_review.unwrap()
        };
        assert_eq!(
            review("call $1").comparison.as_deref(),
            Some("Before\n90 90 90 90 90\nAfter\nE8 1B 00 00 00")
        );
        assert_eq!(
            review("call $2").error.as_deref(),
            Some("Bookmark 2 is empty")
        );
    }

    #[test]
    fn browser_reviews_an_avr_instruction_of_the_plugin_assembler() {
        const AVR: &[u8] = include_bytes!("../../../plugins/avr/avr.hxe");
        let original = super::avr_images::acceptance();
        let mut session = Session::new(MemorySource::new(original.clone()));
        session.register_extension(AVR);
        for command in [
            r#"{"action":"named","id":"analysis.set-architecture","arguments":{"mode":"avr.avr"}}"#,
            r#"{"action":"mode","mode":"decode"}"#,
            r#"{"action":"goto","input":"4"}"#,
            r#"{"action":"begin"}"#,
        ] {
            request(&mut session, command);
            let frame = session.frame();
            assert!(!frame.request_failed, "{command}: {}", frame.status);
        }
        request(&mut session, r#"{"action":"assembly_seed","ticket":1}"#);
        assert_eq!(
            session.frame().assembly_seed.unwrap().source,
            "ldi r16,0x2a"
        );
        let review = |session: &mut Session<MemorySource>, ticket: u32, input: &str, span| {
            session.request(Request::AssemblyReview {
                ticket,
                input: input.into(),
                candidate: 0,
                span,
                pad: false,
            });
            session.frame().assembly_review.unwrap()
        };
        // A longer instruction names the bytes it takes from the next one, and
        // the two bytes of the old one are too few for it.
        let longer = review(&mut session, 1, "jmp 0x0", None);
        assert_eq!(
            longer.comparison.as_deref(),
            Some("Before\n0A E2 08 95\nAfter\n0C 94 00 00")
        );
        assert_eq!(longer.following, 2);
        let refused = review(&mut session, 2, "jmp 0x0", Some(2));
        assert!(refused.comparison.is_none());
        assert!(
            refused.error.as_deref().unwrap().contains("needs 4 bytes"),
            "{:?}",
            refused.error
        );
        request(&mut session, r#"{"action":"assembly_apply","ticket":2}"#);
        assert!(!session.frame().dirty);

        let changed = review(&mut session, 3, "ldi r16,2b", None);
        assert_eq!(
            changed.comparison.as_deref(),
            Some("Before\n0A E2\nAfter\n0B E2")
        );
        assert_eq!(changed.following, 0);
        assert!(!session.frame().dirty);
        let read = |session: &mut Session<MemorySource>| {
            let mut bytes = vec![0; 8];
            session
                .editor
                .document_mut()
                .read_at(FileOffset::new(0), &mut bytes)
                .unwrap();
            bytes
        };
        let mut expected = original.clone();
        expected[4] = 0x0b;
        request(&mut session, r#"{"action":"assembly_apply","ticket":3}"#);
        assert!(session.frame().assembly_review.unwrap().applied);
        assert_eq!(read(&mut session), expected);
        request(&mut session, r#"{"action":"undo"}"#);
        assert!(!session.frame().dirty);
        assert_eq!(read(&mut session), original);
        request(&mut session, r#"{"action":"redo"}"#);
        assert_eq!(read(&mut session), expected);
        // The download is one patch of one byte at offset 4.
        let patch = [&4_u64.to_le_bytes()[..], &1_u32.to_le_bytes(), &[0x0b]].concat();
        assert_eq!(session.export().unwrap(), patch);
    }

    #[test]
    fn browser_follows_the_entry_and_bx_of_a_gba_cartridge() {
        const GBA: &[u8] = include_bytes!("../../../plugins/gba/gba.hxe");
        let mut session = Session::new(MemorySource::new(super::gba_images::image()));
        let named = |session: &mut Session<MemorySource>, id: &str, arguments: &str| {
            let json = format!(r#"{{"action":"named","id":"{id}","arguments":{{{arguments}}}}}"#);
            request(session, &json);
            session.frame()
        };
        let text = |session: &mut Session<MemorySource>| decode_rows(&session.frame());
        let goto = |session: &mut Session<MemorySource>, input: &str| {
            session.request(Request::Goto {
                input: input.into(),
            });
            session.frame()
        };
        let choose = ("analysis.set-architecture", r#""mode":"gba.thumb""#);
        assert!(named(&mut session, choose.0, choose.1).request_failed);
        session.register_extension(GBA);

        // The map gives the address and the decoder of the entry branch.
        let frame = goto(&mut session, ".8000000");
        assert!(!frame.request_failed, "{}", frame.status);
        request(&mut session, r#"{"action":"mode","mode":"decode"}"#);
        let rows = text(&mut session);
        assert!(rows[0].contains("b .0080000C0"), "{rows:#?}");
        let follow = r#""index":1"#;
        let frame = named(&mut session, "navigate.follow-branch", follow);
        assert!(!frame.request_failed, "{}", frame.status);
        assert_eq!(frame.cursor, "00000000000000C0");

        goto(&mut session, ".8000108");
        let frame = named(&mut session, choose.0, choose.1);
        assert!(!frame.request_failed, "{}", frame.status);
        let rows = text(&mut session);
        assert!(rows[0].contains("bx pc"), "{rows:#?}");
        let frame = named(&mut session, "navigate.follow-branch", follow);
        assert_eq!(frame.cursor, "000000000000010C", "{}", frame.status);
        let rows = text(&mut session);
        assert!(rows[0].contains("bx lr"), "{rows:#?}");

        // The same bytes as a multiboot image.
        let frame = named(&mut session, "analysis.select-bank", r#""slot":0,"bank":1"#);
        assert!(!frame.request_failed, "{}", frame.status);
        let frame = goto(&mut session, ".20000c0");
        assert!(!frame.request_failed, "{}", frame.status);
        assert_eq!(frame.cursor, "00000000000000C0");
        assert!(goto(&mut session, ".8000000").request_failed);
    }

    #[test]
    fn browser_opens_an_esp_image_at_its_entry_point() {
        use super::esp_images as images;
        const XTENSA: &[u8] = include_bytes!("../../../plugins/xtensa/xtensa.hxe");
        let mut session = Session::new(MemorySource::new(images::esp32()));
        let named = |session: &mut Session<MemorySource>, id: &str, arguments: &str| {
            let json = format!(r#"{{"action":"named","id":"{id}","arguments":{{{arguments}}}}}"#);
            request(session, &json);
            session.frame()
        };
        let choose = ("analysis.set-architecture", r#""mode":"xtensa.xtensa""#);
        assert!(named(&mut session, choose.0, choose.1).request_failed);
        session.register_extension(XTENSA);
        // The first frame behind the load has the addresses.
        let rows = decode_rows(&session.frame());
        assert!(rows[2].contains(" 3FFB0000` 05 00 00 00"), "{rows:#?}");

        // The header gives the entry point and the chip, and the segments the
        // addresses.
        let frame = named(&mut session, "navigate.entry", "");
        assert!(!frame.request_failed, "{}", frame.status);
        assert_eq!(frame.cursor, "0000000000000038");
        request(&mut session, r#"{"action":"mode","mode":"decode"}"#);
        let frame = session.frame();
        assert_eq!(frame.profile, "xtensa.xtensa xtensa.xtensa.esp32");
        let rows = decode_rows(&frame);
        for (row, expected) in [
            ".40080008: 364100 entry a1,32",
            ".4008000B: 21FDFF l32r a2,0x40080000 --↑1",
            ".4008000E: 3802 l32i.n a3,a2,0",
            ".40080010: A50100 call8 .04008002C --↓2",
        ]
        .into_iter()
        .enumerate()
        {
            assert!(rows[row].ends_with(expected), "{expected}: {rows:#?}");
        }

        // The call, the literal and the ways back.
        for (index, target) in [(2, images::LOCAL_OFFSET), (1, images::LITERAL_OFFSET)] {
            let follow = format!(r#""index":{index}"#);
            let frame = named(&mut session, "navigate.follow-branch", &follow);
            assert!(!frame.request_failed, "{}", frame.status);
            assert_eq!(frame.cursor, format!("{target:016X}"));
            let frame = named(&mut session, "navigate.return-branch", "");
            assert_eq!(frame.cursor, "0000000000000038", "{}", frame.status);
        }

        // Another chip lacks the registers' window.
        let cpu = r#""profile":"xtensa.xtensa.esp8266""#;
        let frame = named(&mut session, "analysis.set-cpu-profile", cpu);
        assert!(!frame.request_failed, "{}", frame.status);
        let rows = decode_rows(&frame);
        assert!(
            rows[0].ends_with("#UNK ; Windowed Register Option"),
            "{rows:#?}"
        );
    }

    #[test]
    fn browser_decodes_riscv_with_the_plugin() {
        use super::isa_images as images;
        const RISCV: &[u8] = include_bytes!("../../../plugins/riscv/riscv.hxe");
        let header = images::Header {
            machine: images::EM_RISCV,
            wide: true,
            big: false,
            flags: 5,
        };
        let image = images::elf(header, &images::RISCV);
        let mut session = Session::new(MemorySource::new(image));
        session.register_extension(RISCV);
        session.request(Request::Goto {
            input: "100".into(),
        });
        request(&mut session, r#"{"action":"mode","mode":"decode"}"#);
        let frame = session.frame();
        assert_eq!(frame.profile, "riscv.riscv riscv.riscv.rv64gc");
        let text = decode_rows(&frame);
        for expected in [
            "jal .00001010C --↓1",
            "beqz a0,.000010100 --↑2",
            "li a0,5",
            "ret",
            "addi sp,sp,-16",
            "ld a5,8(sp)",
            "ecall",
            "j .000010100 --↑2",
        ] {
            assert!(
                text.iter().any(|line| line.contains(expected)),
                "{expected}: {text:#?}"
            );
        }
    }

    #[test]
    fn browser_decodes_mips_and_micromips_with_the_plugin() {
        use super::isa_images as images;
        const MIPS: &[u8] = include_bytes!("../../../plugins/mips/mips.hxe");
        let header = |flags| images::Header {
            machine: images::EM_MIPS,
            wide: false,
            big: true,
            flags,
        };
        for (image, profile, expected) in [
            (
                images::elf(header(0x7400_1000), &images::MIPS16),
                "mips.mips mips.mips.mips32r2",
                [
                    "jalx .000010110 --↓1",
                    "nop ; delay slot",
                    "beqz v0,.000010100 --↑2",
                ],
            ),
            (
                images::elf_at(
                    header(0x7200_1000),
                    images::ELF_CODE | 1,
                    &images::MICROMIPS,
                ),
                "mips.micromips mips.micromips.32",
                ["addiu sp,sp,-32", "jal .000010100", "bnezc a0,.000010100"],
            ),
        ] {
            let mut session = Session::new(MemorySource::new(image));
            session.register_extension(MIPS);
            session.request(Request::Goto {
                input: "100".into(),
            });
            request(&mut session, r#"{"action":"mode","mode":"decode"}"#);
            let frame = session.frame();
            assert_eq!(frame.profile, profile);
            let text = decode_rows(&frame);
            for expected in expected {
                assert!(
                    text.iter().any(|line| line.contains(expected)),
                    "{expected}: {text:#?}"
                );
            }
        }
    }

    #[test]
    fn browser_decodes_loongarch_with_the_plugin() {
        use super::isa_images as images;
        const LOONGARCH: &[u8] = include_bytes!("../../../plugins/loongarch/loongarch.hxe");
        let header = images::Header {
            machine: images::EM_LOONGARCH,
            wide: true,
            big: false,
            flags: 0x43,
        };
        let image = images::elf(header, &images::LOONGARCH);
        let mut session = Session::new(MemorySource::new(image));
        session.register_extension(LOONGARCH);
        session.request(Request::Goto {
            input: "100".into(),
        });
        request(&mut session, r#"{"action":"mode","mode":"decode"}"#);
        let frame = session.frame();
        assert_eq!(
            frame.profile,
            "loongarch.loongarch loongarch.loongarch.la64"
        );
        let text = decode_rows(&frame);
        for expected in [
            "bl .000010118 --↓1",
            "beqz $a0,.000010100 --↑2",
            "add.d $a0,$a0,$a1",
            "ret",
            "b .000010100 --↑2",
        ] {
            assert!(
                text.iter().any(|line| line.contains(expected)),
                "{expected}: {text:#?}"
            );
        }
    }

    #[test]
    fn browser_decodes_ia64_with_the_plugin() {
        use super::isa_images as images;
        const IA64: &[u8] = include_bytes!("../../../plugins/ia64/ia64.hxe");
        let image = images::pe(images::PE_IA64, true, &images::IA64);
        let mut session = Session::new(MemorySource::new(image));
        session.register_extension(IA64);
        session.request(Request::Goto {
            input: format!("{:x}", images::PE_OFFSET),
        });
        request(&mut session, r#"{"action":"mode","mode":"decode"}"#);
        let frame = session.frame();
        assert_eq!(frame.profile, "ia64.ia64 ia64.ia64.itanium");
        let text = decode_rows(&frame);
        let call = format!(
            "B br.call.sptk.many b0=.{:09X} ;; --↓3",
            images::PE_CODE + images::IA64_FUNCTION
        );
        assert_eq!(frame.address_copy.as_deref(), Some(".00000000`00401000"));
        for expected in [
            ".00401000:┌0100190A80 ",
            "M alloc r32=ar.pfs,6,5,0",
            ":│0510020062 I ",
            "I adds r12=-16,r12 ;;",
            ":└949A78563412400097… X ",
            "X movl r2=0x123456789abcdef0 ;;",
            "M (p06) st8.rel [r15]=r14,-8",
            "F fma.d.s0 f8=f9,f10,f11",
            &call,
        ] {
            assert!(
                text.iter().any(|line| line.contains(expected)),
                "{expected}: {text:#?}"
            );
        }
    }

    /// The text of the first row of Decode and of the row of the cursor.
    fn first_and_selected(session: &mut Session<MemorySource>) -> (String, String) {
        let frame = session.frame();
        let selected = frame.lines.iter().position(|line| {
            line.iter()
                .any(|cell| matches!(cell.style, Style::Selected))
        });
        let rows = decode_rows(&frame);
        let selected = selected.unwrap_or_else(|| panic!("no row of the cursor: {rows:#?}"));
        (rows[0].clone(), rows[selected].clone())
    }

    #[test]
    fn browser_starts_decode_at_the_bundle_of_the_cursor() {
        use super::isa_images as images;
        const IA64: &[u8] = include_bytes!("../../../plugins/ia64/ia64.hxe");
        const UP: &str = r#"{"action":"move","direction":-1,"row":true,"page":false}"#;
        const DOWN: &str = r#"{"action":"move","direction":1,"row":true,"page":false}"#;
        let image = images::pe(images::PE_IA64, true, &images::IA64);
        let mut session = Session::new(MemorySource::new(image));
        session.register_extension(IA64);
        let bundle = images::PE_OFFSET + 0x10;
        // The second instruction takes two slots.
        let of = |byte: u64| if byte < 5 { "M ld8 r14" } else { "X movl r2" };
        for byte in 0..16 {
            request(&mut session, r#"{"action":"mode","mode":"hex"}"#);
            session.request(Request::Goto {
                input: format!("{:x}", bundle + byte),
            });
            request(&mut session, r#"{"action":"mode","mode":"decode"}"#);
            let (first, selected) = first_and_selected(&mut session);
            assert!(first.contains(".00401010:┌"), "{byte}: {first}");
            assert!(selected.contains(of(byte)), "{byte}: {selected}");
            assert_eq!(session.editor.cursor().get(), bundle + byte);

            // Up and Down start from the row of the cursor.
            request(&mut session, UP);
            let (_, selected) = first_and_selected(&mut session);
            let before = if byte < 5 { "I adds r12" } else { "M ld8 r14" };
            assert!(selected.contains(before), "{byte}: {selected}");
            request(&mut session, DOWN);
            let (_, selected) = first_and_selected(&mut session);
            assert!(selected.contains(of(byte)), "{byte}: {selected}");
            assert_eq!(
                session.editor.cursor().get(),
                bundle + if byte < 5 { 0 } else { 5 }
            );
        }
        // An address names a slot, and the movl has the last two.
        session.request(Request::Goto {
            input: ".401012".into(),
        });
        let (first, selected) = first_and_selected(&mut session);
        assert!(first.contains(".00401010:┌"), "{first}");
        assert!(selected.contains("X movl r2"), "{selected}");
    }

    #[test]
    fn browser_starts_decode_at_the_record_of_the_cursor() {
        const TABLE: &[u8] =
            include_bytes!("../../../examples/plugins/opcode-table/opcode-table.hxe");
        const UP: &str = r#"{"action":"move","direction":-1,"row":true,"page":false}"#;
        let mut session = Session::new(MemorySource::new((0..0x40).collect()));
        session.register_extension(TABLE);
        let index = session.frame().extensions.len() - 1;
        let table = b"name Wide\nrecord 4 big\nFF000000 00000000 nop\n";
        session.set_extension_file(index, 0, table.to_vec());
        // Record 0 is at the cursor.
        let goto = |session: &mut Session<MemorySource>, offset: u64| {
            session.request(Request::Goto {
                input: format!("{offset:x}"),
            });
        };
        goto(&mut session, 8);
        request(
            &mut session,
            r#"{"action":"configure_decoder","decoder":"opcode-table.table"}"#,
        );
        let frame = session.frame();
        assert!(!frame.request_failed, "{}", frame.status);
        for start in [0x14, 0x15, 0x17] {
            goto(&mut session, start);
            request(&mut session, r#"{"action":"mode","mode":"decode"}"#);
            for row in [0x14, 0x10, 0xc, 8] {
                let (first, selected) = first_and_selected(&mut session);
                assert!(first.contains(&format!("{row:08X}: ")), "{first}");
                assert_eq!(first, selected);
                request(&mut session, UP);
            }
        }
        // A switch from Hex keeps the byte and shows its record.
        request(&mut session, r#"{"action":"mode","mode":"hex"}"#);
        goto(&mut session, 0x1a);
        request(&mut session, r#"{"action":"mode","mode":"decode"}"#);
        let (first, selected) = first_and_selected(&mut session);
        assert!(first.contains("00000018: "), "{first}");
        assert_eq!(first, selected);
        assert_eq!(session.editor.cursor().get(), 0x1a);
    }

    #[test]
    fn browser_steps_up_to_the_start_of_an_aarch64_word() {
        const UP: &str = r#"{"action":"move","direction":-1,"row":true,"page":false}"#;
        let words = [0x1f, 0x20, 0x03, 0xd5].repeat(12);
        let mut session = Session::new(MemorySource::new(words));
        request(
            &mut session,
            r#"{"action":"named","id":"analysis.set-architecture","arguments":{"mode":"aarch64"}}"#,
        );
        session.request(Request::Goto { input: "15".into() });
        request(&mut session, r#"{"action":"mode","mode":"decode"}"#);
        for offset in [0x14, 0x10, 0xc] {
            request(&mut session, UP);
            assert_eq!(session.editor.cursor().get(), offset);
            assert!(first_and_selected(&mut session).0.contains("nop"));
        }
    }

    #[test]
    fn browser_decodes_efi_byte_code_with_the_plugin() {
        use super::isa_images as images;
        const EBC: &[u8] = include_bytes!("../../../plugins/ebc/ebc.hxe");
        let image = images::pe(images::PE_EBC, true, &images::EBC);
        let mut session = Session::new(MemorySource::new(image));
        session.register_extension(EBC);
        session.request(Request::Goto {
            input: format!("{:x}", images::PE_OFFSET),
        });
        request(&mut session, r#"{"action":"mode","mode":"decode"}"#);
        let frame = session.frame();
        assert_eq!(frame.profile, "ebc.ebc ebc.ebc.vm1");
        let text = decode_rows(&frame);
        let call = format!(
            "CALL32 .{:09X} --↓2",
            images::PE_CODE + images::EBC_FUNCTION
        );
        let string = format!("MOVRELw R1,{:#x}", images::PE_CODE + images::EBC_STRING);
        for expected in [
            "MOVqw R0,R0(-2,-128)",
            &string,
            &call,
            "MOVqq @R1(+1,+8),@R2(-1,-16)",
            "CALL32EXa @R1(+3,+24)",
            "RET",
        ] {
            assert!(
                text.iter().any(|line| line.contains(expected)),
                "{expected}: {text:#?}"
            );
        }
    }

    #[test]
    fn browser_decodes_a_raw_z80_image_with_the_plugin() {
        const Z80: &[u8] = include_bytes!("../../../plugins/z80/z80.hxe");
        let image = vec![0xc3, 3, 1, 0xcd, 0x34, 0x12, 0x18, 0xf8];
        let mut session = Session::new(MemorySource::new(image));
        let architecture = |name: &str| {
            format!(
                r#"{{"action":"named","id":"analysis.set-architecture","arguments":{{"mode":"{name}"}}}}"#
            )
        };
        request(&mut session, &architecture("z80.z80"));
        assert!(session.frame().request_failed);
        session.register_extension(Z80);
        for (name, expected) in [
            ("z80.z80", ["JP 0103h", "CALL 1234h", "JR 0100h"]),
            (
                "z80.8080",
                ["JMP 0103h", "CALL 1234h", "#UD ; undocumented"],
            ),
        ] {
            for command in [
                r#"{"action":"named","id":"analysis.set-raw-base","arguments":{"address":"0x100"}}"#,
                &architecture(name),
                r#"{"action":"mode","mode":"decode"}"#,
            ] {
                request(&mut session, command);
                let frame = session.frame();
                assert!(!frame.request_failed, "{command}: {}", frame.status);
            }
            let text = decode_rows(&session.frame());
            for expected in expected {
                assert!(
                    text.iter().any(|line| line.contains(expected)),
                    "{expected}: {text:#?}"
                );
            }
        }
    }

    #[test]
    fn browser_decodes_retro_programs_with_their_plugins() {
        const CHIP8: &[u8] = include_bytes!("../../../plugins/chip8/chip8.hxe");
        const COSMAC: &[u8] = include_bytes!("../../../plugins/cosmac/cosmac.hxe");
        const TMS9900: &[u8] = include_bytes!("../../../plugins/tms9900/tms9900.hxe");
        const M6809: &[u8] = include_bytes!("../../../plugins/m6809/m6809.hxe");
        for (plugin, mode, base, image, rows) in [
            (
                CHIP8,
                "chip8.chip8",
                "0x200",
                vec![0x22, 0x06, 0x12, 0x02, 0x00, 0xe0, 0x31, 0x05, 0x00, 0xee],
                ["CALL 206h", "JP 202h", "CLS", "SE V1,05h"],
            ),
            (
                COSMAC,
                "cosmac.1802",
                "0x1200",
                vec![0xc0, 0x12, 0x34, 0x30, 0x05, 0xd3, 0xf8, 0xff],
                ["LBR 1234h", "BR 1205h", "SEP R3", "LDI 0FFh"],
            ),
            (
                TMS9900,
                "tms9900.9900",
                "0x6000",
                vec![0x06, 0xa0, 0x60, 0x06, 0x10, 0xff, 0x04, 0x5b, 0xc0, 0x41],
                ["BL @>6006", "JMP >6004", "RT", "MOV R1,R1"],
            ),
            (
                M6809,
                "m6809.6809",
                "0xc000",
                vec![0xbd, 0x12, 0x34, 0x8d, 0xfe, 0xa6, 0x80, 0x39],
                ["JSR 1234h", "BSR 0C003h", "LDA ,X+", "RTS"],
            ),
        ] {
            let mut session = Session::new(MemorySource::new(image));
            let architecture = format!(
                r#"{{"action":"named","id":"analysis.set-architecture","arguments":{{"mode":"{mode}"}}}}"#
            );
            request(&mut session, &architecture);
            assert!(session.frame().request_failed, "{mode}");
            session.register_extension(plugin);
            for command in [
                format!(
                    r#"{{"action":"named","id":"analysis.set-raw-base","arguments":{{"address":"{base}"}}}}"#
                ),
                architecture,
                r#"{"action":"mode","mode":"decode"}"#.to_owned(),
            ] {
                request(&mut session, &command);
                let frame = session.frame();
                assert!(!frame.request_failed, "{command}: {}", frame.status);
            }
            let text = decode_rows(&session.frame());
            for expected in rows {
                assert!(
                    text.iter().any(|line| line.contains(expected)),
                    "{expected}: {text:#?}"
                );
            }
        }
    }

    #[test]
    fn browser_decodes_a_raw_8051_image_with_the_plugin() {
        const MCS51: &[u8] = include_bytes!("../../../plugins/mcs51/mcs51.hxe");
        let image = vec![0x02, 0, 0x30, 0x12, 0x12, 0x34, 0xd2, 0x90, 0x80, 0xfe];
        let mut session = Session::new(MemorySource::new(image));
        let architecture = r#"{"action":"named","id":"analysis.set-architecture","arguments":{"mode":"mcs51.8051"}}"#;
        request(&mut session, architecture);
        assert!(session.frame().request_failed);
        session.register_extension(MCS51);
        for command in [
            r#"{"action":"named","id":"analysis.set-raw-base","arguments":{"address":"0x100"}}"#,
            architecture,
            r#"{"action":"mode","mode":"decode"}"#,
        ] {
            request(&mut session, command);
            let frame = session.frame();
            assert!(!frame.request_failed, "{command}: {}", frame.status);
        }
        let text = decode_rows(&session.frame());
        for expected in ["LJMP 0030h", "LCALL 1234h", "SETB P1.0", "SJMP 0108h"] {
            assert!(
                text.iter().any(|line| line.contains(expected)),
                "{expected}: {text:#?}"
            );
        }
    }

    #[test]
    fn browser_decodes_a_raw_huc6280_image_with_the_plugin() {
        const HUC6280: &[u8] = include_bytes!("../../../plugins/huc6280/huc6280.hxe");
        let image = vec![
            0x53, 1, 0x73, 0, 0x20, 0, 0x30, 0x10, 0, 0x44, 1, 0x60, 0x80, 0xfe,
        ];
        let mut session = Session::new(MemorySource::new(image));
        let architecture = r#"{"action":"named","id":"analysis.set-architecture","arguments":{"mode":"huc6280.huc6280"}}"#;
        request(&mut session, architecture);
        assert!(session.frame().request_failed);
        session.register_extension(HUC6280);
        for command in [
            r#"{"action":"named","id":"analysis.set-raw-base","arguments":{"address":"0xE000"}}"#,
            architecture,
            r#"{"action":"mode","mode":"decode"}"#,
        ] {
            request(&mut session, command);
            let frame = session.frame();
            assert!(!frame.request_failed, "{command}: {}", frame.status);
        }
        let text = decode_rows(&session.frame());
        for expected in [
            "TAM #$01",
            "TII $2000,$3000,$0010",
            "BSR $E00C",
            "RTS",
            "BRA $E00C",
        ] {
            assert!(
                text.iter().any(|line| line.contains(expected)),
                "{expected}: {text:#?}"
            );
        }
    }

    #[test]
    fn browser_decodes_raw_65816_and_spc700_images_with_the_plugin() {
        const W65816: &[u8] = include_bytes!("../../../plugins/w65816/w65816.hxe");
        let image = vec![0xc2, 0x20, 0xa9, 0x34, 0x12, 0x3f, 0, 0x12, 0x2f, 0xf6];
        let mut session = Session::new(MemorySource::new(image));
        let set = |id: &str, name: &str, value: &str| {
            format!(r#"{{"action":"named","id":"{id}","arguments":{{"{name}":"{value}"}}}}"#)
        };
        let architecture = |name| set("analysis.set-architecture", "mode", name);
        request(&mut session, &architecture("w65816.w65816"));
        assert!(session.frame().request_failed);
        session.register_extension(W65816);
        for (name, cpu, expected) in [
            (
                "w65816.w65816",
                Some("w65816.w65816.m8x16"),
                ["REP #$20", "LDA #$1234 ; M16 by REP", "AND $2F1200,X"],
            ),
            (
                "w65816.spc700",
                None,
                ["SBC $12,$34", "CALL !$1200", "BRA $8000"],
            ),
        ] {
            let cpu = cpu.map(|cpu| set("analysis.set-cpu-profile", "profile", cpu));
            for command in [
                Some(set("analysis.set-raw-base", "address", "0x8000")),
                Some(architecture(name)),
                cpu,
                Some(r#"{"action":"mode","mode":"decode"}"#.to_owned()),
            ]
            .iter()
            .flatten()
            {
                request(&mut session, command);
                let frame = session.frame();
                assert!(!frame.request_failed, "{command}: {}", frame.status);
            }
            let text = decode_rows(&session.frame());
            for expected in expected {
                assert!(
                    text.iter().any(|line| line.contains(expected)),
                    "{expected}: {text:#?}"
                );
            }
        }
    }

    #[test]
    fn browser_decodes_a_raw_pdp11_image_with_the_plugin() {
        const PDP11: &[u8] = include_bytes!("../../../plugins/pdp11/pdp11.hxe");
        // 001000: a call of 001014, a branch to itself and a return.
        let image = vec![0xf7, 9, 8, 0, 0xff, 1, 0x87, 0];
        let mut session = Session::new(MemorySource::new(image));
        let architecture = |name: &str| {
            format!(
                r#"{{"action":"named","id":"analysis.set-architecture","arguments":{{"mode":"{name}"}}}}"#
            )
        };
        request(&mut session, &architecture("pdp11.pdp"));
        assert!(session.frame().request_failed);
        session.register_extension(PDP11);
        for (name, expected) in [
            ("pdp11.pdp", ["JSR PC,001014", "BR 001004", "RTS PC"]),
            ("pdp11.pdphex", ["JSR PC,0x020C", "BR 0x0204", "RTS PC"]),
        ] {
            for command in [
                r#"{"action":"named","id":"analysis.set-raw-base","arguments":{"address":"0x200"}}"#,
                &architecture(name),
                r#"{"action":"mode","mode":"decode"}"#,
            ] {
                request(&mut session, command);
                let frame = session.frame();
                assert!(!frame.request_failed, "{command}: {}", frame.status);
            }
            let text = decode_rows(&session.frame());
            for expected in expected {
                assert!(
                    text.iter().any(|line| line.contains(expected)),
                    "{expected}: {text:#?}"
                );
            }
        }
    }

    #[test]
    fn browser_shows_the_last_instruction_of_a_plugin_at_the_end() {
        const MSP430: &[u8] = include_bytes!("../../../plugins/msp430/msp430.hxe");
        // CALL and a MOV of six bytes, then the same without the last byte.
        let image = vec![0xb0, 0x12, 0x0a, 0xc0, 0xb2, 0x40, 0x34, 0x12, 0x00, 0x02];
        let architecture = r#"{"action":"named","id":"analysis.set-architecture","arguments":{"mode":"msp430.msp430"}}"#;
        for (length, first) in [
            (10, ".0000C004: B24034120002 "),
            (9, ".0000C004: B240341200 #TRUNC"),
        ] {
            let mut session = Session::new(MemorySource::new(image[..length].to_vec()));
            session.register_extension(MSP430);
            for command in [
                r#"{"action":"named","id":"analysis.set-raw-base","arguments":{"address":"0xc000"}}"#,
                architecture,
                r#"{"action":"mode","mode":"decode"}"#,
                r#"{"action":"boundary","end":true}"#,
            ] {
                request(&mut session, command);
                let frame = session.frame();
                assert!(!frame.request_failed, "{command}: {}", frame.status);
            }
            let frame = session.frame();
            assert_eq!(frame.cursor, format!("{:016X}", length - 1));
            let rows = decode_rows(&frame);
            assert!(rows[0].contains(first), "{rows:#?}");
        }
    }

    #[test]
    fn browser_shows_a_cut_instruction_as_one_row_and_replaces_it() {
        for (mode, image, first, source, start) in [
            (
                "arm",
                &[0, 0, 0xa0, 0xe1, 0, 0][..],
                "0000 #TRUNC",
                "bx lr",
                4,
            ),
            ("thumb", &[0, 0xbf, 0, 0xf0, 0], "00F000 #TRUNC", "bx lr", 2),
            (
                "aarch64",
                &[0x1f, 0x20, 3, 0xd5, 0x1f],
                "1F #TRUNC",
                "ret",
                4,
            ),
            ("x86-32", &[0x90, 0xe8, 1, 0], "E80100 #TRUNC", "", 1),
        ] {
            let mut session = Session::new(MemorySource::new(image.to_vec()));
            let architecture = serde_json::json!({
                "action": "named",
                "id": "analysis.set-architecture",
                "arguments": {"mode": mode},
            });
            for command in [
                r#"{"action":"mode","mode":"decode"}"#,
                &architecture.to_string(),
                r#"{"action":"boundary","end":true}"#,
            ] {
                request(&mut session, command);
                let frame = session.frame();
                assert!(!frame.request_failed, "{command}: {}", frame.status);
            }
            let rows = decode_rows(&session.frame());
            assert!(rows[0].contains(first), "{rows:#?}");
            if source.is_empty() {
                continue;
            }
            request(&mut session, r#"{"action":"begin"}"#);
            request(&mut session, r#"{"action":"assembly_seed","ticket":1}"#);
            assert_eq!(session.frame().assembly_seed.unwrap().source, "");
            assert_eq!(session.editor.cursor(), FileOffset::new(start));
            let input = serde_json::json!({"action": "assembly", "input": source});
            request(&mut session, &input.to_string());
            let frame = session.frame();
            assert!(!frame.request_failed, "{mode}: {}", frame.status);
            let rows = decode_rows(&frame).concat();
            assert!(rows.contains(source), "{mode}: {rows}");
        }
    }

    #[test]
    fn browser_decodes_and_follows_msp430_code_with_the_plugin() {
        const MSP430: &[u8] = include_bytes!("../../../plugins/msp430/msp430.hxe");
        // C000h: a call of the function, a `CALLA` of the MSP430X, a jump to
        // itself and the function.
        let image = vec![
            0xb0, 0x12, 0x0a, 0xc0, 0xb0, 0x13, 0x0a, 0xc0, 0xff, 0x3f, 0x30, 0x41,
        ];
        let mut session = Session::new(MemorySource::new(image));
        let architecture = r#"{"action":"named","id":"analysis.set-architecture","arguments":{"mode":"msp430.msp430"}}"#;
        // Without the plugin the architecture is not offered.
        request(&mut session, architecture);
        assert!(session.frame().request_failed);
        session.register_extension(MSP430);
        for command in [
            r#"{"action":"named","id":"analysis.set-raw-base","arguments":{"address":"0xc000"}}"#,
            architecture,
            r#"{"action":"mode","mode":"decode"}"#,
        ] {
            request(&mut session, command);
            let frame = session.frame();
            assert!(!frame.request_failed, "{command}: {}", frame.status);
        }
        let text = |session: &mut Session<MemorySource>| decode_rows(&session.frame());
        let keys = |session: &mut Session<MemorySource>| -> Vec<(char, String)> {
            let branches = session.frame().branches;
            branches
                .into_iter()
                .map(|branch| (branch.label, branch.target.unwrap()))
                .collect()
        };
        let target = |address: u64| format!("{address:016X} (msp430.msp430)");
        let shown = text(&mut session);
        for expected in ["CALL #0C00Ah", "#UNK ; MSP430X", "JMP 0C008h", "RET"] {
            assert!(
                shown.iter().any(|line| line.contains(expected)),
                "{expected}: {shown:#?}"
            );
        }
        assert_eq!(
            keys(&mut session),
            [('1', target(0xc00a)), ('2', target(0xc008))]
        );
        request(
            &mut session,
            r#"{"action":"named","id":"analysis.set-cpu-profile","arguments":{"profile":"msp430.msp430.msp430x"}}"#,
        );
        assert!(!session.frame().request_failed);
        let shown = text(&mut session);
        assert!(
            shown.iter().any(|line| line.contains("CALLA #0C00Ah")),
            "{shown:#?}"
        );
        // Both calls have the key of the function.
        assert_eq!(
            keys(&mut session),
            [
                ('1', target(0xc00a)),
                ('1', target(0xc00a)),
                ('2', target(0xc008))
            ]
        );
        // The key follows the call, and the return leads back.
        for (request_json, cursor) in [
            (r#"{"action":"follow","label":"1"}"#, "000000000000000A"),
            (r#"{"action":"return_branch"}"#, "0000000000000000"),
            (r#"{"action":"follow","label":"2"}"#, "0000000000000008"),
            (r#"{"action":"return_branch"}"#, "0000000000000000"),
        ] {
            request(&mut session, request_json);
            let frame = session.frame();
            assert!(!frame.request_failed, "{request_json}: {}", frame.status);
            assert_eq!(
                (frame.mode, frame.cursor.as_str()),
                ("Decode", cursor),
                "{request_json}"
            );
        }
    }

    #[test]
    fn browser_file_information_comes_once_with_its_request() {
        let mut session = Session::new(MemorySource::new(
            include_bytes!("../../../tests/fixtures/hiew_names/pe.bin").to_vec(),
        ));
        assert!(session.frame().file_information.is_empty());
        request(&mut session, r#"{"action":"file_information"}"#);
        let rows = session.frame().file_information;
        let value = |label| rows.iter().find(|row| row.0 == label).map(|row| &*row.1);
        assert!(value("Type").is_some_and(|text| text.starts_with("PE32+ executable")));
        assert_eq!(value("Machine"), Some("x86-64"));
        assert!(session.frame().file_information.is_empty());
    }

    #[test]
    fn browser_shows_the_addresses_of_the_byte_in_the_status_line() {
        let mut session = Session::new(MemorySource::new(b"ABCDEF".to_vec()));
        request(&mut session, r#"{"action":"goto","input":"4"}"#);
        request(
            &mut session,
            r#"{"action":"named","id":"navigate.show-addresses","arguments":{}}"#,
        );
        let frame = session.frame();
        assert!(!frame.request_failed, "{}", frame.status);
        assert!(
            frame
                .status
                .starts_with("File offset: 00000004 · Address: none"),
            "{}",
            frame.status
        );
    }

    #[test]
    fn browser_decodes_pic_with_addresses_in_words() {
        const PIC: &[u8] = include_bytes!("../../../plugins/pic/pic.hxe");
        // CALL 102h, MOVLW 55h and GOTO 0.
        let image = vec![2, 0x21, 0x55, 0x30, 0, 0x28];
        let mut session = Session::new(MemorySource::new(image));
        let named = |id: &str, arguments: &str| {
            format!(r#"{{"action":"named","id":"{id}","arguments":{arguments}}}"#)
        };
        let architecture = named("analysis.set-architecture", r#"{"mode":"pic.p16"}"#);
        request(&mut session, &architecture);
        assert!(session.frame().request_failed);
        session.register_extension(PIC);
        for command in [
            &named("analysis.set-raw-base", r#"{"address":"0x100"}"#),
            &architecture,
            r#"{"action":"mode","mode":"decode"}"#,
        ] {
            request(&mut session, command);
            let frame = session.frame();
            assert!(!frame.request_failed, "{command}: {}", frame.status);
        }
        let text = decode_rows(&session.frame());
        for expected in [
            "00000100",
            "CALL 102h ;PCLATH",
            "00000102",
            "GOTO 0 ;PCLATH",
        ] {
            assert!(
                text.iter().any(|line| line.contains(expected)),
                "{expected}: {text:#?}"
            );
        }
        // The destinations are words too.
        let targets: Vec<_> = session
            .frame()
            .branches
            .iter()
            .filter_map(|branch| branch.target.clone())
            .collect();
        // GOTO 0 is below the base, so it has no key.
        assert_eq!(targets, ["0000000000000102 (pic.p16)"]);
        // Goto takes a word address, and the call follows to its word.
        session.request(Request::Goto {
            input: ".101".into(),
        });
        assert_eq!(session.editor.cursor().get(), 2);
        request(&mut session, &named("navigate.return", "{}"));
        assert_eq!(session.editor.cursor().get(), 0);
        request(
            &mut session,
            &named("navigate.follow-branch", r#"{"index":1}"#),
        );
        assert_eq!(
            session.editor.cursor().get(),
            4,
            "{}",
            session.frame().status
        );
        request(&mut session, &named("navigate.return-branch", "{}"));
        assert_eq!(session.editor.cursor().get(), 0);
    }

    #[test]
    fn browser_decodes_m68k_with_the_plugin() {
        use super::isa_images as images;
        const M68K: &[u8] = include_bytes!("../../../plugins/m68k/m68k.hxe");
        let header = images::Header {
            machine: images::EM_68K,
            wide: false,
            big: true,
            flags: images::EF_M68K_M68000,
        };
        let mut session = Session::new(MemorySource::new(images::elf(header, &images::M68K)));
        let shown = |session: &mut Session<MemorySource>| decode_rows(&session.frame());
        let choose = r#"{"action":"named","id":"analysis.set-architecture","arguments":{"mode":"m68k.m68k"}}"#;
        request(&mut session, choose);
        assert!(session.frame().request_failed);
        session.request(Request::Goto {
            input: "100".into(),
        });
        request(&mut session, r#"{"action":"mode","mode":"decode"}"#);
        let plain = shown(&mut session);
        assert!(
            !plain.iter().any(|line| line.contains("movem")),
            "{plain:#?}"
        );

        session.register_extension(M68K);
        let frame = session.frame();
        assert!(!frame.request_failed, "{}", frame.status);
        assert_eq!(frame.profile, "m68k.m68k m68k.m68k.68000");
        let text = shown(&mut session);
        for expected in [
            "movem.l d0-d2/a0-a1,-(a7)",
            "lea ($10150,pc),a0",
            "dbf d0,.000010110",
            "bsr.w .000010128",
            "jsr (.000010140).l",
            "move.w ($10150,pc,d0.w),d3",
        ] {
            assert!(
                text.iter().any(|line| line.contains(expected)),
                "{expected}: {text:#?}"
            );
        }
        // Three rows share the key of the string, and the calls into memory
        // outside the file have none.
        let branches = session.frame().branches;
        let labelled: Vec<_> = branches
            .iter()
            .map(|branch| (branch.label, branch.target.as_deref()))
            .collect();
        assert_eq!(
            labelled,
            [
                ('1', None),
                ('2', Some("0000000000010110 (m68k.m68k)")),
                ('3', Some("0000000000010128 (m68k.m68k)")),
                ('4', Some("0000000000010140 (m68k.m68k)")),
                ('1', None),
                ('5', Some("0000000000010130 (m68k.m68k)")),
                ('6', Some("000000000001013E (m68k.m68k)")),
                ('1', None),
            ]
        );
        for (label, target) in [('3', "0000000000000128"), ('4', "0000000000000140")] {
            session.request(Request::Follow { label });
            assert_eq!(session.frame().cursor, target, "{label}");
            session.request(Request::ReturnBranch);
            let frame = session.frame();
            assert_eq!(frame.cursor, "0000000000000100", "{label}");
            assert_eq!(frame.mode, "Decode");
        }
        // A data operand opens the string in Hex.
        session.request(Request::Follow { label: '1' });
        let frame = session.frame();
        assert_eq!(
            (frame.mode, frame.cursor.as_str()),
            ("Hex", "0000000000000150")
        );
        session.request(Request::ReturnBranch);
        let frame = session.frame();
        assert_eq!(
            (frame.mode, frame.cursor.as_str()),
            ("Decode", "0000000000000100")
        );

        // A chosen processor replaces the one of the header: only the newer
        // ones have `chk.l`.
        session.request(Request::Goto {
            input: "154".into(),
        });
        let has = |text: Vec<String>, expected: &str| text[0].contains(expected);
        assert!(has(shown(&mut session), "#UNK"));
        request(
            &mut session,
            r#"{"action":"named","id":"analysis.set-cpu-profile","arguments":{"profile":"m68k.m68k.68040"}}"#,
        );
        assert!(has(shown(&mut session), "chk.l -(a1),d7"));
    }

    #[test]
    fn browser_decodes_a_raw_m68k_image_at_its_base() {
        use super::isa_images as images;
        const M68K: &[u8] = include_bytes!("../../../plugins/m68k/m68k.hxe");
        let mut session = Session::new(MemorySource::new(images::M68K.to_vec()));
        session.register_extension(M68K);
        for command in [
            r#"{"action":"named","id":"analysis.set-raw-base","arguments":{"address":"0x10100"}}"#,
            r#"{"action":"named","id":"analysis.set-architecture","arguments":{"mode":"m68k.m68k"}}"#,
            r#"{"action":"mode","mode":"decode"}"#,
        ] {
            request(&mut session, command);
            let frame = session.frame();
            assert!(!frame.request_failed, "{command}: {}", frame.status);
        }
        let text = decode_rows(&session.frame());
        for expected in ["jsr (.000010140).l", "bsr.w .000010128"] {
            assert!(
                text.iter().any(|line| line.contains(expected)),
                "{expected}: {text:#?}"
            );
        }
        session.request(Request::Follow { label: '4' });
        assert_eq!(session.frame().cursor, "0000000000000040");
        session.request(Request::ReturnBranch);
        assert_eq!(session.frame().cursor, "0000000000000000");
    }

    #[test]
    fn browser_decodes_superh_with_the_plugin() {
        use super::isa_images as images;
        const SUPERH: &[u8] = include_bytes!("../../../plugins/superh/superh.hxe");
        let image = images::pe(images::PE_SH4, false, &images::SUPERH);
        let mut session = Session::new(MemorySource::new(image));
        session.register_extension(SUPERH);
        session.request(Request::Goto {
            input: format!("{:x}", images::PE_OFFSET),
        });
        request(&mut session, r#"{"action":"mode","mode":"decode"}"#);
        let frame = session.frame();
        assert_eq!(frame.profile, "superh.superh superh.superh.sh4");
        let text = decode_rows(&frame);
        let call = format!("bsr .{:09X}", images::PE_CODE + images::SUPERH_FUNCTION);
        let literal = format!("mov.l {:#x},r1", images::PE_CODE + images::SUPERH_LITERAL);
        for expected in [
            "sts.l pr,@-r15",
            &literal,
            "jsr @r1",
            &call,
            "fsca fpul,dr4",
            "rts",
        ] {
            assert!(
                text.iter().any(|line| line.contains(expected)),
                "{expected}: {text:#?}"
            );
        }
        // The SH-4 lacks this instruction of the SH-4A.
        assert!(
            !text.iter().any(|line| line.contains("movua.l")),
            "{text:#?}"
        );
    }

    #[test]
    fn browser_decodes_alpha_with_the_plugin() {
        use super::isa_images as images;
        const ALPHA: &[u8] = include_bytes!("../../../plugins/alpha/alpha.hxe");
        let image = images::pe(images::PE_ALPHA, false, &images::ALPHA);
        let mut session = Session::new(MemorySource::new(image));
        session.register_extension(ALPHA);
        session.request(Request::Goto {
            input: format!("{:x}", images::PE_OFFSET),
        });
        request(&mut session, r#"{"action":"mode","mode":"decode"}"#);
        let frame = session.frame();
        assert_eq!(frame.profile, "alpha.alpha alpha.alpha.ev67");
        let text = decode_rows(&frame);
        let call = format!(
            "bsr ra,.{:09X} --↓1",
            images::PE_CODE + images::ALPHA_FUNCTION
        );
        let branch = format!("beq v0,.{:09X} --↑2", images::PE_CODE);
        for expected in [
            "lda sp,-16(sp)",
            &call,
            &branch,
            "ctpop t1,t2",
            "callsys",
            "addt/su $f10,$f11,$f0",
            "ret",
        ] {
            assert!(
                text.iter().any(|line| line.contains(expected)),
                "{expected}: {text:#?}"
            );
        }
    }

    #[test]
    fn browser_decodes_ebpf_with_the_plugin() {
        use super::isa_images as images;
        const EBPF: &[u8] = include_bytes!("../../../plugins/ebpf/ebpf.hxe");
        let header = images::Header {
            machine: images::EM_BPF,
            wide: true,
            big: false,
            flags: 0,
        };
        let image = images::elf(header, &images::EBPF);
        let mut session = Session::new(MemorySource::new(image));
        session.register_extension(EBPF);
        session.request(Request::Goto {
            input: "100".into(),
        });
        request(&mut session, r#"{"action":"mode","mode":"decode"}"#);
        let frame = session.frame();
        assert_eq!(frame.profile, "ebpf.ebpf ebpf.ebpf.v4");
        let text = decode_rows(&frame);
        for expected in [
            "r1 = map_by_fd(0x3)",
            "w2 = *(u32 *)(r6 + 0x4)",
            "if r2 == 0x0 goto .000010148 --↓1",
            "call .000010158 --↓2",
            "goto .000010118 --↑3",
            "r0 = 0x1122334455667788 ll",
            "exit",
        ] {
            assert!(
                text.iter().any(|line| line.contains(expected)),
                "{expected}: {text:#?}"
            );
        }
    }

    #[test]
    fn browser_follows_branches_of_object_files_and_names_external_symbols() {
        use super::isa_images as images;
        use super::object_images as objects;
        const EBPF: &[u8] = include_bytes!("../../../plugins/ebpf/ebpf.hxe");
        // jmp 47, a call with an unknown relocation, call far, ret
        let x86 = [0xeb, 5, 0xe8, 0, 0, 0, 0, 0xe8, 0, 0, 0, 0, 0xc3];
        for (machine, code, rows, relocated, (site, kind), keys) in [
            (62, &x86[..], 4, &[3][..], (8, 4), 1),
            (images::EM_BPF, &images::EBPF, 14, &[0x08], (0x30, 10), 2),
        ] {
            let object = objects::Object {
                machine,
                wide: true,
                big: false,
                flags: 0,
            };
            let section = objects::Section {
                name: "code",
                code,
                relocated,
            };
            let relocation = objects::Relocation {
                section: 0,
                site,
                kind,
                symbol: 1,
                addend: (machine == 62).then_some(-4),
            };
            let far = objects::Symbol {
                name: b"far\x01",
                kind: 0x10,
                other: 0,
                section: 0,
                value: 0,
            };
            let image = objects::linked_object(object, &[section], &[relocation], &[far]);
            let mut session = Session::new(MemorySource::new(image));
            session.register_extension(EBPF);
            session.request(Request::Goto { input: "40".into() });
            request(&mut session, r#"{"action":"mode","mode":"decode"}"#);
            let frame = session.frame();
            let count = |text: &str| {
                let lines = decode_rows(&frame).into_iter().take(rows);
                lines.filter(|line| line.contains(text)).count()
            };
            // Only the target of an unknown relocation has a mark.
            assert_eq!(count(" --X"), usize::from(machine == 62), "{machine}");
            assert_eq!(count("far\\x01"), 1, "{machine}");
            assert_eq!(frame.branches.len(), keys, "{machine}");
        }
    }

    #[test]
    fn browser_follows_branches_of_coff_objects() {
        use super::coff_objects::{code_section, coff_object, external_symbol, first_section};
        // call far, call near, ret
        let code = [0xe8, 0, 0, 0, 0, 0xe8, 0, 0, 0, 0, 0xc3];
        let sections = [
            code_section(b".text", &code, &[(1, 0, 4), (6, 1, 4)]),
            code_section(b".text$near", &[0xc3], &[]),
        ];
        let symbols = [
            external_symbol(b"far", 0, 0),
            external_symbol(b"near", 2, 0),
        ];
        for big in [false, true] {
            let image = coff_object(0x8664, big, &sections, &symbols);
            let start = first_section(big, 2);
            let mut session = Session::new(MemorySource::new(image));
            session.request(Request::Goto {
                input: format!("{start:X}"),
            });
            request(&mut session, r#"{"action":"mode","mode":"decode"}"#);
            let frame = session.frame();
            assert!(frame.profile.starts_with("x86-64"), "{}", frame.profile);
            let text: Vec<String> = frame
                .lines
                .iter()
                .map(|line| line.iter().map(|cell| cell.text.as_str()).collect())
                .collect();
            assert!(text[0].contains("far"), "{text:#?}");
            assert!(!text[0].contains(" X  "), "{text:#?}");
            assert_eq!(frame.branches.len(), 1, "{text:#?}");
        }
    }

    #[test]
    fn browser_decodes_s390_with_the_plugin() {
        use super::isa_images as images;
        const S390: &[u8] = include_bytes!("../../../plugins/s390/s390.hxe");
        let header = images::Header {
            machine: images::EM_S390,
            wide: true,
            big: true,
            flags: 0,
        };
        let image = images::elf(header, &images::S390);
        let mut session = Session::new(MemorySource::new(image));
        session.register_extension(S390);
        session.request(Request::Goto {
            input: "100".into(),
        });
        request(&mut session, r#"{"action":"mode","mode":"decode"}"#);
        let frame = session.frame();
        assert_eq!(frame.profile, "s390.s390 s390.s390.z17");
        let text = decode_rows(&frame);
        for expected in [
            "brasl %r14,.000010124 --↓1",
            "je .000010124 --↓1",
            "la %r1,8(%r2,%r3)",
            "lg %r4,160(%r15)",
            "mvc 0(16,%r2),8(%r4)",
            "br %r14",
        ] {
            assert!(
                text.iter().any(|line| line.contains(expected)),
                "{expected}: {text:#?}"
            );
        }
    }

    #[test]
    fn browser_decodes_sparc_with_the_plugin() {
        use super::isa_images as images;
        const SPARC: &[u8] = include_bytes!("../../../plugins/sparc/sparc.hxe");
        let header = images::Header {
            machine: images::EM_SPARC32PLUS,
            wide: false,
            big: true,
            flags: 0,
        };
        let image = images::elf(header, &images::SPARC);
        let mut session = Session::new(MemorySource::new(image));
        session.register_extension(SPARC);
        session.request(Request::Goto {
            input: "100".into(),
        });
        request(&mut session, r#"{"action":"mode","mode":"decode"}"#);
        let frame = session.frame();
        assert_eq!(frame.profile, "sparc.sparc sparc.sparc.v8plus");
        let text = decode_rows(&frame);
        for expected in [
            "call .000010128",
            "mov 5,%o0 ; delay slot",
            "bne,a .000010100",
            "inc %o0 ; delay slot (conditional)",
            "mulx %i0,%i1,%i0",
            "restore ; delay slot",
        ] {
            assert!(
                text.iter().any(|line| line.contains(expected)),
                "{expected}: {text:#?}"
            );
        }
        // The annul bit removes the delay slot of `b,a`.
        let after = text.iter().find(|line| line.contains("sethi")).unwrap();
        assert!(!after.contains("delay slot"), "{after}");
    }

    #[test]
    fn browser_decodes_powerpc_with_the_plugin() {
        use super::isa_images as images;
        const PPC: &[u8] = include_bytes!("../../../plugins/ppc/ppc.hxe");
        for (machine, wide, profile, last) in [
            (images::EM_PPC, false, "ppc.ppc.g4", "li r3,1"),
            (images::EM_PPC64, true, "ppc.ppc.power10", "pli r3,1"),
        ] {
            let header = images::Header {
                machine,
                wide,
                big: true,
                flags: 0,
            };
            let image = images::elf(header, &images::PPC);
            let mut session = Session::new(MemorySource::new(image));
            session.register_extension(PPC);
            session.request(Request::Goto {
                input: "100".into(),
            });
            request(&mut session, r#"{"action":"mode","mode":"decode"}"#);
            let frame = session.frame();
            assert_eq!(frame.profile, format!("ppc.ppc {profile}"));
            let text = decode_rows(&frame);
            for expected in [
                "bl .000010114 --↓1",
                "beq .000010100 --↑2",
                "stwu r1,-16(r1)",
                last,
            ] {
                assert!(
                    text.iter().any(|line| line.contains(expected)),
                    "{expected}: {text:#?}"
                );
            }
        }
    }

    #[test]
    fn browser_decodes_a_file_whose_machine_an_extension_claims() {
        use super::toy_machine_images as images;
        const TOY: &[u8] =
            include_bytes!("../../../tests/fixtures/plugins/toy-machine/toy-machine.hxe");
        let mut session = Session::new(MemorySource::new(images::elf(images::MACHINE, 2)));
        session.request(Request::Inspect {
            visible: true,
            record_page: None,
        });
        assert_eq!(session.frame().analysis.unwrap().machine_decoder, None);
        session.register_extension(TOY);
        let frame = session.frame();
        assert!(!frame.request_failed, "{}", frame.status);
        let analysis = frame.analysis.unwrap();
        assert_eq!(
            analysis.machine_decoder,
            Some(("toy-machine.toy".into(), Some("Toy extended".into())))
        );
        // The header chose them, so the lists show the automatic entries.
        assert_eq!((analysis.profile_mode, analysis.cpu_profile), (None, None));
        session.request(Request::Goto {
            input: "100".into(),
        });
        request(&mut session, r#"{"action":"mode","mode":"decode"}"#);
        let frame = session.frame();
        assert_eq!(frame.profile, "toy-machine.toy toy-machine.toy.extended");
        let text: Vec<String> = frame
            .lines
            .iter()
            .map(|line| line.iter().map(|cell| cell.text.as_str()).collect())
            .collect();
        for expected in [
            "JSR 00400110",
            "LDI R2, #0005 ; delay slot",
            "MUL R3",
            "LDW R5",
        ] {
            assert!(
                text.iter().any(|line| line.contains(expected)),
                "{expected}: {text:#?}"
            );
        }

        session.request(Request::Goto {
            input: "110".into(),
        });
        session.request(Request::ReferenceOpen {
            scope: "image".into(),
            bytewise: false,
            raw_pointers: false,
        });
        for _ in 0..8 {
            session.request(Request::ReferenceStep);
        }
        let page = session.frame().reference_page.unwrap();
        assert_eq!((page.state, page.rows.len()), ("complete", 1));
        assert_eq!(page.classes, "Branch, memory, relocation");
        assert_eq!(page.rows[0].offset, "0000000000000104");
        assert_eq!(page.rows[0].kind, "Branch");
        assert_eq!(page.rows[0].bytes, "0305");
    }

    #[test]
    fn browser_goto_and_bank_selection_use_an_extension_address_map() {
        const BANKED: &[u8] = include_bytes!("../../../examples/plugins/banked-map/banked-map.hxe");
        // The BNK1 cartridge of the banked-map README.
        let mut cartridge = b"BNK1\x02".to_vec();
        cartridge.resize(0x10, 0);
        cartridge.extend([0xa9, 0x01, 0x20, 0x00, 0x80, 0x4c, 0x05, 0xf0, 0x40]);
        cartridge.resize(0x100a, 0xea);
        cartridge.extend([0x08, 0xf0, 0x00, 0xf0, 0x08, 0xf0]);
        cartridge.extend([0xa2, 0x00, 0x60]);
        cartridge.resize(0x2010, 0xea);
        cartridge.extend([0xa0, 0x01, 0xea, 0x60]);
        cartridge.resize(0x3010, 0xea);
        let mut session = Session::new(MemorySource::new(cartridge.clone()));
        session.register_extension(BANKED);
        let frame = session.frame();
        assert!(!frame.request_failed, "{}", frame.status);

        session.request(Request::Goto {
            input: ".8000".into(),
        });
        let frame = session.frame();
        assert!(!frame.request_failed, "{}", frame.status);
        assert_eq!(frame.cursor, "0000000000001010");
        request(
            &mut session,
            r#"{"action":"named","id":"analysis.select-bank","arguments":{"slot":0,"bank":1}}"#,
        );
        let frame = session.frame();
        assert!(!frame.request_failed, "{}", frame.status);
        assert_eq!(frame.cursor, "0000000000002010");
        request(
            &mut session,
            r#"{"action":"named","id":"analysis.select-bank","arguments":{"slot":0,"bank":2}}"#,
        );
        let refused = session.frame();
        assert!(refused.request_failed);
        assert!(
            refused
                .status
                .contains("slot 0 (Switchable) has banks 0 to 1"),
            "{}",
            refused.status
        );

        session.request(Request::Goto {
            input: ".4000".into(),
        });
        let refused = session.frame();
        assert!(refused.request_failed);
        assert!(
            refused
                .status
                .contains("is not in the address map of BNK1 CPU"),
            "{}",
            refused.status
        );

        // Without the map the file is raw again and the number is an offset.
        request(
            &mut session,
            r#"{"action":"named","id":"analysis.set-address-map","arguments":{"map":"none"}}"#,
        );
        session.request(Request::Goto {
            input: ".8000".into(),
        });
        let refused = session.frame();
        assert!(refused.request_failed);
        assert!(
            refused.status.contains("exceeds document length"),
            "{}",
            refused.status
        );
        assert_eq!(refused.cursor, "0000000000002010");
        assert_eq!(current_bytes(&mut session), cartridge);
    }

    fn finish_browser_run(session: &mut Session<MemorySource>) {
        let Some(run) = session.frame().extension_run else {
            return;
        };
        while session.extension_running(run.ticket) {
            session.request(Request::ExtensionStep {
                ticket: run.ticket,
                elapsed_ms: 0,
            });
        }
    }

    /// The PXT1 file of the tile-pixels README: three 1-bit and four 2-bit
    /// tiles.
    fn pxt1() -> Vec<u8> {
        let mut bytes = b"PXT1\x03\x04\x00\x00".to_vec();
        bytes.extend([0x3c, 0x42, 0xa5, 0x81, 0xa5, 0x99, 0x42, 0x3c]);
        bytes.extend([0x00, 0x66, 0xff, 0xff, 0x7e, 0x3c, 0x18, 0x00]);
        bytes.extend([0x18, 0x3c, 0x7e, 0xff, 0x18, 0x18, 0x18, 0x00]);
        bytes.extend([0x33; 8]);
        bytes.extend([0x0f; 8]);
        bytes.extend([0x3c, 0x42, 0xb1, 0xa1, 0x81, 0x83, 0x46, 0x3c]);
        bytes.extend([0x00, 0x3c, 0x7e, 0x7e, 0x7e, 0x7c, 0x38, 0x00]);
        bytes.extend([0xff, 0x10, 0x10, 0xff, 0xff, 0x01, 0x01, 0xff]);
        bytes.extend([0xef, 0xef, 0xef, 0x00, 0xfe, 0xfe, 0xfe, 0x00]);
        for _ in 0..8 {
            bytes.extend([0x55, 0xaa]);
        }
        bytes
    }

    #[test]
    fn browser_pixels_view_draws_cells_and_reviews_pixel_edits() {
        const TILES: &[u8] =
            include_bytes!("../../../examples/plugins/tile-pixels/tile-pixels.hxe");
        let sample = pxt1();
        let mut session = Session::new(MemorySource::new(sample.clone()));
        session.register_extension(TILES);
        let frame = session.frame();
        assert!(!frame.request_failed, "{}", frame.status);
        // A pixels module does not take F8 from the editor.
        assert!(!frame.format_view);

        session.request(Request::RunExtensionCommand {
            id: "extension.tile-pixels.tiles".into(),
            arguments: Vec::new(),
        });
        finish_browser_run(&mut session);
        let frame = session.frame();
        assert!(!frame.request_failed, "{}", frame.status);
        let view = frame.extension_resident.unwrap();
        assert_eq!(view.kind, "pixels");
        let grid = view.pixels.unwrap();
        assert_eq!((grid.width, grid.height), (32, 18));
        assert_eq!(grid.palette[0], "#0f380f");
        assert_eq!(grid.palette[4], "#5a5a5a");
        assert_eq!(grid.rows[0], "00333300000000000003300044444444");
        assert_eq!(grid.cell, "Cell 0,0 = 0  FO 00000008");

        // Selecting a cell moves the cursor; opening it goes to its bytes.
        session.request(Request::ExtensionResidentSelect { row: 0, column: 2 });
        finish_browser_run(&mut session);
        let grid = session.frame().extension_resident.unwrap().pixels.unwrap();
        assert_eq!((grid.x, grid.y), (2, 0));
        assert_eq!(grid.cell, "Cell 2,0 = 3  FO 00000008");

        // A digit proposes the byte; the view shows the cell as it would be
        // while the results panel reviews it.
        session.request(Request::ExtensionResidentAction {
            row: 0,
            column: 2,
            key: "0".into(),
        });
        finish_browser_run(&mut session);
        let frame = session.frame();
        assert!(!frame.request_failed, "{}", frame.status);
        let grid = frame
            .extension_resident
            .as_ref()
            .unwrap()
            .pixels
            .as_ref()
            .unwrap();
        assert_eq!(grid.cell, "Cell 2,0 = 0  FO 00000008");
        let results = frame.extension_results.as_ref().unwrap();
        let proposal = results.proposal.as_ref().unwrap();
        assert_eq!(proposal.preview, "00000008: 3C → 1C");
        assert_eq!(current_bytes(&mut session), sample);

        // Another key waits for the decision.
        session.request(Request::ExtensionResidentAction {
            row: 0,
            column: 3,
            key: "0".into(),
        });
        assert!(session.frame().request_failed);

        // Discarding restores the cells and keeps the bytes.
        let ticket = results.ticket;
        session.request(Request::ExtensionDiscard {
            ticket,
            session: false,
            save: false,
        });
        let frame = session.frame();
        assert!(!frame.request_failed, "{}", frame.status);
        assert!(frame.extension_results.is_none());
        let grid = frame
            .extension_resident
            .as_ref()
            .unwrap()
            .pixels
            .as_ref()
            .unwrap();
        assert_eq!(grid.cell, "Cell 2,0 = 3  FO 00000008");
        assert_eq!(current_bytes(&mut session), sample);

        // Applying stages one undoable change and keeps the view open.
        session.request(Request::ExtensionResidentAction {
            row: 0,
            column: 2,
            key: "0".into(),
        });
        finish_browser_run(&mut session);
        let ticket = session.frame().extension_results.unwrap().ticket;
        session.request(Request::ExtensionApply {
            ticket,
            session: false,
            save: false,
        });
        let frame = session.frame();
        assert!(!frame.request_failed, "{}", frame.status);
        assert!(frame.status.contains("F9 saves"), "{}", frame.status);
        assert!(frame.extension_results.is_none());
        let mut expected = sample.clone();
        expected[8] = 0x1c;
        assert_eq!(current_bytes(&mut session), expected);
        // The view redraws from the bytes, and the status still says what to
        // do with them.
        finish_browser_run(&mut session);
        let frame = session.frame();
        assert!(frame.status.contains("F9 saves"), "{}", frame.status);
        let grid = frame.extension_resident.unwrap().pixels.unwrap();
        assert_eq!(grid.cell, "Cell 2,0 = 0  FO 00000008");
        session.request(Request::Undo);
        assert_eq!(current_bytes(&mut session), sample);

        session.request(Request::ExtensionResidentOpen { row: 10, column: 0 });
        let frame = session.frame();
        assert!(!frame.request_failed, "{}", frame.status);
        assert_eq!(session.editor.cursor().get(), 0x20);

        // Turned off, the view does not open; another file needs its name.
        let mut plain = Session::new(MemorySource::new(sample));
        plain.register_extension(TILES);
        request(
            &mut plain,
            r#"{"action":"named","id":"analysis.set-pixel-view","arguments":{"view":"none"}}"#,
        );
        assert!(!plain.frame().request_failed);
        plain.request(Request::RunExtensionCommand {
            id: "extension.tile-pixels.tiles".into(),
            arguments: Vec::new(),
        });
        let frame = plain.frame();
        assert!(frame.request_failed);
        assert!(
            frame.status.contains("Pixel views of extensions are off"),
            "{}",
            frame.status
        );
        let mut other = Session::new(MemorySource::new(vec![0; 64]));
        other.register_extension(TILES);
        other.request(Request::RunExtensionCommand {
            id: "extension.tile-pixels.tiles".into(),
            arguments: Vec::new(),
        });
        let frame = other.frame();
        assert!(frame.request_failed);
        assert!(
            frame.status.contains("does not apply to this file"),
            "{}",
            frame.status
        );
        request(
            &mut other,
            r#"{"action":"named","id":"analysis.set-pixel-view","arguments":{"view":"tile-pixels.grid"}}"#,
        );
        other.request(Request::RunExtensionCommand {
            id: "extension.tile-pixels.tiles".into(),
            arguments: Vec::new(),
        });
        finish_browser_run(&mut other);
        let frame = other.frame();
        assert!(!frame.request_failed, "{}", frame.status);
        assert!(frame.extension_resident.unwrap().pixels.is_some());
    }

    #[test]
    fn browser_data_only_artifact_uses_the_built_in_operation_without_a_guest() {
        let artifact = hiewbie_core::extensions::pack(
            "hiewbie-extension 4\nkind=operation\nid=local-invert\nname=Local invert\noperation=invert-block\n",
            None,
        )
        .unwrap();
        let mut session = Session::new(MemorySource::new(vec![0x0f, 0x55]));
        session.register_extension(&artifact);
        let frame = session.frame();
        assert!(!frame.request_failed, "{}", frame.status);
        let index = frame.extensions.len() - 1;
        assert_eq!(frame.extensions[index].name, "Local invert");
        assert!(session.extension_plugins.is_empty());
        session.request(Request::Mode { mode: "hex".into() });
        session.request(Request::MarkBlock);
        session.request(Request::Goto { input: "1".into() });
        session.request(Request::MarkBlock);
        session.request(Request::RunExtension {
            index,
            arguments: Vec::new(),
        });
        assert!(
            !session.frame().request_failed,
            "{}",
            session.frame().status
        );
        assert_eq!(current_bytes(&mut session), [0xf0, 0xaa]);

        // Even a valid standard Wasm section makes a data-only artifact invalid.
        let mut executable = artifact;
        executable.extend([1, 1, 0]); // Empty type section.
        let mut other = Session::new(MemorySource::new(vec![0]));
        let before = other.frame().extensions.len();
        other.register_extension(&executable);
        assert!(other.frame().request_failed);
        assert_eq!(other.frame().extensions.len(), before);
        assert!(other.extension_plugins.is_empty());
    }

    #[test]
    fn browser_registers_metadata_without_executing_the_guest_abi_probe() {
        // A valid module whose hiewbie_abi function traps. The other exports
        // return zero, but are never reached because the ABI probe fails.
        let module = b"\0asm\x01\0\0\0\
            \x01\x0a\x02\x60\0\x01\x7f\x60\x01\x7f\x01\x7f\
            \x03\x05\x04\0\x01\x01\0\x05\x04\x01\x01\x01\x02\
            \x07\x4b\x05\x06memory\x02\0\x0bhiewbie_abi\0\0\
            \x0dhiewbie_input\0\x01\x0fhiewbie_analyze\0\x02\x0ehiewbie_output\0\x03\
            \x0a\x14\x04\x03\0\0\x0b\x04\0\x41\0\x0b\
            \x04\0\x41\0\x0b\x04\0\x41\0\x0b";
        let artifact = hiewbie_core::extensions::pack(
            "hiewbie-extension 4\nkind=plugin\nid=trap-probe\nname=Trap probe\nversion=1\ninput=window\n\
            command=inspect:-:Inspect:Inspect the fixture\nplacement=inspect:index,main\napplies=inspect:document,idle\n",
            Some(module),
        )
        .unwrap();
        let mut session = Session::new(MemorySource::new(vec![0x90]));
        session.register_extension(&artifact);
        let frame = session.frame();
        assert!(!frame.request_failed, "{}", frame.status);
        assert_eq!(frame.extensions.last().unwrap().name, "Trap probe");
        assert_eq!(
            frame.extension_commands[0].id,
            "extension.trap-probe.inspect"
        );
        assert_eq!(frame.extension_commands[0].unavailable, None);
        assert_eq!(session.extension_plugins.len(), 1);

        session.request(Request::RunExtensionCommand {
            id: "extension.trap-probe.inspect".into(),
            arguments: Vec::new(),
        });
        let frame = session.frame();
        assert!(!frame.request_failed, "{}", frame.status);
        let ticket = frame.extension_run.unwrap().ticket;
        session.request(Request::ExtensionStep {
            ticket,
            elapsed_ms: 0,
        });
        let frame = session.frame();
        assert!(frame.request_failed);
        assert!(frame.status.contains("module trapped"), "{}", frame.status);
        assert!(frame.extension_run.is_none());
        assert_eq!(current_bytes(&mut session), [0x90]);
        assert!(!session.dirty());
    }

    #[test]
    fn packaged_command_uses_the_browser_command_index_contract() {
        let artifact = include_bytes!("../../../examples/plugins/block-sum/block-sum.hxe");
        let mut session = Session::new(MemorySource::new(b"123456789".to_vec()));
        session.register_extension(artifact);

        let frame = session.frame();
        assert!(!frame.request_failed, "{}", frame.status);
        assert_eq!(frame.extension_commands.len(), 1);
        let command = &frame.extension_commands[0];
        assert_eq!(command.id, "extension.block-sum.checksum");
        assert_eq!(command.name, "Checksum block");
        assert_eq!(command.arguments.len(), 1);
        assert_eq!(command.arguments[0].name, "sum");
        assert_eq!(command.shortcut, None);
        assert!(command.main);
        assert!(command.context);
        assert_eq!(command.unavailable.as_deref(), Some("Mark a block first"));

        session.request(Request::Goto { input: "0".into() });
        session.request(Request::MarkBlock);
        session.request(Request::Goto { input: "8".into() });
        session.request(Request::MarkBlock);
        assert_eq!(session.frame().extension_commands[0].unavailable, None);

        session.request(Request::RunExtensionCommand {
            id: "extension.block-sum.checksum".into(),
            arguments: vec!["CRC-32".into()],
        });
        let frame = session.frame();
        assert!(!frame.request_failed, "{}", frame.status);
        let ticket = frame.extension_run.unwrap().ticket;
        while session.extension_running(ticket) {
            session.request(Request::ExtensionStep {
                ticket,
                elapsed_ms: 0,
            });
        }
        let frame = session.frame();
        assert!(!frame.request_failed, "{}", frame.status);
        assert_eq!(frame.extension_results.unwrap().summary, "CRC-32: CBF43926");
    }

    #[test]
    fn migrated_examples_publish_checked_browser_commands() {
        let cases = [
            (
                include_bytes!("../../../examples/plugins/hex-to-bytes/hex-to-bytes.hxe")
                    .as_slice(),
                "extension.hex-to-bytes.decode",
                0,
                Some("Mark a block first"),
            ),
            (
                include_bytes!("../../../examples/plugins/int3-to-nop/int3-to-nop.hxe").as_slice(),
                "extension.int3-to-nop.replace",
                0,
                Some("Mark a block first"),
            ),
            (
                include_bytes!("../../../examples/plugins/pe-checksum/pe-checksum.hxe").as_slice(),
                "extension.pe-checksum.inspect",
                1,
                None,
            ),
            (
                include_bytes!("../../../examples/plugins/dwords-in-range/dwords-in-range.hxe")
                    .as_slice(),
                "extension.dwords-in-range.find",
                2,
                None,
            ),
            (
                include_bytes!("../../../examples/plugins/int3-runs/int3-runs.hxe").as_slice(),
                "extension.int3-runs.find",
                0,
                None,
            ),
            (
                include_bytes!("../../../examples/plugins/pattern-list/pattern-list.hxe")
                    .as_slice(),
                "extension.pattern-list.find",
                1,
                None,
            ),
        ];

        for (artifact, id, arguments, unavailable) in cases {
            let mut session = Session::new(MemorySource::new(vec![0x90; 0x100]));
            session.register_extension(artifact);
            let frame = session.frame();
            assert!(!frame.request_failed, "{}: {}", id, frame.status);
            assert_eq!(frame.extension_commands.len(), 1, "{id}");
            let command = &frame.extension_commands[0];
            assert_eq!(command.id, id);
            assert_eq!(command.arguments.len(), arguments, "{id}");
            assert_eq!(command.unavailable.as_deref(), unavailable, "{id}");
        }
    }

    fn analysis_index(session: &mut Session<MemorySource>) -> usize {
        let frame = session.frame();
        let index = frame
            .extensions
            .iter()
            .position(|entry| entry.name == "Int3 padding runs")
            .unwrap();
        assert!(!frame.extensions[index].block);
        index
    }

    /// Load the edit example, mark 8h..=3Fh in Hex, and step the run to its
    /// end. Returns the results ticket.
    fn propose_in_browser(session: &mut Session<MemorySource>, mode: &str) -> u32 {
        session.register_extension(include_bytes!(
            "../../../examples/plugins/int3-to-nop/int3-to-nop.hxe"
        ));
        assert!(
            !session.frame().request_failed,
            "{}",
            session.frame().status
        );
        session.request(Request::Mode { mode: "hex".into() });
        session.request(Request::Goto { input: "8".into() });
        session.request(Request::MarkBlock);
        session.request(Request::Goto { input: "3F".into() });
        session.request(Request::MarkBlock);
        session.request(Request::Mode { mode: mode.into() });
        let index = session
            .frame()
            .extensions
            .iter()
            .position(|entry| entry.name == "Int3 padding to NOP")
            .unwrap();
        session.request(Request::RunExtension {
            index,
            arguments: Vec::new(),
        });
        let frame = session.frame();
        assert!(!frame.request_failed, "{}", frame.status);
        let ticket = frame.extension_run.unwrap().ticket;
        while session.extension_running(ticket) {
            session.request(Request::ExtensionStep {
                ticket,
                elapsed_ms: 0,
            });
        }
        ticket
    }

    fn browser_bytes(session: &mut Session<MemorySource>) -> Vec<u8> {
        let mut bytes = vec![0; 0x40];
        session
            .editor
            .document_mut()
            .read_at(FileOffset::new(0), &mut bytes)
            .unwrap();
        bytes
    }

    #[test]
    fn browser_resizes_the_document_after_consent() {
        let original = b"4D 5A 90 00 tail".to_vec();
        let mut session = Session::new(MemorySource::new(original.clone()));
        session.register_extension(include_bytes!(
            "../../../examples/plugins/hex-to-bytes/hex-to-bytes.hxe"
        ));
        session.request(Request::Mode { mode: "hex".into() });
        session.request(Request::Goto { input: "0".into() });
        session.request(Request::MarkBlock);
        session.request(Request::Goto { input: "A".into() });
        session.request(Request::MarkBlock);
        let index = session
            .frame()
            .extensions
            .iter()
            .position(|entry| entry.name == "Hex text to bytes")
            .unwrap();
        session.request(Request::RunExtension {
            index,
            arguments: Vec::new(),
        });
        let ticket = session.frame().extension_run.unwrap().ticket;
        while session.extension_running(ticket) {
            session.request(Request::ExtensionStep {
                ticket,
                elapsed_ms: 0,
            });
        }
        let proposal = session.frame().extension_results.unwrap().proposal.unwrap();
        assert_eq!(
            proposal.changes,
            "-11 +4 bytes in 1 range, 00000000-0000000A"
        );
        assert_eq!(
            proposal.movement.unwrap(),
            "The file gets 7 bytes shorter; what follows moves"
        );
        session.request(Request::ExtensionApply {
            ticket,
            session: false,
            save: false,
        });
        let frame = session.frame();
        assert!(!frame.request_failed, "{}", frame.status);
        assert!(
            frame.status.starts_with("Staged -11 +4 bytes"),
            "{}",
            frame.status
        );
        assert_eq!(session.editor.document().len(), 9);
        session.request(Request::Undo);
        assert_eq!(session.editor.document().len(), original.len() as u64);
        assert!(!session.dirty());
    }

    #[test]
    fn browser_asks_before_it_stages_an_extension_edit() {
        let mut session = Session::new(MemorySource::new(padding_sample()));
        let ticket = propose_in_browser(&mut session, "hex");
        let frame = session.frame();
        assert!(!frame.request_failed, "{}", frame.status);
        let results = frame.extension_results.unwrap();
        let proposal = results.proposal.unwrap();
        assert_eq!(proposal.changes, "12 bytes in 2 ranges, 00000010-0000003F");
        assert_eq!(proposal.preview, "00000010: CC CC CC CC → 90 90 90 90");
        assert_eq!(proposal.movement, None);
        assert_eq!(results.summary, "2 int3 runs become NOP");
        assert_eq!(browser_bytes(&mut session), padding_sample());

        // A stale ticket cannot apply the proposal.
        session.request(Request::ExtensionApply {
            ticket: ticket.wrapping_add(1),
            session: false,
            save: false,
        });
        assert!(session.frame().request_failed);
        assert_eq!(browser_bytes(&mut session), padding_sample());

        session.request(Request::ExtensionApply {
            ticket,
            session: false,
            save: false,
        });
        let frame = session.frame();
        assert!(!frame.request_failed, "{}", frame.status);
        assert!(frame.extension_results.is_none());
        assert!(
            frame.status.starts_with("Staged 12 changed bytes"),
            "{}",
            frame.status
        );
        let mut expected = padding_sample();
        expected[0x10..0x14].fill(0x90);
        expected[0x38..0x40].fill(0x90);
        assert_eq!(browser_bytes(&mut session), expected);
        assert!(session.dirty());
        session.request(Request::Undo);
        assert_eq!(browser_bytes(&mut session), padding_sample());
        // The proposal was used once.
        session.request(Request::ExtensionApply {
            ticket,
            session: false,
            save: false,
        });
        assert!(session.frame().request_failed);
    }

    /// Run the edit example again on the block that is still marked.
    fn rerun_in_browser(session: &mut Session<MemorySource>) {
        let index = session
            .frame()
            .extensions
            .iter()
            .position(|entry| entry.name == "Int3 padding to NOP")
            .unwrap();
        session.request(Request::RunExtension {
            index,
            arguments: Vec::new(),
        });
        let ticket = session.frame().extension_run.unwrap().ticket;
        while session.extension_running(ticket) {
            session.request(Request::ExtensionStep {
                ticket,
                elapsed_ms: 0,
            });
        }
    }

    #[test]
    fn browser_saved_decisions_need_storage_outlast_the_session_and_can_be_forgotten() {
        use hiewbie_core::extensions::{Decision, SavedDecision};

        let mut expected = padding_sample();
        expected[0x10..0x14].fill(0x90);
        expected[0x38..0x40].fill(0x90);
        // Without page storage a saved decision is refused and the proposal stays.
        let mut first = Session::new(MemorySource::new(padding_sample()));
        let ticket = propose_in_browser(&mut first, "hex");
        first.request(Request::ExtensionApply {
            ticket,
            session: true,
            save: true,
        });
        let frame = first.frame();
        assert!(frame.request_failed);
        assert_eq!(
            frame.status,
            "This browser cannot store decisions; choose Allow or Deny"
        );
        assert!(frame.extension_results.unwrap().proposal.is_some());
        assert_eq!(browser_bytes(&mut first), padding_sample());

        // With storage the decision is saved and reported once for the page.
        first.request(Request::ExtensionDecisionsRestore {
            records: Vec::new(),
        });
        assert!(!first.frame().request_failed);
        first.request(Request::ExtensionApply {
            ticket,
            session: true,
            save: true,
        });
        let frame = first.frame();
        assert!(!frame.request_failed, "{}", frame.status);
        assert!(
            frame.status.contains("edits always allowed"),
            "{}",
            frame.status
        );
        let records = frame.saved_extension_decisions.unwrap();
        assert_eq!(records.len(), 1);
        assert_eq!(records[0].id, "int3-to-nop");
        assert_eq!(records[0].decision, Decision::Allow);
        assert!(first.frame().saved_extension_decisions.is_none());
        assert_eq!(browser_bytes(&mut first), expected);

        // A new session restores it: the proposal applies without a review.
        let mut second = Session::new(MemorySource::new(padding_sample()));
        second.request(Request::ExtensionDecisionsRestore {
            records: records.clone(),
        });
        propose_in_browser(&mut second, "hex");
        let frame = second.frame();
        assert!(frame.extension_results.is_none());
        assert!(
            frame.status.contains("edits always allowed · F9 saves"),
            "{}",
            frame.status
        );
        assert_eq!(browser_bytes(&mut second), expected);
        let index = frame
            .extensions
            .iter()
            .position(|entry| entry.name == "Int3 padding to NOP")
            .unwrap();
        assert_eq!(
            frame.extensions[index].description,
            "Analyze the marked block · edits always allowed"
        );
        assert_eq!(
            frame.extensions[index].decided.as_deref(),
            Some("applying edits")
        );
        assert_eq!(frame.extensions[0].decided, None);
        second.request(Request::Undo);
        second.request(Request::Discard);

        // Forget removes it; the page is told to store the empty set.
        second.request(Request::ExtensionForget { index });
        let frame = second.frame();
        assert_eq!(
            frame.status,
            "Int3 padding to NOP asks again before applying edits"
        );
        assert_eq!(frame.saved_extension_decisions, Some(Vec::new()));
        assert_eq!(frame.extensions[index].decided, None);
        second.request(Request::ExtensionForget { index });
        assert_eq!(second.frame().status, "No decision for Int3 padding to NOP");
        second.request(Request::ExtensionForget { index: 0 });
        assert!(second.frame().request_failed);
        rerun_in_browser(&mut second);
        let ticket = second.frame().extension_results.unwrap().ticket;
        second.request(Request::ExtensionDiscard {
            ticket,
            session: true,
            save: true,
        });
        let frame = second.frame();
        assert_eq!(
            frame.status,
            "Changes discarded; edits never allowed until forgotten"
        );
        assert_eq!(
            frame.saved_extension_decisions.unwrap()[0].decision,
            Decision::Deny
        );
        second.request(Request::ExtensionResultsClose);
        rerun_in_browser(&mut second);
        assert_eq!(
            second.frame().status,
            "Proposed changes discarded: edits never allowed"
        );
        assert_eq!(browser_bytes(&mut second), padding_sample());

        // Invalid stored records are refused and keep the current decisions.
        second.request(Request::ExtensionDecisionsRestore {
            records: vec![SavedDecision {
                id: "Bad".into(),
                ..records[0].clone()
            }],
        });
        assert!(second.frame().request_failed);
        assert!(second.frame().extensions[index].decided.is_some());

        // A metadata-only change gets a new identity, even when id, version,
        // guest code and requested permissions are unchanged.
        let updated = repack_extension(
            include_bytes!("../../../examples/plugins/int3-to-nop/int3-to-nop.hxe"),
            |manifest| {
                manifest.replace(
                    "Replace marked Int3 padding runs with NOP bytes",
                    "Replace the selected Int3 padding with NOP bytes",
                )
            },
        );
        let mut changed = Session::new(MemorySource::new(padding_sample()));
        changed.request(Request::ExtensionDecisionsRestore { records });
        changed.register_extension(&updated);
        let frame = changed.frame();
        assert!(!frame.request_failed, "{}", frame.status);
        assert_eq!(frame.extensions.last().unwrap().decided, None);
        changed.request(Request::Mode { mode: "hex".into() });
        changed.request(Request::Goto { input: "8".into() });
        changed.request(Request::MarkBlock);
        changed.request(Request::Goto { input: "3F".into() });
        changed.request(Request::MarkBlock);
        rerun_in_browser(&mut changed);
        assert!(
            changed
                .frame()
                .extension_results
                .unwrap()
                .proposal
                .is_some()
        );
        assert_eq!(browser_bytes(&mut changed), padding_sample());
    }

    #[test]
    fn browser_session_decisions_apply_or_discard_later_proposals() {
        let mut session = Session::new(MemorySource::new(padding_sample()));
        let ticket = propose_in_browser(&mut session, "hex");
        session.request(Request::ExtensionApply {
            ticket,
            session: true,
            save: false,
        });
        let frame = session.frame();
        assert!(!frame.request_failed, "{}", frame.status);
        assert!(
            frame.status.contains("edits allowed this session"),
            "{}",
            frame.status
        );
        let mut expected = padding_sample();
        expected[0x10..0x14].fill(0x90);
        expected[0x38..0x40].fill(0x90);
        assert_eq!(browser_bytes(&mut session), expected);
        let entry = frame
            .extensions
            .iter()
            .find(|entry| entry.name == "Int3 padding to NOP")
            .unwrap();
        assert_eq!(
            entry.description,
            "Analyze the marked block · edits allowed"
        );
        session.request(Request::Undo);
        session.request(Request::Discard);
        assert!(!session.dirty());

        // The next run applies without a review.
        let index = session
            .frame()
            .extensions
            .iter()
            .position(|entry| entry.name == "Int3 padding to NOP")
            .unwrap();
        session.request(Request::RunExtension {
            index,
            arguments: Vec::new(),
        });
        let ticket = session.frame().extension_run.unwrap().ticket;
        while session.extension_running(ticket) {
            session.request(Request::ExtensionStep {
                ticket,
                elapsed_ms: 0,
            });
        }
        let frame = session.frame();
        assert!(frame.extension_results.is_none());
        assert!(
            frame.status.starts_with("Staged 12 changed bytes"),
            "{}",
            frame.status
        );
        assert_eq!(browser_bytes(&mut session), expected);
        session.request(Request::Undo);
        session.request(Request::Discard);

        // A deny decision replaces the allow decision.
        let mut denied = Session::new(MemorySource::new(padding_sample()));
        let ticket = propose_in_browser(&mut denied, "hex");
        denied.request(Request::ExtensionDiscard {
            ticket,
            session: true,
            save: false,
        });
        assert_eq!(
            denied.frame().status,
            "Changes discarded; edits denied this session"
        );
        denied.request(Request::ExtensionResultsClose);
        let index = denied
            .frame()
            .extensions
            .iter()
            .position(|entry| entry.name == "Int3 padding to NOP")
            .unwrap();
        denied.request(Request::RunExtension {
            index,
            arguments: Vec::new(),
        });
        let ticket = denied.frame().extension_run.unwrap().ticket;
        while denied.extension_running(ticket) {
            denied.request(Request::ExtensionStep {
                ticket,
                elapsed_ms: 0,
            });
        }
        let frame = denied.frame();
        assert_eq!(
            frame.status,
            "Proposed changes discarded: edits denied this session"
        );
        let results = frame.extension_results.unwrap();
        assert!(results.proposal.is_none());
        assert_eq!(results.rows.len(), 2);
        assert_eq!(browser_bytes(&mut denied), padding_sample());
        assert!(!denied.dirty());
    }

    #[test]
    fn browser_keeps_findings_as_comments_and_removes_them_again() {
        let mut session = session_with_plugin();
        session
            .editor
            .dispatch(Command::GotoFileTarget(FileOffset::new(4)))
            .unwrap();
        let index = analysis_index(&mut session);
        session.request(Request::RunExtension {
            index,
            arguments: Vec::new(),
        });
        let ticket = session.frame().extension_run.unwrap().ticket;
        while session.extension_running(ticket) {
            session.request(Request::ExtensionStep {
                ticket,
                elapsed_ms: 0,
            });
        }
        let results = session.frame().extension_results.unwrap();
        assert!(!results.kept && results.keep_available);
        session.request(Request::ExtensionKeep { ticket: ticket + 1 });
        assert!(session.frame().request_failed);
        session.request(Request::ExtensionKeep { ticket });
        let frame = session.frame();
        assert!(!frame.request_failed, "{}", frame.status);
        assert_eq!(frame.status, "Added 2 comments");
        let results = frame.extension_results.unwrap();
        assert!(results.kept && results.keep_available);
        let owners: Vec<_> = session
            .editor
            .annotations()
            .entries()
            .iter()
            .map(|entry| {
                (
                    entry.anchor.offset.expect("file-backed fixture"),
                    entry.owner.as_deref(),
                )
            })
            .collect();
        assert_eq!(
            owners,
            [(0x10, Some("int3-runs")), (0x38, Some("int3-runs"))]
        );
        assert!(!session.dirty());
        session.request(Request::ExtensionKeep { ticket });
        let frame = session.frame();
        assert_eq!(frame.status, "Removed 2 comments");
        let results = frame.extension_results.unwrap();
        assert!(!results.kept && results.keep_available);
        assert!(session.editor.annotations().entries().is_empty());
    }

    #[test]
    fn browser_marks_findings_until_cleared_or_the_document_changes() {
        let mut session = session_with_plugin();
        session
            .editor
            .dispatch(Command::GotoFileTarget(FileOffset::new(4)))
            .unwrap();
        let index = analysis_index(&mut session);
        session.request(Request::RunExtension {
            index,
            arguments: Vec::new(),
        });
        let ticket = session.frame().extension_run.unwrap().ticket;
        while session.extension_running(ticket) {
            session.request(Request::ExtensionStep {
                ticket,
                elapsed_ms: 0,
            });
        }
        let results = session.frame().extension_results.unwrap();
        assert!(!results.marked && results.mark_available);
        session.request(Request::ExtensionMark { ticket });
        let frame = session.frame();
        assert!(!frame.request_failed, "{}", frame.status);
        assert_eq!(frame.status, "Marked 2 findings until the document changes");
        let results = frame.extension_results.unwrap();
        assert!(results.marked && results.mark_available);
        let style = |session: &Session<MemorySource>, offset: u64| {
            session.annotation_style(FileOffset::new(offset))
        };
        assert!(matches!(style(&session, 0x10), Some(Style::ExtensionMark)));
        assert!(style(&session, 0x20).is_none());
        assert!(!session.dirty());

        session.request(Request::ExtensionMark { ticket });
        let frame = session.frame();
        assert_eq!(frame.status, "Marks cleared");
        let results = frame.extension_results.unwrap();
        assert!(!results.marked && results.mark_available);
        assert!(style(&session, 0x10).is_none());

        // A change to the document hides the marks.
        session.request(Request::ExtensionMark { ticket });
        session.request(Request::ExtensionResultsClose);
        assert!(matches!(style(&session, 0x38), Some(Style::ExtensionMark)));
        session.request(Request::Mode { mode: "hex".into() });
        // The label shows at a marked byte and nowhere else.
        session.request(Request::Goto { input: "39".into() });
        assert_eq!(session.frame().status, "[int3-runs] int3 padding");
        session.request(Request::Goto { input: "0".into() });
        assert_eq!(session.frame().status, "");
        session.request(Request::Begin);
        session.request(Request::Key { input: '4' });
        assert!(session.dirty());
        session.request(Request::Undo);
        session.request(Request::Discard);
        assert!(style(&session, 0x38).is_none());
        session.request(Request::Goto { input: "39".into() });
        assert_eq!(session.frame().status, "");
        // A stale ticket cannot mark anything.
        session.request(Request::ExtensionMark { ticket });
        assert!(session.frame().request_failed);
    }

    #[test]
    fn browser_empty_results_only_offer_cleanup_for_the_same_extension() {
        use hiewbie_core::annotations::{AnnotationDomain, AnnotationText, TextAnnotation};

        let mut session = session_with_plugin();
        session
            .editor
            .dispatch(Command::SetAnnotationText {
                id: None,
                domain: AnnotationDomain::File,
                kind: TextAnnotation::Name,
                text: AnnotationText::new("mine").unwrap(),
            })
            .unwrap();
        let original = session.editor.annotations().entries().to_vec();
        session
            .editor
            .dispatch(Command::GotoFileTarget(FileOffset::new(4)))
            .unwrap();
        let index = analysis_index(&mut session);
        session.request(Request::RunExtension {
            index,
            arguments: Vec::new(),
        });
        let ticket = finish_extension(&mut session);
        session.request(Request::ExtensionMark { ticket });
        session.request(Request::ExtensionKeep { ticket });
        session.request(Request::ExtensionResultsClose);
        session
            .editor
            .dispatch(Command::GotoFileTarget(FileOffset::new(0x3f)))
            .unwrap();
        session.request(Request::RunExtension {
            index,
            arguments: Vec::new(),
        });
        let ticket = finish_extension(&mut session);
        let results = session.frame().extension_results.unwrap();
        assert!(results.rows.is_empty());
        assert!(results.marked && results.kept && results.mark_available && results.keep_available);

        session.request(Request::ExtensionKeep { ticket });
        assert_eq!(session.editor.annotations().entries(), original);
        let remaining = session.frame().extension_results.unwrap();
        assert!(remaining.marked && remaining.mark_available);
        assert!(!remaining.kept && !remaining.keep_available);
        session.request(Request::ExtensionKeep { ticket });
        assert!(session.frame().request_failed);
        session.request(Request::ExtensionMark { ticket });
        let results = session.frame().extension_results.unwrap();
        assert!(
            !results.marked && !results.kept && !results.mark_available && !results.keep_available
        );
        assert_eq!(session.editor.annotations().entries(), original);
    }

    #[test]
    fn browser_extension_follows_the_cursor_until_stopped() {
        use hiewbie_plugin::FollowStep;
        use std::time::Duration;

        let follow = |session: &mut Session<MemorySource>| {
            let mut changed = false;
            while session.extension_follow_pending() {
                changed |= session.step_extension_follow(Duration::ZERO) != FollowStep::Running;
            }
            changed
        };
        let marked = |session: &Session<MemorySource>, offset: u64| {
            session.editor.extension_mark(FileOffset::new(offset))
        };
        let mut session = session_with_plugin();
        session.request(Request::Mode { mode: "hex".into() });
        let index = analysis_index(&mut session);
        assert_eq!(session.frame().extensions[0].follows, None);
        assert_eq!(session.frame().extensions[index].follows, Some(false));
        assert!(!session.frame().extension_follow_pending);

        session.request(Request::ExtensionFollow { index });
        let frame = session.frame();
        assert_eq!(frame.status, "Int3 padding runs follows the cursor");
        assert_eq!(frame.extensions[index].follows, Some(true));
        assert!(frame.extension_follow_pending);
        assert!(follow(&mut session));
        assert!(marked(&session, 0x10) && marked(&session, 0x38));
        assert!(!session.frame().extension_follow_pending);

        // The analysis starts at the cursor, so moving past a run drops it.
        session.request(Request::Goto { input: "20".into() });
        assert!(session.frame().extension_follow_pending);
        assert!(follow(&mut session));
        assert!(!marked(&session, 0x10) && marked(&session, 0x38));

        // An edit pauses it and hides the marks; the next state resumes it.
        session.request(Request::Begin);
        session.request(Request::Key { input: '4' });
        assert!(!session.frame().extension_follow_pending);
        assert!(!marked(&session, 0x38));
        assert_eq!(
            session.step_extension_follow(Duration::ZERO),
            FollowStep::Idle
        );
        session.request(Request::Discard);
        assert!(follow(&mut session));
        assert!(marked(&session, 0x38));
        assert!(!session.dirty());

        session.request(Request::ExtensionFollow { index });
        let frame = session.frame();
        assert_eq!(
            frame.status,
            "Int3 padding runs no longer follows the cursor"
        );
        assert_eq!(frame.extensions[index].follows, Some(false));
        assert!(!marked(&session, 0x38) && !frame.extension_follow_pending);
        session.request(Request::ExtensionFollow { index: 0 });
        assert!(session.frame().request_failed);
    }

    #[test]
    fn browser_review_blocks_finding_actions_until_the_report_is_visible() {
        let mut session = Session::new(MemorySource::new(padding_sample()));
        let ticket = propose_in_browser(&mut session, "hex");
        let review = session.frame().extension_results.unwrap();
        assert!(review.proposal.is_some() && !review.rows.is_empty());
        for request in [
            Request::ExtensionMark { ticket },
            Request::ExtensionKeep { ticket },
        ] {
            session.request(request);
            assert!(session.frame().request_failed);
        }
        assert!(!review.mark_available && !review.keep_available);
        assert!(session.editor.extension_marks_owner().is_none());
        assert!(session.editor.annotations().entries().is_empty());
        session.request(Request::ExtensionDiscard {
            ticket,
            session: false,
            save: false,
        });
        let report = session.frame().extension_results.unwrap();
        assert!(report.mark_available && report.keep_available);
        session.request(Request::ExtensionMark { ticket });
        session.request(Request::ExtensionKeep { ticket });
        let report = session.frame().extension_results.unwrap();
        assert!(report.marked && report.kept);
        assert_eq!(browser_bytes(&mut session), padding_sample());
        assert!(!session.dirty());
    }

    #[test]
    fn browser_discards_a_proposal_or_refuses_it_in_read_only_and_text_view() {
        let mut session = Session::new(MemorySource::new(padding_sample()));
        let ticket = propose_in_browser(&mut session, "hex");
        session.request(Request::ExtensionDiscard {
            ticket,
            session: false,
            save: false,
        });
        let frame = session.frame();
        assert_eq!(frame.status, "Changes discarded; the document is unchanged");
        let results = frame.extension_results.unwrap();
        assert!(results.proposal.is_none());
        assert_eq!(results.rows.len(), 2);
        session.request(Request::ExtensionApply {
            ticket,
            session: false,
            save: false,
        });
        assert!(session.frame().request_failed);
        assert_eq!(browser_bytes(&mut session), padding_sample());
        assert!(!session.dirty());

        let mut text = Session::new(MemorySource::new(padding_sample()));
        // The block input needs Hex or Decode, so Text uses a window manifest.
        let artifact = repack_extension(
            include_bytes!("../../../examples/plugins/int3-to-nop/int3-to-nop.hxe"),
            |manifest| {
                manifest
                    .replace("input=block", "input=window")
                    .replace("id=int3-to-nop", "id=int3-window")
            },
        );
        text.register_extension(&artifact);
        assert!(!text.frame().request_failed, "{}", text.frame().status);
        text.request(Request::Mode {
            mode: "text".into(),
        });
        let index = text.frame().extensions.len() - 1;
        text.request(Request::RunExtension {
            index,
            arguments: Vec::new(),
        });
        let ticket = text.frame().extension_run.unwrap().ticket;
        while text.extension_running(ticket) {
            text.request(Request::ExtensionStep {
                ticket,
                elapsed_ms: 0,
            });
        }
        let frame = text.frame();
        assert!(
            frame
                .status
                .starts_with("Proposed changes discarded: Text view"),
            "{}",
            frame.status
        );
        assert!(frame.extension_results.unwrap().proposal.is_none());
        assert_eq!(browser_bytes(&mut text), padding_sample());
    }

    #[test]
    fn browser_runs_a_wasm_analysis_in_steps_and_goes_to_a_finding() {
        let mut session = session_with_plugin();
        session
            .editor
            .dispatch(Command::GotoFileTarget(FileOffset::new(4)))
            .unwrap();
        let index = analysis_index(&mut session);
        session.request(Request::RunExtension {
            index,
            arguments: Vec::new(),
        });
        let frame = session.frame();
        assert!(!frame.request_failed, "{}", frame.status);
        let ticket = frame.extension_run.unwrap().ticket;
        // Other requests wait while the analysis owns the session.
        session.request(Request::MarkBlock);
        assert!(session.frame().block_offset.is_none());
        let mut steps = 0;
        while session.extension_running(ticket) {
            steps += 1;
            assert!(steps < 32, "the example needs only a few slices");
            session.request(Request::ExtensionStep {
                ticket,
                elapsed_ms: 0,
            });
        }
        assert!(session.frame().extension_run.is_none());
        let frame = session.frame();
        assert!(!frame.request_failed, "{}", frame.status);
        let results = frame.extension_results.unwrap();
        assert_eq!(results.summary, "2 int3 runs of 4 or more bytes");
        // The window starts at the cursor, so the run at 0x10 is the first.
        let rows: Vec<_> = results
            .rows
            .iter()
            .map(|row| (row.offset.as_str(), row.length.as_str(), row.label.as_str()))
            .collect();
        assert_eq!(
            rows,
            [
                ("00000010", "4", "int3 padding"),
                ("00000038", "8", "int3 padding")
            ]
        );
        // A stale ticket from an earlier run is refused.
        session.request(Request::ExtensionFinding {
            ticket: ticket + 1,
            index: 1,
        });
        assert!(session.frame().request_failed);
        session.request(Request::ExtensionFinding { ticket, index: 1 });
        let frame = session.frame();
        assert!(!frame.request_failed, "{}", frame.status);
        assert!(frame.extension_results.is_none());
        assert_eq!(session.editor.cursor().get(), 0x38);
        session.request(Request::PointerReturn);
        assert_eq!(session.editor.cursor().get(), 4);
        assert!(!session.dirty());
    }

    #[test]
    fn browser_gives_the_page_a_link_and_keeps_the_results() {
        let mut file = vec![0; 0x60];
        file[..2].copy_from_slice(b"MZ");
        file[0x3c] = 0x40;
        file[0x40..0x42].copy_from_slice(b"PE");
        file[0x48..0x4c].copy_from_slice(&951_827_696_u32.to_le_bytes());
        let mut session = Session::new(MemorySource::new(file));
        session.register_extension(include_bytes!(
            "../../../examples/plugins/pe-time/pe-time.hxe"
        ));
        let index = session.frame().extensions.len() - 1;
        session.request(Request::RunExtension {
            index,
            arguments: Vec::new(),
        });
        let ticket = session.frame().extension_run.unwrap().ticket;
        while session.extension_running(ticket) {
            session.request(Request::ExtensionStep {
                ticket,
                elapsed_ms: 0,
            });
        }
        let view = session.frame().extension_results.unwrap().view;
        assert_eq!(view[0].text, "Linked 2000-02-29 12:34:56 UTC");
        assert_eq!(view[1].command, Some("asks to set the time of the file"));
        assert_eq!(view[2].command, Some("asks to open a link"));
        let mut open = |index| {
            session.request(Request::ExtensionViewRow {
                ticket,
                index,
                column: 0,
            });
            let frame = session.frame();
            assert!(frame.extension_results.is_some());
            (frame.extension_link, frame.request_failed, frame.status)
        };
        let url = "https://learn.microsoft.com/windows/win32/debug/pe-format";
        for _ in 0..2 {
            assert_eq!(open(2).0.as_deref(), Some(url));
        }
        // The next request is not about the link any more.
        let (link, failed, status) = open(1);
        assert_eq!((link, failed), (None, true));
        assert!(
            status.contains("A browser cannot change the time of a file"),
            "{status}"
        );
    }

    #[test]
    fn browser_passes_a_plain_row_command_to_the_page_once() {
        let mut session = Session::new(MemorySource::new(vec![0x90; 0x40]));
        session.register_extension(include_bytes!(
            "../../../examples/plugins/command-menu/command-menu.hxe"
        ));
        let frame = session.frame();
        assert_eq!(frame.extension_commands.len(), 1);
        assert_eq!(
            frame.extension_commands[0].id,
            "extension.command-menu.open"
        );
        assert_eq!(
            frame.extension_commands[0].shortcut.as_deref(),
            Some("Alt+Shift+G")
        );
        assert_eq!(frame.extension_commands[0].unavailable, None);
        session
            .editor
            .dispatch(Command::SetMode(ViewMode::Hex))
            .unwrap();
        let choose = |session: &mut Session<MemorySource>, text: &str| {
            session.request(Request::RunExtensionCommand {
                id: "extension.command-menu.open".into(),
                arguments: Vec::new(),
            });
            let ticket = session.frame().extension_run.unwrap().ticket;
            while session.extension_running(ticket) {
                session.request(Request::ExtensionStep {
                    ticket,
                    elapsed_ms: 0,
                });
            }
            let view = session.frame().extension_results.unwrap().view;
            let index = view.iter().position(|row| row.text.contains(text)).unwrap();
            session.request(Request::ExtensionViewRow {
                ticket,
                index,
                column: 0,
            });
            session.frame()
        };

        // The page has the dialog of this command, and opens it once.
        let frame = choose(&mut session, "Calculator");
        assert!(!frame.request_failed, "{}", frame.status);
        assert_eq!(frame.extension_action, Some("tools.calculator"));
        assert!(frame.extension_results.is_none());
        session.request(Request::ExtensionResultsClose);
        assert_eq!(session.frame().extension_action, None);

        // The editor runs this one itself.
        let frame = choose(&mut session, "Mark the whole file");
        assert!(!frame.request_failed, "{}", frame.status);
        assert_eq!(frame.extension_action, None);
        let block = session.editor.block_selection().unwrap().range;
        assert_eq!((block.offset.get(), block.len), (0, 0x40));

        // The page names the first two differently.
        for (text, action) in [
            ("Files of the command line", "file.history"),
            ("Macros", "macro.play"),
            ("Information about", "file.information"),
        ] {
            let frame = choose(&mut session, text);
            assert_eq!(frame.extension_action, Some(action), "{}", frame.status);
        }

        // This needs the native editor. The view stays open.
        let frame = choose(&mut session, "recording");
        assert!(frame.request_failed);
        assert!(frame.status.contains("browser"), "{}", frame.status);
        assert_eq!(frame.extension_action, None);
        assert!(frame.extension_results.is_some());
        session.request(Request::ExtensionResultsClose);
    }

    #[test]
    fn browser_runs_an_extension_row_command_once() {
        // A DOS header with a program after it, and a PE header at 80h.
        let mut bytes = vec![0; 0xb0];
        bytes[..2].copy_from_slice(b"MZ");
        bytes[0x08] = 4;
        bytes[0x3c] = 0x80;
        bytes[0x80..0x84].copy_from_slice(b"PE\0\0");
        let mut session = Session::new(MemorySource::new(bytes.clone()));
        session.register_extension(include_bytes!(
            "../../../examples/plugins/mz-header/mz-header.hxe"
        ));
        session
            .editor
            .dispatch(Command::SetMode(ViewMode::Hex))
            .unwrap();
        let run = |session: &mut Session<MemorySource>| {
            let index = session.frame().extensions.len() - 1;
            session.request(Request::RunExtension {
                index,
                arguments: Vec::new(),
            });
            let ticket = session.frame().extension_run.unwrap().ticket;
            while session.extension_running(ticket) {
                session.request(Request::ExtensionStep {
                    ticket,
                    elapsed_ms: 0,
                });
            }
            let view = session.frame().extension_results.unwrap().view;
            let row = |command: &str| {
                view.iter()
                    .position(|row| row.command == Some(command))
                    .unwrap()
            };
            (
                ticket,
                row("marks the range as a block"),
                row("shows the address in Decode"),
            )
        };

        let (ticket, block, _) = run(&mut session);
        session.request(Request::ExtensionViewRow {
            ticket,
            index: block,
            column: 0,
        });
        let frame = session.frame();
        assert!(!frame.request_failed, "{}", frame.status);
        assert!(frame.extension_results.is_none());
        let range = session.editor.block_selection().unwrap().range;
        assert_eq!((range.offset.get(), range.len), (0x80, 24));

        // The same ticket cannot run the command again.
        session.editor.dispatch(Command::ClearBlock).unwrap();
        session.request(Request::ExtensionViewRow {
            ticket,
            index: block,
            column: 0,
        });
        assert!(session.frame().request_failed);
        assert!(session.editor.block_selection().is_none());

        // Closing the panel drops the command.
        session
            .editor
            .dispatch(Command::Goto(FileOffset::new(0)))
            .unwrap();
        let (ticket, _, code) = run(&mut session);
        session.request(Request::ExtensionResultsClose);
        session.request(Request::ExtensionViewRow {
            ticket,
            index: code,
            column: 0,
        });
        assert!(session.frame().request_failed);
        assert_eq!(session.editor.mode(), ViewMode::Hex);

        // A change after the run refuses the command and keeps the panel.
        let (ticket, _, code) = run(&mut session);
        for command in [
            Command::BeginEdit,
            Command::WriteByte(1),
            Command::DiscardEdit,
        ] {
            session.editor.dispatch(command).unwrap();
        }
        session.request(Request::ExtensionViewRow {
            ticket,
            index: code,
            column: 0,
        });
        let frame = session.frame();
        assert!(frame.status.contains("changed after"), "{}", frame.status);
        assert!(frame.extension_results.is_some());
        assert_eq!(session.editor.mode(), ViewMode::Hex);

        session
            .editor
            .dispatch(Command::Goto(FileOffset::new(0)))
            .unwrap();
        let (ticket, _, code) = run(&mut session);
        session.request(Request::ExtensionViewRow {
            ticket,
            index: code,
            column: 0,
        });
        assert_eq!(session.editor.mode(), ViewMode::Code);
        assert_eq!(session.editor.cursor().get(), 0x40);
        assert!(!session.editor.document().is_dirty());
    }

    #[test]
    fn browser_shows_an_extension_view_and_goes_to_a_linked_row() {
        // A DOS header at 10h whose e_lfanew points to an AMD64 PE header.
        let mut bytes = vec![0; 0x10 + 0x80 + 24 + 8];
        bytes[0x10..0x12].copy_from_slice(b"MZ");
        bytes[0x4c..0x50].copy_from_slice(&0x80_u32.to_le_bytes());
        bytes[0x90..0x94].copy_from_slice(b"PE\0\0");
        bytes[0x94..0x96].copy_from_slice(&0x8664_u16.to_le_bytes());
        let mut session = Session::new(MemorySource::new(bytes.clone()));
        session.register_extension(include_bytes!(
            "../../../examples/plugins/mz-header/mz-header.hxe"
        ));
        session
            .editor
            .dispatch(Command::GotoFileTarget(FileOffset::new(0x10)))
            .unwrap();
        let frame = session.frame();
        assert!(!frame.request_failed, "{}", frame.status);
        let index = frame
            .extensions
            .iter()
            .position(|entry| entry.name == "MZ and PE headers")
            .unwrap();
        session.request(Request::RunExtension {
            index,
            arguments: Vec::new(),
        });
        let ticket = session.frame().extension_run.unwrap().ticket;
        while session.extension_running(ticket) {
            session.request(Request::ExtensionStep {
                ticket,
                elapsed_ms: 0,
            });
        }
        let results = session.frame().extension_results.unwrap();
        assert_eq!(
            results.summary,
            "DOS and PE file headers; Space folds a section"
        );
        let row = |text: &str| {
            results
                .view
                .iter()
                .position(|row| row.text.starts_with(text))
                .unwrap()
        };
        assert_eq!(results.view[0].offset, None);
        assert_eq!(results.view[0].text, "- DOS header");
        let machine = row("Machine");
        assert_eq!(results.view[machine].offset.as_deref(), Some("00000094"));
        assert!(results.view[machine].text.ends_with("8664  AMD64"));
        assert_eq!(
            results
                .rows
                .iter()
                .map(|row| (row.offset.as_str(), row.label.as_str()))
                .collect::<Vec<_>>(),
            [("00000010", "MZ signature"), ("00000090", "PE signature")]
        );

        // A heading has no address, and a stale ticket is refused.
        session.request(Request::ExtensionViewRow {
            ticket,
            index: 0,
            column: 0,
        });
        let frame = session.frame();
        assert!(frame.request_failed);
        assert!(frame.status.contains("no address"), "{}", frame.status);
        assert!(frame.extension_results.is_some());
        session.request(Request::ExtensionViewRow {
            ticket: ticket + 1,
            index: machine,
            column: 0,
        });
        assert!(session.frame().request_failed);
        session.request(Request::ExtensionViewRow {
            ticket,
            index: machine,
            column: 0,
        });
        let frame = session.frame();
        assert!(!frame.request_failed, "{}", frame.status);
        assert!(frame.extension_results.is_none());
        assert_eq!(session.editor.cursor().get(), 0x94);
        session.request(Request::PointerReturn);
        assert_eq!(session.editor.cursor().get(), 0x10);
        assert_eq!(browser_bytes(&mut session), bytes[..0x40]);
        assert!(!session.dirty());
    }

    /// A session whose `mz-header` view is open, with its ticket.
    fn session_with_open_view() -> (Session<MemorySource>, u32) {
        let mut bytes = vec![0; 0x80 + 24];
        bytes[..2].copy_from_slice(b"MZ");
        bytes[0x3c..0x40].copy_from_slice(&0x80_u32.to_le_bytes());
        bytes[0x80..0x84].copy_from_slice(b"PE\0\0");
        let mut session = Session::new(MemorySource::new(bytes));
        session.register_extension(include_bytes!(
            "../../../examples/plugins/mz-header/mz-header.hxe"
        ));
        let index = session
            .frame()
            .extensions
            .iter()
            .position(|entry| entry.name == "MZ and PE headers")
            .unwrap();
        session.request(Request::RunExtension {
            index,
            arguments: Vec::new(),
        });
        let ticket = finish_extension(&mut session);
        (session, ticket)
    }

    #[test]
    fn browser_passes_a_value_with_a_function_key() {
        let mut file = b"!<arch>\n".to_vec();
        let table = b"\0\0\0\x02\0\0\0\x62\0\0\0\x62first_one\0second\0\0";
        for (name, data) in [("/", &table[..]), ("b.o/", b"code")] {
            file.extend(format!("{name:<48}{:<10}`\n", data.len()).bytes());
            file.extend(data);
        }
        let mut session = Session::new(MemorySource::new(file));
        // The value is hexadecimal here, so that a wrong one is possible.
        let artifact = repack_extension(
            include_bytes!("../../../examples/plugins/library-symbols/library-symbols.hxe"),
            |manifest| manifest.replace("filter:text:", "filter:hex:"),
        );
        session.register_extension(&artifact);
        let index = session.frame().extensions.len() - 1;
        session.request(Request::RunExtension {
            index,
            arguments: vec!["6F".into()],
        });
        let ticket = finish_extension(&mut session);
        let results = |session: &mut Session<MemorySource>| {
            let results = session.frame().extension_results.unwrap();
            let [action] = &results.actions[..] else {
                panic!("expected one key");
            };
            assert_eq!(
                (action.key.as_str(), action.label.as_str()),
                ("F5", "Filter")
            );
            let asks = action.asks.as_ref().unwrap();
            assert_eq!(asks.label, "Part of the name");
            (results.summary, asks.text.clone())
        };
        assert_eq!(
            results(&mut session),
            ("2 of 2 symbols".into(), "6F".into())
        );

        let pass = |session: &mut Session<MemorySource>, key: &str, value: &str| {
            session.request(Request::ExtensionViewValue {
                ticket,
                index: 0,
                column: 0,
                key: key.into(),
                value: value.into(),
            });
        };
        // The key needs a value, the value has to fit, and other keys take none.
        session.request(Request::ExtensionViewEvent {
            ticket,
            index: 0,
            column: 0,
            key: "F5".into(),
        });
        assert!(session.frame().status.contains("This key asks for a value"));
        pass(&mut session, "F5", "7x");
        let frame = session.frame();
        assert!(frame.request_failed, "{}", frame.status);
        assert!(
            frame.status.contains("Part of the name:"),
            "{}",
            frame.status
        );
        pass(&mut session, "a", "73");
        assert!(session.frame().status.contains("This key takes no value"));
        assert!(session.frame().extension_run.is_none());
        assert_eq!(
            results(&mut session),
            ("2 of 2 symbols".into(), "6F".into())
        );

        // "sec"
        pass(&mut session, "F5", "73 65 63");
        finish_extension(&mut session);
        let expected = ("1 of 2 symbols".into(), "73 65 63".into());
        assert_eq!(results(&mut session), expected);
        assert_eq!(
            session.frame().extensions[index].arguments[0].text,
            "73 65 63"
        );
    }

    #[test]
    fn browser_runs_the_function_keys_of_a_view() {
        let (mut session, ticket) = session_with_open_view();
        let actions = |session: &mut Session<MemorySource>| {
            let results = session.frame().extension_results.unwrap();
            results
                .actions
                .into_iter()
                .map(|action| {
                    assert!(["Fold", "Unfold"].contains(&action.label.as_str()));
                    (action.key, action.description, action.available)
                })
                .collect::<Vec<_>>()
        };
        let row = |key: &str, text: &str, available| (key.to_owned(), text.to_owned(), available);
        assert_eq!(
            actions(&mut session),
            [
                row("F5", "Fold both sections", true),
                row("F6", "Both sections are unfolded", false)
            ]
        );

        // A key that does nothing now, or that the manifest does not name, does
        // not reach the module and does not end the view.
        let press = |session: &mut Session<MemorySource>, ticket, key: &str| {
            session.request(Request::ExtensionViewEvent {
                ticket,
                index: 3,
                column: 0,
                key: key.into(),
            });
        };
        for key in ["F6", "F7", "Shift+F5", "F8", "F55"] {
            press(&mut session, ticket, key);
            assert!(session.frame().request_failed, "{key}");
            assert!(session.extension_run.is_none());
        }
        press(&mut session, ticket, "F5");
        finish_extension(&mut session);
        let folded = session.frame().extension_results.unwrap();
        assert_eq!(folded.view[0].text, "+ DOS header");
        assert_eq!(
            actions(&mut session),
            [
                row("F5", "Both sections are folded", false),
                row("F6", "Unfold both sections", true)
            ]
        );
    }

    #[test]
    fn browser_offers_derived_output_until_the_results_close() {
        let mut session = Session::new(MemorySource::new(vec![0xde, 0xad, 0xbe, 0xef]));
        session.register_extension(include_bytes!(
            "../../../examples/plugins/copy-as-c/copy-as-c.hxe"
        ));
        let frame = session.frame();
        assert!(!frame.request_failed, "{}", frame.status);
        let index = frame.extensions.len() - 1;
        assert!(frame.extensions[index].block);
        assert!(
            frame.extensions[index]
                .description
                .ends_with("· has output")
        );
        for offset in [1, 2] {
            session
                .editor
                .dispatch(Command::Goto(FileOffset::new(offset)))
                .unwrap();
            session.editor.dispatch(Command::ToggleBlock).unwrap();
        }
        session.request(Request::RunExtension {
            index,
            arguments: Vec::new(),
        });
        let ticket = finish_extension(&mut session);
        let results = session.frame().extension_results.unwrap();
        assert_eq!(results.summary, "2 bytes as a C array");
        assert!(!results.mark_available && !results.keep_available);
        let output = results.output.unwrap();
        assert_eq!((output.kind, output.length), ("text", 96));
        let text = std::str::from_utf8(session.extension_output(ticket).unwrap()).unwrap();
        assert!(text.ends_with("    0xad, 0xbe,\n};\n"), "{text}");
        assert!(session.extension_output(ticket + 1).is_none());
        session.request(Request::ExtensionResultsClose);
        assert!(session.extension_output(ticket).is_none());
        assert!(!session.dirty());
    }

    #[test]
    fn browser_asks_for_the_values_an_extension_needs() {
        let mut bytes = vec![0; 32];
        bytes[8..12].copy_from_slice(&0x40_1000_u32.to_le_bytes());
        let mut session = Session::new(MemorySource::new(bytes));
        session.register_extension(include_bytes!(
            "../../../examples/plugins/dwords-in-range/dwords-in-range.hxe"
        ));
        let frame = session.frame();
        assert!(!frame.request_failed, "{}", frame.status);
        let index = frame.extensions.len() - 1;
        let entry = &frame.extensions[index];
        assert!(entry.description.ends_with("· has values"));
        assert_eq!(entry.follows, None);
        let fields = |session: &mut Session<MemorySource>| {
            session.frame().extensions[index]
                .arguments
                .iter()
                .map(|argument| (argument.label.clone(), argument.text.clone()))
                .collect::<Vec<_>>()
        };
        assert_eq!(
            fields(&mut session),
            [
                ("Lowest value".to_owned(), "400000".to_owned()),
                ("Highest value".to_owned(), "40FFFF".to_owned()),
            ]
        );

        // Wrong text or a missing value starts nothing and keeps the fields.
        for (arguments, message) in [
            (vec![], "the extension needs other arguments now"),
            (
                vec!["400000".to_owned(), "high".to_owned()],
                "Highest value: enter hex, or decimal with t",
            ),
        ] {
            session.request(Request::RunExtension { index, arguments });
            let frame = session.frame();
            assert!(frame.request_failed && frame.status.contains(message));
            assert!(frame.extension_run.is_none());
        }
        assert_eq!(fields(&mut session)[1].1, "40FFFF");

        session.request(Request::RunExtension {
            index,
            arguments: vec!["401000".into(), "4198400t".into()],
        });
        finish_extension(&mut session);
        let results = session.frame().extension_results.unwrap();
        assert_eq!(results.summary, "1 dwords in the range");
        assert_eq!(results.rows[0].label, "dword 00401000");
        assert_eq!(fields(&mut session)[1].1, "4198400t");
    }

    #[test]
    fn browser_offers_the_listed_values_of_a_choice() {
        let mut session = Session::new(MemorySource::new(b"123456789".to_vec()));
        session.register_extension(include_bytes!(
            "../../../examples/plugins/block-sum/block-sum.hxe"
        ));
        let range = hiewbie_core::formats::FileRange {
            offset: FileOffset::new(0),
            len: 9,
        };
        let command = Command::SelectFileBlock(range);
        session.editor.dispatch(command).unwrap();
        let revision = session.editor.document().revision().unwrap();
        let other = hiewbie_core::ExtensionMark {
            range,
            label: "other result".into(),
            is_name: false,
            color: None,
        };
        session
            .editor
            .set_extension_marks("other", revision.clone(), vec![other.clone()])
            .unwrap();
        session
            .editor
            .toggle_extension_findings("other", revision, vec![other])
            .unwrap();
        let index = session.frame().extensions.len() - 1;
        let field = |session: &mut Session<MemorySource>| {
            let argument = &session.frame().extensions[index].arguments[0];
            (argument.text.clone(), argument.choices.join("|"))
        };
        let choices = "CRC-32|CRC-16|Adler-32|Sum of bytes|XOR of bytes".to_owned();
        assert_eq!(field(&mut session), ("CRC-32".into(), choices.clone()));
        let entry = &session.frame().extensions[index];
        assert_eq!(entry.version, "1.0.0");
        assert_eq!(entry.help[0], "Computes one checksum of the marked block.");
        session.request(Request::RunExtension {
            index,
            arguments: vec!["MD5".into()],
        });
        let frame = session.frame();
        assert!(frame.request_failed && frame.extension_run.is_none());
        assert!(frame.status.contains("Checksum: choose CRC-32, CRC-16"));

        session.request(Request::RunExtension {
            index,
            arguments: vec!["CRC-16".into()],
        });
        finish_extension(&mut session);
        let results = session.frame().extension_results.unwrap();
        assert_eq!(results.summary, "CRC-16: BB3D");
        assert!(results.rows.is_empty());
        assert!(!results.mark_available && !results.keep_available);
        session.request(Request::ExtensionMark {
            ticket: results.ticket,
        });
        assert!(session.frame().request_failed);
        assert_eq!(session.editor.extension_marks_owner(), Some("other"));
        session.request(Request::ExtensionKeep {
            ticket: results.ticket,
        });
        assert!(session.frame().request_failed);
        assert!(
            session
                .editor
                .annotations()
                .entries()
                .iter()
                .any(|entry| entry.owner.as_deref() == Some("other"))
        );
        assert_eq!(field(&mut session), ("CRC-16".into(), choices));
    }

    #[test]
    fn browser_runs_an_extension_with_the_service_of_another_one() {
        let mut session = Session::new(MemorySource::new(
            b"\0aHR0cDovL2V4YW1wbGUuY29tLw==\0".to_vec(),
        ));
        session.register_extension(include_bytes!(
            "../../../examples/plugins/base64-text/base64-text.hxe"
        ));
        let client = session.frame().extensions.len() - 1;
        assert_eq!(
            session.frame().extension_commands[0].unavailable.as_deref(),
            Some("Load an extension that provides base64 1")
        );
        let run = |session: &mut Session<MemorySource>, index| {
            session.request(Request::RunExtension {
                index,
                arguments: Vec::new(),
            });
        };
        run(&mut session, client);
        let frame = session.frame();
        assert!(frame.request_failed && frame.extension_run.is_none());
        assert!(
            frame.status.contains("provides base64 1"),
            "{}",
            frame.status
        );
        session.register_extension(include_bytes!(
            "../../../examples/plugins/base64-decoder/base64-decoder.hxe"
        ));
        assert_eq!(session.frame().extension_commands[0].unavailable, None);
        run(&mut session, client + 1);
        assert!(session.frame().status.contains("only works for other"));
        run(&mut session, client);
        finish_extension(&mut session);
        let results = session.frame().extension_results.unwrap();
        assert_eq!(results.rows[0].label, "http://example.com/");
    }

    #[test]
    fn browser_keeps_what_a_stopped_analysis_showed() {
        // Step a fresh run of the example until it has shown some parts.
        let running = || {
            let mut session = Session::new(MemorySource::new(vec![b'A'; 0x18_0000]));
            session.register_extension(include_bytes!(
                "../../../examples/plugins/entropy-map/entropy-map.hxe"
            ));
            let index = session.frame().extensions.len() - 1;
            session.request(Request::RunExtension {
                index,
                arguments: Vec::new(),
            });
            let ticket = session.frame().extension_run.unwrap().ticket;
            let mut earlier = None;
            while earlier.is_none_or(|earlier| earlier < 2) {
                assert!(session.extension_running(ticket));
                session.request(Request::ExtensionStep {
                    ticket,
                    elapsed_ms: 0,
                });
                if let Some(results) = session.frame().extension_results {
                    assert!(results.live && earlier <= Some(results.earlier));
                    earlier = Some(results.earlier);
                }
            }
            (session, ticket)
        };

        let (mut session, ticket) = running();
        // Even earlier ownership cannot activate cleanup over a live report.
        let prior = hiewbie_core::ExtensionMark {
            range: hiewbie_core::formats::FileRange {
                offset: FileOffset::new(0),
                len: 1,
            },
            label: "previous".into(),
            is_name: false,
            color: None,
        };
        let revision = session.editor.document().revision().unwrap();
        session
            .editor
            .set_extension_marks("entropy-map", revision.clone(), vec![prior.clone()])
            .unwrap();
        session
            .editor
            .toggle_extension_findings("entropy-map", revision, vec![prior])
            .unwrap();
        let live = session.frame().extension_results.unwrap();
        assert!(live.marked && live.kept);
        assert!(!live.mark_available && !live.keep_available);
        session.request(Request::ExtensionMark { ticket });
        session.request(Request::ExtensionKeep { ticket });
        // The run owns the session, so its rows do nothing yet.
        session.request(Request::ExtensionViewRow {
            ticket,
            index: 1,
            column: 0,
        });
        assert_eq!(session.frame().cursor, format!("{:016X}", 0));
        session.request(Request::ExtensionCancel);
        let frame = session.frame();
        assert!(frame.extension_run.is_none());
        let results = frame.extension_results.unwrap();
        assert!(!results.live && !results.interactive);
        assert!(results.marked && results.kept && results.mark_available && results.keep_available);
        assert_eq!(results.summary, "Not complete");
        assert!((2..128).contains(&results.view.len()));
        session.request(Request::ExtensionViewRow {
            ticket,
            index: 1,
            column: 0,
        });
        assert_eq!(session.frame().cursor, format!("{:016X}", 0x3000));
        assert!(!session.dirty());

        let (mut session, ticket) = running();
        session.request(Request::ExtensionStep {
            ticket,
            elapsed_ms: 600_000,
        });
        let frame = session.frame();
        assert!(frame.status.contains("600-second time limit"));
        assert_eq!(frame.extension_results.unwrap().summary, "Not complete");

        // A finished analysis replaces what it showed.
        let (mut session, ticket) = running();
        while session.extension_running(ticket) {
            session.request(Request::ExtensionStep {
                ticket,
                elapsed_ms: 0,
            });
        }
        let results = session.frame().extension_results.unwrap();
        assert!(!results.live);
        assert_eq!(results.view.len(), 128);
        assert!(results.summary.starts_with("0 of 128 parts"));
    }

    #[test]
    fn browser_shows_what_a_long_run_says() {
        let mut session = Session::new(MemorySource::new(vec![b'A'; 0x18_0000]));
        session.register_extension(include_bytes!(
            "../../../examples/plugins/entropy-map/entropy-map.hxe"
        ));
        let index = session.frame().extensions.len() - 1;
        session.request(Request::RunExtension {
            index,
            arguments: Vec::new(),
        });
        let ticket = session.frame().extension_run.unwrap().ticket;
        let mut said = vec![session.frame().status];
        while session.extension_running(ticket) {
            // The usual deadline has passed long ago.
            session.request(Request::ExtensionStep {
                ticket,
                elapsed_ms: 60_000,
            });
            let status = session.frame().status;
            if said.last() != Some(&status) {
                said.push(status);
            }
        }
        assert_eq!(
            said,
            [
                "Running Entropy map · Esc cancels",
                "Entropy map: 0 of 2 MiB · Esc cancels",
                "Entropy map: 1 of 2 MiB · Esc cancels",
                "",
            ]
        );
        let view = session.frame().extension_results.unwrap().view;
        assert_eq!(view.len(), 128);
        // The parts of a styled row add up to its text.
        let parts: Vec<_> = view[0]
            .segments
            .iter()
            .map(|segment| (segment.text.as_str(), segment.style))
            .collect();
        let dots = ".".repeat(32);
        assert_eq!(
            parts,
            [
                ("00000000 ", None),
                (dots.as_str(), Some("dim")),
                (" 0.00", None)
            ]
        );
        assert_eq!(view[0].text, format!("00000000 {dots} 0.00"));
    }

    #[test]
    fn browser_keeps_the_file_the_user_chose_for_an_extension() {
        let mut session = Session::new(MemorySource::new(b"\x90\x55\x8b\xec".to_vec()));
        session.register_extension(include_bytes!(
            "../../../examples/plugins/pattern-list/pattern-list.hxe"
        ));
        let frame = session.frame();
        let index = frame.extensions.len() - 1;
        assert_eq!(
            frame.extensions[index].arguments[0].file_limit,
            Some(1024 * 1024)
        );
        let run = |session: &mut Session<MemorySource>, name: &str| {
            session.request(Request::RunExtension {
                index,
                arguments: vec![name.to_owned()],
            });
        };
        // A name without its bytes starts nothing.
        for name in ["", "list.txt"] {
            run(&mut session, name);
            let frame = session.frame();
            assert!(frame.request_failed && frame.status.contains("Pattern file: choose a file"));
            assert!(frame.extension_run.is_none());
        }
        session.set_extension_file(index, 0, b"frame: 55 8B EC\n".to_vec());
        for _ in 0..2 {
            run(&mut session, "list.txt");
            finish_extension(&mut session);
            let results = session.frame().extension_results.unwrap();
            assert_eq!(results.summary, "1 matches of 1 patterns");
            assert_eq!(
                session.frame().extensions[index].arguments[0].text,
                "list.txt"
            );
        }
        session.set_extension_file(index, 1, b"".to_vec());
        assert!(session.frame().request_failed);
        session.set_extension_file(0, 0, b"".to_vec());
        assert!(session.frame().request_failed);
    }

    #[test]
    fn browser_lists_microcode_with_the_profile_that_the_user_chose() {
        const DEMO: &[u8] =
            include_bytes!("../../../plugins/microcode/profiles/demo-transfer.ucode.json");
        const INTEL: &[u8] =
            include_bytes!("../../../plugins/microcode/profiles/intel-8086.ucode.json");

        // A header of one byte, and the cursor on the first word.
        let mut session = Session::new(MemorySource::new(b"\xee\x78\x90\x16".to_vec()));
        session.register_extension(include_bytes!("../../../plugins/microcode/microcode.hxe"));
        session
            .editor
            .dispatch(Command::Goto(FileOffset::new(1)))
            .unwrap();
        let index = session.frame().extensions.len() - 1;
        for (name, profile, row) in [
            ("intel.json", INTEL, "0  78 90 16  SIGMA -> tmpB | CY 8"),
            ("demo.json", DEMO, "0  78  #UNK ; word 0x78"),
        ] {
            session.set_extension_file(index, 0, profile.to_vec());
            session.request(Request::RunExtension {
                index,
                arguments: vec![name.to_owned()],
            });
            finish_extension(&mut session);
            let results = session.frame().extension_results.unwrap();
            let view = results.view;
            assert_eq!(view[2].text, row);
            assert_eq!(session.editor.cursor(), FileOffset::new(1));
            assert!(!session.editor.document().is_dirty());
        }
    }

    #[test]
    fn browser_decodes_with_the_file_that_a_decoder_needs() {
        const INTEL: &[u8] =
            include_bytes!("../../../plugins/microcode/profiles/intel-8086.ucode.json");
        const CONFIGURE: &str = r#"{"action":"configure_decoder","decoder":"microcode.microcode"}"#;

        // A header of one byte, and the cursor on the first word.
        let mut session = Session::new(MemorySource::new(b"\xee\x78\x90\x16".to_vec()));
        session.request(Request::Inspect {
            visible: true,
            record_page: None,
        });
        request(&mut session, CONFIGURE);
        assert_eq!(
            session.frame().status,
            "The decoder does not ask for a file"
        );
        session.register_extension(include_bytes!("../../../plugins/microcode/microcode.hxe"));
        let index = session.frame().extensions.len() - 1;
        let file = |session: &mut Session<MemorySource>| {
            let mut architectures = session.frame().analysis.unwrap().architectures;
            architectures.remove(0).file.unwrap()
        };
        let needed = file(&mut session);
        assert_eq!(needed.label, "Microcode profile");
        assert_eq!((needed.extension, needed.argument), (index, 0));
        assert_eq!((needed.limit, needed.title), (60 * 1024, None));

        session
            .editor
            .dispatch(Command::Goto(FileOffset::new(1)))
            .unwrap();
        let text = |session: &mut Session<MemorySource>| {
            let lines = session.frame().lines;
            let row = |line: &Vec<_>| {
                line.iter()
                    .map(|cell: &super::Cell| &cell.text[..])
                    .collect()
            };
            lines.iter().map(row).collect::<Vec<String>>().join("\n")
        };
        // The decoder says what it needs, and refuses a file without an effect.
        request(
            &mut session,
            r#"{"action":"named","id":"analysis.set-architecture","arguments":{"mode":"microcode.microcode"}}"#,
        );
        request(&mut session, r#"{"action":"mode","mode":"decode"}"#);
        let rows = text(&mut session);
        assert!(
            rows.contains("microcode.microcode needs a file: Microcode profile"),
            "{rows}"
        );
        request(&mut session, CONFIGURE);
        assert_eq!(session.frame().status, "Choose a file for the decoder");
        session.set_extension_file(index, 0, b"{}".to_vec());
        request(&mut session, CONFIGURE);
        let refused = session.frame();
        assert!(refused.request_failed);
        assert!(
            refused.status.contains("it has no field \"schema\""),
            "{}",
            refused.status
        );
        assert_eq!(file(&mut session).title, None);

        session.set_extension_file(index, 0, INTEL.to_vec());
        request(&mut session, CONFIGURE);
        let frame = session.frame();
        assert!(!frame.request_failed, "{}", frame.status);
        assert!(text(&mut session).contains("SIGMA -> tmpB | CY 8"));
        assert_eq!(file(&mut session).title.as_deref(), Some("Intel 8086"));
        assert!(!session.editor.document().is_dirty());
    }

    #[test]
    fn browser_gives_the_names_to_a_module_that_reads_them() {
        use hiewbie_core::annotations::{AnnotationDomain, AnnotationText, TextAnnotation};

        let mut session = Session::new(MemorySource::new(vec![0; 32]));
        session.register_extension(include_bytes!(
            "../../../examples/plugins/names-to-header/names-to-header.hxe"
        ));
        let frame = session.frame();
        assert!(!frame.request_failed, "{}", frame.status);
        let index = frame.extensions.len() - 1;
        let description = &frame.extensions[index].description;
        assert!(description.ends_with("· reads names, has output"));
        for command in [
            Command::SetMode(ViewMode::Hex),
            Command::Goto(FileOffset::new(8)),
            Command::SetAnnotationText {
                kind: TextAnnotation::Name,
                domain: AnnotationDomain::File,
                text: AnnotationText::new("lookup table").unwrap(),
                id: None,
            },
        ] {
            session.editor.dispatch(command).unwrap();
        }
        session.request(Request::RunExtension {
            index,
            arguments: Vec::new(),
        });
        let ticket = finish_extension(&mut session);
        let results = session.frame().extension_results.unwrap();
        assert_eq!(results.summary, "1 name as a C header");
        let text = std::str::from_utf8(session.extension_output(ticket).unwrap()).unwrap();
        assert!(text.ends_with("#define lookup_table 0x8 /* file offset */\n"));
    }

    #[test]
    fn browser_goto_reads_a_missing_number_as_zero() {
        let mut session = Session::new(MemorySource::new(vec![0; 0x200]));
        for (input, target) in [
            ("20", 0x20),
            ("-", 0x20),
            ("+", 0x20),
            (" ", 0),
            ("20", 0x20),
            ("", 0),
        ] {
            let input = serde_json::json!({"action": "goto", "input": input}).to_string();
            request(&mut session, &input);
            assert!(!session.frame().request_failed, "{input}");
            assert_eq!(session.editor.cursor().get(), target, "{input}");
        }
    }

    #[test]
    fn browser_tells_a_module_about_the_sections_and_the_file_name() {
        // An x86-64 ELF file that maps its 128 bytes at 0x400000.
        let mut elf = vec![0; 128];
        elf[..7].copy_from_slice(b"\x7fELF\x02\x01\x01");
        for (at, byte) in [
            (16, 2),
            (18, 62),
            (20, 1),
            (32, 64),
            (52, 64),
            (54, 56),
            (56, 1),
            (64, 1),
            (68, 5),
            (82, 0x40),
            (96, 128),
            (104, 128),
        ] {
            elf[at] = byte;
        }
        let mut session = Session::new(MemorySource::new(elf));
        session.request(Request::FileName {
            name: "tool.elf".into(),
        });
        session.register_extension(include_bytes!(
            "../../../examples/plugins/section-entropy/section-entropy.hxe"
        ));
        let frame = session.frame();
        assert!(!frame.request_failed, "{}", frame.status);
        let index = frame.extensions.len() - 1;
        let description = &frame.extensions[index].description;
        assert!(description.ends_with("· reads sections, can take minutes"));
        session.request(Request::RunExtension {
            index,
            arguments: Vec::new(),
        });
        finish_extension(&mut session);
        let results = session.frame().extension_results.unwrap();
        assert_eq!(
            results.summary,
            "0 of 1 mapped parts have more than 7.50 bits per byte in tool.elf"
        );
        assert!(results.view[0].text.starts_with("LOAD[0]"));

        // With the mapped range a module can name places by their address.
        session.request(Request::ExtensionResultsClose);
        session.register_extension(include_bytes!(
            "../../../examples/plugins/nm-names/nm-names.hxe"
        ));
        let index = session.frame().extensions.len() - 1;
        session.set_extension_file(index, 0, b"400010 T run_once\n400040 D table\n".to_vec());
        session.request(Request::RunExtension {
            index,
            arguments: vec!["symbols.txt".into()],
        });
        let ticket = finish_extension(&mut session);
        let frame = session.frame();
        let results = frame.extension_results.unwrap();
        assert_eq!(results.summary, "2 names", "{}", frame.status);
        assert_eq!(results.rows[1].label, "table \u{b7} name");
        session.request(Request::ExtensionKeep { ticket });
        assert_eq!(session.frame().status, "Added 2 names");
        let kept = &session.editor.annotations().entries()[0];
        assert_eq!(
            kept.value,
            hiewbie_core::annotations::AnnotationValue::Name("run_once".into())
        );
        assert_eq!(kept.owner.as_deref(), Some("nm-names"));
    }

    #[test]
    fn browser_passes_private_data_to_the_page_and_back() {
        let (mut session, ticket) = session_with_open_view();
        let frame = session.frame();
        let index = frame
            .extensions
            .iter()
            .position(|entry| entry.storage.as_deref() == Some("mz-header"))
            .unwrap();
        assert!(frame.extension_data.is_none());
        let first_row = |session: &mut Session<MemorySource>| {
            session.frame().extension_results.unwrap().view[0]
                .text
                .clone()
        };
        let fold = |session: &mut Session<MemorySource>, ticket| {
            session.request(Request::ExtensionViewEvent {
                ticket,
                index: 0,
                column: 0,
                key: " ".into(),
            });
        };

        // A canceled event leaves the data alone.
        fold(&mut session, ticket);
        session.request(Request::ExtensionCancel);
        assert!(session.frame().extension_data.is_none());

        session.request(Request::RunExtension {
            index,
            arguments: Vec::new(),
        });
        let ticket = finish_extension(&mut session);
        fold(&mut session, ticket);
        let running = session.frame().extension_run.unwrap().ticket;
        while session.extension_running(running) {
            session.request(Request::ExtensionStep {
                ticket: running,
                elapsed_ms: 0,
            });
        }
        // The page gets the data in one frame.
        let data = session.frame().extension_data.unwrap();
        assert_eq!(
            (data.id.as_str(), data.data.as_str()),
            ("mz-header", "0101")
        );
        assert!(session.frame().extension_data.is_none());

        // Another document starts with what the page stored.
        let (mut second, _) = session_with_open_view();
        assert_eq!(first_row(&mut second), "- DOS header");
        second.request(Request::ExtensionData {
            id: data.id,
            data: data.data,
        });
        assert!(!second.frame().request_failed);
        second.request(Request::RunExtension {
            index,
            arguments: Vec::new(),
        });
        finish_extension(&mut second);
        assert_eq!(first_row(&mut second), "+ DOS header");
        assert!(second.frame().extension_data.is_none());

        second.request(Request::ExtensionForget { index });
        let frame = second.frame();
        assert_eq!(
            frame.status,
            "Removed the private data of MZ and PE headers"
        );
        assert_eq!(frame.extension_data.unwrap().data, "");
        second.request(Request::RunExtension {
            index,
            arguments: Vec::new(),
        });
        finish_extension(&mut second);
        assert_eq!(first_row(&mut second), "- DOS header");

        // Damaged or oversized data, and an extension that keeps none.
        for (id, data) in [
            ("mz-header", "0"),
            ("mz-header", "+1"),
            ("mz-header", &"00".repeat(64 * 1024 + 1)),
            ("int3-runs", "01"),
        ] {
            second.request(Request::ExtensionData {
                id: id.into(),
                data: data.into(),
            });
            assert!(second.frame().request_failed);
        }
    }

    /// Step the running analysis or view event to its end.
    fn finish_extension(session: &mut Session<MemorySource>) -> u32 {
        let ticket = session.frame().extension_run.unwrap().ticket;
        while session.extension_running(ticket) {
            session.request(Request::ExtensionStep {
                ticket,
                elapsed_ms: 0,
            });
        }
        ticket
    }

    #[test]
    fn browser_passes_keys_to_an_interactive_view() {
        let (mut session, first) = session_with_open_view();
        let results = session.frame().extension_results.unwrap();
        assert!(results.interactive);
        let rows = results.view.len();

        // Space folds the first section. The rows arrive under a new ticket.
        session.request(Request::ExtensionViewEvent {
            ticket: first,
            index: 0,
            column: 0,
            key: " ".into(),
        });
        let second = finish_extension(&mut session);
        assert_ne!(first, second);
        let frame = session.frame();
        assert!(!frame.request_failed, "{}", frame.status);
        let results = frame.extension_results.unwrap();
        assert_eq!(results.ticket, second);
        assert!(results.interactive);
        assert_eq!(results.view[0].text, "+ DOS header");
        assert_eq!(results.view[1].text, "");
        assert_eq!(results.view[2].text, "- PE file header");
        assert!(results.view.len() < rows);

        // Old tickets, missing rows and unsupported keys never reach the guest.
        for (ticket, index, key) in [
            (first, 0, " "),
            (second, 99, " "),
            (second, 0, "é"),
            (second, 0, "ArrowDown"),
            (second, 0, ""),
        ] {
            session.request(Request::ExtensionViewEvent {
                ticket,
                index,
                column: 0,
                key: key.into(),
            });
            let frame = session.frame();
            assert!(frame.request_failed, "{ticket} {index} {key:?}");
            assert!(frame.extension_run.is_none());
            assert!(frame.extension_results.unwrap().interactive);
        }

        // Enter unfolds it again, and the rows still go to their bytes.
        session.request(Request::ExtensionViewEvent {
            ticket: second,
            index: 0,
            column: 0,
            key: "Enter".into(),
        });
        let third = finish_extension(&mut session);
        let results = session.frame().extension_results.unwrap();
        assert_eq!(results.view.len(), rows);
        let signature = results
            .view
            .iter()
            .position(|row| row.text.starts_with("Signature"))
            .unwrap();
        session.request(Request::ExtensionViewRow {
            ticket: third,
            index: signature,
            column: 0,
        });
        assert_eq!(session.editor.cursor().get(), 0x80);
        assert!(!session.dirty());
    }

    #[test]
    fn browser_fits_a_map_into_the_page_and_opens_its_parts() {
        let mut bytes = vec![0; 0x1000];
        bytes.extend([0xff; 0x1000]);
        let mut session = Session::new(MemorySource::new(bytes));
        session.register_extension(include_bytes!(
            "../../../examples/plugins/byte-map/byte-map.hxe"
        ));
        let index = session.frame().extensions.len() - 1;
        let start = |session: &mut Session<MemorySource>| {
            session.request(Request::RunExtension {
                index,
                arguments: Vec::new(),
            });
            finish_extension(session)
        };
        let rows = |session: &mut Session<MemorySource>| {
            let results = session.frame().extension_results.unwrap();
            assert!(results.sized && results.interactive);
            let texts = results.view.iter().map(|row| row.text.clone());
            (texts.collect::<Vec<_>>(), results.view)
        };
        let resize = |session: &mut Session<MemorySource>, ticket, columns, rows| {
            session.request(Request::ExtensionViewSize {
                ticket,
                index: 1,
                column: 2,
                columns,
                rows,
            });
            let frame = session.frame();
            assert!(!frame.request_failed, "{}", frame.status);
            frame.extension_run.is_some()
        };
        let ticket = start(&mut session);
        // Six bytes in each character of the 80 x 20 that a run starts with.
        assert_eq!(rows(&mut session).0.len(), 18);

        // The module draws the map again, and the same size changes nothing.
        assert!(resize(&mut session, ticket, 16, 4));
        let ticket = finish_extension(&mut session);
        let (texts, view) = rows(&mut session);
        let (zeros, ones) = (".".repeat(16), "f".repeat(16));
        assert_eq!(texts, [&*zeros, &*zeros, &*ones, &*ones]);
        assert_eq!(view[1].parts[2], (2, 1, "00000900".into()));
        assert!(!resize(&mut session, ticket, 16, 4));

        // A quarter of the map, around the selected part.
        session.request(Request::ExtensionViewEvent {
            ticket,
            index: 2,
            column: 0,
            key: "+".into(),
        });
        let ticket = finish_extension(&mut session);
        assert_eq!(rows(&mut session).0, texts);
        assert_eq!(rows(&mut session).1[0].parts[0].2, "00000C00");
        session.request(Request::ExtensionViewRow {
            ticket,
            index: 2,
            column: 3,
        });
        assert_eq!(session.editor.cursor().get(), 0x1060);
        session.request(Request::PointerReturn);
        assert_eq!(session.editor.cursor().get(), 0);

        // The next run starts with the size of the page. A size for closed
        // results is kept and runs nothing.
        assert!(!resize(&mut session, ticket, 8, 2));
        start(&mut session);
        assert_eq!(rows(&mut session).0, [&zeros[..8], &ones[..8]]);
    }

    #[test]
    fn browser_keeps_a_resident_map_open_while_the_editor_moves() {
        let mut bytes = vec![0; 0x1000];
        bytes.extend([0xff; 0x1000]);
        let mut session = Session::new(MemorySource::new(bytes));
        session.request(Request::Resize {
            columns: 240,
            rows: 23,
        });
        session.request(Request::ToggleInspector);
        assert!(session.frame().inspector.is_some());
        session.register_extension(include_bytes!(
            "../../../examples/plugins/byte-map/byte-map.hxe"
        ));

        session.request(Request::RunExtensionCommand {
            id: "extension.byte-map.open".into(),
            arguments: Vec::new(),
        });
        finish_extension(&mut session);
        let view = session.frame().extension_resident.unwrap();
        assert_eq!(view.id, "extension-view.byte-map.map");
        assert!(session.frame().inspector.is_none());
        assert_eq!(view.kind, "map");
        assert!(view.focused);
        assert_eq!(view.view.len(), 18);
        assert!(session.frame().extension_results.is_none());

        // Returning to the editor redraws the subscribed view but does not
        // close it. Ordinary navigation remains available beside the view.
        session.request(Request::ExtensionResidentFocus { focused: false });
        finish_extension(&mut session);
        session.request(Request::Goto {
            input: "1800".into(),
        });
        let running = session.frame().extension_run.unwrap().ticket;
        finish_extension(&mut session);
        assert_eq!(session.editor.cursor().get(), 0x1800);
        let view = session.frame().extension_resident.unwrap();
        assert!(!view.focused);
        assert_eq!(view.id, "extension-view.byte-map.map");
        assert!(running > 0);

        // The resident region owns its geometry and selection. Its action
        // redraws in place; opening a part navigates without closing it.
        session.request(Request::ExtensionResidentSize {
            columns: 16,
            rows: 4,
        });
        finish_extension(&mut session);
        assert_eq!(session.frame().extension_resident.unwrap().view.len(), 4);
        session.request(Request::ExtensionResidentSelect { row: 2, column: 3 });
        finish_extension(&mut session);
        let view = session.frame().extension_resident.unwrap();
        assert_eq!((view.selected, view.column), (2, 3));
        assert!(view.focused);
        session.request(Request::ExtensionResidentAction {
            row: 2,
            column: 3,
            key: "+".into(),
        });
        finish_extension(&mut session);
        let before = session.editor.cursor().get();
        session.request(Request::ExtensionResidentOpen { row: 2, column: 3 });
        let frame = session.frame();
        assert!(!frame.request_failed, "{}", frame.status);
        assert_ne!(session.editor.cursor().get(), before);
        assert!(frame.extension_resident.is_some());
        assert!(!frame.extension_resident.unwrap().focused);

        session.request(Request::ExtensionResidentClose);
        let frame = session.frame();
        assert!(frame.inspector.is_some());
        assert!(
            frame.extension_resident.is_none(),
            "{} run={} resident={}",
            frame.status,
            frame.extension_run.is_some(),
            frame.extension_resident.is_some()
        );
    }

    #[test]
    fn browser_resizes_the_resident_entropy_map() {
        let mut session = Session::new(MemorySource::new(vec![0; 8 * 1024]));
        session.register_extension(include_bytes!(
            "../../../examples/plugins/entropy-map/entropy-map.hxe"
        ));
        let registered = session.frame();
        assert!(
            !registered.request_failed,
            "entropy-map registration: {}",
            registered.status
        );
        assert!(
            registered
                .extension_commands
                .iter()
                .any(|command| command.id == "extension.entropy-map.open"),
            "entropy-map commands: {:?}",
            registered
                .extension_commands
                .iter()
                .map(|command| &command.id)
                .collect::<Vec<_>>()
        );

        session.request(Request::RunExtensionCommand {
            id: "extension.entropy-map.open".into(),
            arguments: Vec::new(),
        });
        let starting = session.frame();
        assert!(
            starting.extension_run.is_some(),
            "{} request_failed={}",
            starting.status,
            starting.request_failed
        );
        finish_extension(&mut session);
        let opened = session.frame().extension_resident.unwrap();
        assert_eq!(opened.id, "extension-view.entropy-map.map");
        assert_eq!(opened.kind, "map");
        assert!(
            opened.summary.contains("bits per byte"),
            "{}",
            opened.summary
        );
        assert!(opened.view.len() > 4);
        assert_eq!(
            session.resident_context_views().0.unwrap().rows,
            ViewSize::default().rows
        );

        session.request(Request::ExtensionResidentSize {
            columns: 32,
            rows: 4,
        });
        assert_eq!(
            session.extension_view,
            ViewSize {
                columns: 32,
                rows: 4
            }
        );
        assert_eq!(
            session.resident_context_views().1.unwrap(),
            ViewSize {
                columns: 32,
                rows: 4
            }
        );
        finish_extension(&mut session);
        assert!(
            !session.request_failed,
            "entropy-map resize: {}",
            session.status
        );
        assert_eq!(
            session.resident_context_views().0.unwrap(),
            ViewSize {
                columns: 32,
                rows: 4
            },
            "{}",
            session.status
        );
        let resized = session.frame().extension_resident.unwrap();
        assert_eq!(resized.view.len(), 4);
        assert!(resized.focused);
    }

    #[test]
    fn browser_same_bytes_tracks_the_cursor_until_closed() {
        let mut bytes = vec![1, 2, 3, 4];
        bytes.extend([0xaa; 12]);
        bytes.extend([1, 2, 3, 4]);
        bytes.extend([0xbb; 12]);
        bytes.extend([1, 2, 3, 4]);
        bytes.extend([9, 8, 7, 6]);
        let unique = bytes.len() - 4;
        let mut session = Session::new(MemorySource::new(bytes));
        session.register_extension(include_bytes!(
            "../../../examples/plugins/same-bytes/same-bytes.hxe"
        ));
        let registered = session.frame();
        assert!(
            !registered.request_failed,
            "same-bytes registration: {}",
            registered.status
        );

        session.request(Request::RunExtensionCommand {
            id: "extension.same-bytes.open".into(),
            arguments: Vec::new(),
        });
        finish_extension(&mut session);
        let matches = session.frame().extension_resident.unwrap();
        assert_eq!(matches.id, "extension-view.same-bytes.matches");
        assert_eq!(matches.view.len(), 2);
        assert!(matches.summary.contains("2 copies"), "{}", matches.summary);

        session.request(Request::ExtensionResidentFocus { focused: false });
        assert!(session.frame().extension_run.is_none());
        session.request(Request::Goto {
            input: format!("{unique:X}"),
        });
        finish_extension(&mut session);
        let no_matches = session.frame().extension_resident.unwrap();
        assert!(no_matches.view.is_empty());
        assert!(
            no_matches.summary.contains("0 copies"),
            "{}",
            no_matches.summary
        );

        session.request(Request::ExtensionResidentClose);
        assert!(session.frame().extension_resident.is_none());
    }

    #[test]
    fn browser_selects_the_parsed_field_at_the_cursor() {
        let parcel = include_bytes!("../../../plugins/ksy/tests/parcel.bin");
        let mut session = Session::new(MemorySource::new(parcel.to_vec()));
        session.register_extension(include_bytes!("../../../plugins/ksy/ksy.hxe"));
        let index = session.frame().extensions.len() - 1;
        let description = include_bytes!("../../../plugins/ksy/tests/parcel.ksy");
        session.set_extension_file(index, 0, description.to_vec());
        session.request(Request::Goto { input: "17".into() });
        session.request(Request::RunExtensionCommand {
            id: "extension.ksy.open".into(),
            arguments: vec!["parcel.ksy".into(), "File start".into()],
        });
        finish_extension(&mut session);
        let selected = |session: &mut Session<MemorySource>| {
            let view = session.frame().extension_resident.unwrap();
            let row = &view.view[view.selected];
            (row.offset.clone().unwrap(), row.text.trim().to_owned())
        };
        let field = |offset: &str, text: &str| (offset.to_owned(), text.to_owned());
        assert_eq!(selected(&mut session), field("00000017", "len = 4"));

        session.request(Request::ExtensionResidentFocus { focused: false });
        session.request(Request::Goto { input: "9".into() });
        finish_extension(&mut session);
        let number = field("00000008", "number = 4660 (0x1234)");
        assert_eq!(selected(&mut session), number);
    }

    #[test]
    fn browser_stops_the_keys_after_a_canceled_or_late_view_event() {
        for (request, message) in [
            (
                Request::ExtensionCancel,
                "Canceled; the view no longer takes keys",
            ),
            (
                Request::ExtensionStep {
                    ticket: 2,
                    elapsed_ms: 10_000,
                },
                "10-second time limit; the view no longer takes keys",
            ),
        ] {
            let (mut session, ticket) = session_with_open_view();
            assert_eq!(ticket, 1);
            let rows = session.frame().extension_results.unwrap().view.len();
            session.request(Request::ExtensionViewEvent {
                ticket,
                index: 0,
                column: 0,
                key: " ".into(),
            });
            session.request(request);
            let frame = session.frame();
            assert!(frame.status.contains(message), "{}", frame.status);
            assert!(frame.extension_run.is_none());
            // The last rows stay and still go to their bytes.
            let results = frame.extension_results.unwrap();
            assert!(!results.interactive);
            assert_eq!(results.view.len(), rows);
            session.request(Request::ExtensionViewEvent {
                ticket,
                index: 0,
                column: 0,
                key: " ".into(),
            });
            assert!(session.frame().request_failed);
            session.request(Request::ExtensionViewRow {
                ticket,
                index: 2,
                column: 0,
            });
            let frame = session.frame();
            assert!(!frame.request_failed, "{}", frame.status);
            assert_eq!(session.editor.cursor().get(), 2);
            assert!(!session.dirty());
        }
    }

    #[test]
    fn browser_fatbin_member_keeps_offsets_local_and_returns_with_a_fresh_ticket() {
        for (host, id, label, mode, plugin, command, at) in [
            (
                &include_bytes!("../../../tests/fixtures/gpu/cuda-host.elf")[..],
                "ID CB0 ",
                "CF0+45A  Logical RO",
                ViewMode::Hex,
                &include_bytes!("../../../plugins/cubin/cubin.hxe")[..],
                "extension.cubin.browse",
                0x980,
            ),
            (
                &include_bytes!("../../../tests/fixtures/gpu/nv-none.fatbin")[..],
                "ID 10 ",
                "60+2B6  Slice RO",
                ViewMode::Text,
                &include_bytes!("../../../plugins/ptx/ptx.hxe")[..],
                "extension.ptx.browse",
                216,
            ),
        ] {
            let mut session = Session::new(MemorySource::new(host.to_vec()));
            session.register_extension(include_bytes!("../../../plugins/fatbin/fatbin.hxe"));
            session.register_extension(plugin);
            session.dispatch(Command::SetMode(ViewMode::Hex)).unwrap();
            session
                .dispatch(Command::GotoFileTarget(FileOffset::new(0x23)))
                .unwrap();
            session.request(Request::RunExtensionCommand {
                id: "extension.fatbin.browse".into(),
                arguments: vec![],
            });
            let ticket = finish_extension(&mut session);
            let list = session.frame().extension_results.unwrap();
            let index = list
                .view
                .iter()
                .position(|row| row.text.starts_with(id))
                .unwrap();
            session.request(Request::ExtensionViewEvent {
                ticket,
                index,
                column: 0,
                key: "o".into(),
            });
            let previous = finish_extension(&mut session);
            session.request(Request::ExtensionViewRow {
                ticket: previous,
                index,
                column: 0,
            });
            assert_eq!(session.frame().member.as_deref(), Some(label));
            assert_eq!(session.editor.mode(), mode);
            assert!(session.dispatch(Command::BeginEdit).is_err());
            assert!(session.editor.is_read_only());
            session.request(Request::RunExtensionCommand {
                id: command.into(),
                arguments: vec![],
            });
            let ticket = finish_extension(&mut session);
            let rows = session.frame().extension_results.unwrap().view;
            let fill = rows
                .iter()
                .position(|row| row.text.contains("  fill"))
                .unwrap();
            session.request(Request::ExtensionViewRow {
                ticket,
                index: fill,
                column: 0,
            });
            assert_eq!(session.editor.cursor().get(), at);
            session.request(Request::PointerReturn);
            assert!(session.in_member());
            assert_eq!(session.editor.cursor().get(), 0);
            session.request(Request::PointerReturn);
            assert!(!session.in_member());
            let returned = session.frame().extension_results.unwrap();
            assert_eq!(returned.selected, Some(index));
            assert_ne!(returned.ticket, previous);
            assert!(session.open_extension_view_row(previous, index, 0).is_err());
            assert_eq!(session.editor.cursor().get(), 0x23);
            assert_eq!(session.editor.mode(), ViewMode::Hex);
            session.request(Request::PointerReturn);
            assert_eq!(session.editor.cursor().get(), 0);
            assert_eq!(session.editor.document().source().as_slice(), host);
        }
    }

    #[test]
    fn browser_fatbin_navigation_keeps_stored_and_logical_bytes_separate() {
        let host = include_bytes!("../../../tests/fixtures/gpu/cuda-host.elf");
        let plain = include_bytes!("../../../tests/fixtures/gpu/nv-none.fatbin");
        let mut session = Session::new(MemorySource::new(host.to_vec()));
        session.register_extension(include_bytes!("../../../plugins/fatbin/fatbin.hxe"));
        session.request(Request::RunExtensionCommand {
            id: "extension.fatbin.browse".into(),
            arguments: vec![],
        });
        let ticket = finish_extension(&mut session);
        let results = session.frame().extension_results.unwrap();
        let index = results
            .view
            .iter()
            .position(|row| row.text.starts_with("ID CB0 "))
            .unwrap();
        assert_eq!(results.view[index].offset.as_deref(), Some("00000CF0"));
        assert!(results.output.is_none());
        session.request(Request::ExtensionViewEvent {
            ticket,
            index,
            column: 0,
            key: "x".into(),
        });
        let ticket = finish_extension(&mut session);
        assert_eq!(
            session.extension_output(ticket).unwrap(),
            &plain[0x358..0x358 + 5392]
        );
        session.request(Request::ExtensionViewRow {
            ticket,
            index,
            column: 0,
        });
        assert_eq!(session.editor.cursor().get(), 0xcf0);
        assert_eq!(session.editor.mode(), ViewMode::Hex);
        session.request(Request::PointerReturn);
        assert_eq!(session.editor.cursor().get(), 0);
        assert_eq!(session.editor.document().source().as_slice(), host);
        assert!(!session.dirty());
    }

    #[test]
    fn browser_cubin_navigation_returns_from_each_kind_of_record() {
        let bytes = include_bytes!("../../../tests/fixtures/gpu/sample.cubin");
        let mut session = Session::new(MemorySource::new(bytes.to_vec()));
        session
            .editor
            .dispatch(Command::SetMode(ViewMode::Hex))
            .unwrap();
        session.register_extension(include_bytes!("../../../plugins/cubin/cubin.hxe"));
        let index = session
            .frame()
            .extensions
            .iter()
            .position(|e| e.name == "NVIDIA CUBIN")
            .unwrap();
        for (label, at) in [
            ("Kernel  fill", 0xd00),
            ("Symbol 20", 0x5b8),
            (".nv.info.fill  96", 0x8e0),
            (".nv.constant0.fill", 0x1098),
            (".rela.text.fill[0]", 0x970),
        ] {
            session.request(Request::RunExtension {
                index,
                arguments: vec![],
            });
            let ticket = finish_extension(&mut session);
            let results = session.frame().extension_results.unwrap();
            let row = results
                .view
                .iter()
                .position(|r| r.text.contains(label))
                .unwrap();
            assert_eq!(
                results.view[row].offset.as_deref(),
                Some(format!("{at:08X}").as_str())
            );
            session.request(Request::ExtensionViewRow {
                ticket,
                index: row,
                column: 0,
            });
            assert_eq!(session.editor.cursor().get(), at);
            assert_eq!(session.editor.mode(), ViewMode::Hex);
            session.request(Request::PointerReturn);
            assert_eq!(session.editor.cursor().get(), 0);
            assert!(!session.dirty());
        }
    }

    #[test]
    fn browser_ptx_navigation_resolves_both_local_labels_and_returns() {
        let source = include_str!("../../../tests/fixtures/gpu/source.ptx").replace('\n', "\r\n");
        for (mode, branch, at) in [
            (ViewMode::Hex, "bra -> done", source.find("done:").unwrap()),
            (
                ViewMode::Text,
                "bra.uni -> done",
                source.rfind("done:").unwrap(),
            ),
        ] {
            let mut session = Session::new(MemorySource::new(source.as_bytes().to_vec()));
            session.editor.dispatch(Command::SetMode(mode)).unwrap();
            session.register_extension(include_bytes!("../../../plugins/ptx/ptx.hxe"));
            let index = session
                .frame()
                .extensions
                .iter()
                .position(|e| e.name == "NVIDIA PTX")
                .unwrap();
            session.request(Request::RunExtension {
                index,
                arguments: vec![],
            });
            let ticket = finish_extension(&mut session);
            let results = session.frame().extension_results.unwrap();
            let index = results
                .view
                .iter()
                .position(|r| r.text.ends_with(branch))
                .unwrap();
            assert_eq!(
                results.view[index].offset.as_deref(),
                Some(format!("{at:08X}").as_str())
            );
            assert!(!results.view.iter().any(|r| r.text.contains("phantom")));
            session.request(Request::ExtensionViewRow {
                ticket,
                index,
                column: 0,
            });
            assert_eq!(session.editor.cursor().get(), at as u64);
            assert_eq!(session.editor.mode(), mode);
            session.request(Request::PointerReturn);
            assert_eq!(session.editor.cursor().get(), 0);
            assert!(!session.dirty());
        }
    }

    #[test]
    fn browser_serves_document_reads_between_steps() {
        // One empty entry named "a" in front of 200 KiB of archive comment
        // would not fit a window, so put the bytes before the archive.
        let prefix = 200 * 1024;
        let mut bytes = vec![0; prefix];
        bytes.extend(b"PK\x03\x04");
        bytes.resize(prefix + 30, 0);
        let directory = bytes.len();
        bytes.extend(b"PK\x01\x02");
        bytes.resize(directory + 28, 0);
        bytes.extend([1, 0]);
        bytes.resize(directory + 46, 0);
        bytes.push(b'a');
        let end = bytes.len();
        bytes.extend(b"PK\x05\x06\0\0\0\0\x01\0\x01\0");
        bytes.extend(((end - directory) as u32).to_le_bytes());
        bytes.extend(30_u32.to_le_bytes());
        bytes.extend([0, 0]);
        let mut session = Session::new(MemorySource::new(bytes));
        session.register_extension(include_bytes!(
            "../../../examples/plugins/zip-entries/zip-entries.hxe"
        ));
        let frame = session.frame();
        assert!(!frame.request_failed, "{}", frame.status);
        let index = frame
            .extensions
            .iter()
            .position(|entry| entry.name == "ZIP entries")
            .unwrap();
        // The module needs no marked block.
        assert!(!frame.extensions[index].block);
        session.request(Request::RunExtension {
            index,
            arguments: Vec::new(),
        });
        let ticket = finish_extension(&mut session);
        let frame = session.frame();
        assert!(!frame.request_failed, "{}", frame.status);
        let results = frame.extension_results.unwrap();
        assert_eq!(results.summary, "1-1 of 1 entries");
        assert_eq!(results.view[0].offset.as_deref(), Some("00032000"));
        session.request(Request::ExtensionViewRow {
            ticket,
            index: 0,
            column: 0,
        });
        assert_eq!(session.editor.cursor().get(), prefix as u64);
        assert!(!session.dirty());
    }

    /// Step a run until it ends or waits, and return its frame.
    fn step_extension(session: &mut Session<MemorySource>) -> Frame {
        let ticket = session.frame().extension_run.unwrap().ticket;
        while session.extension_running(ticket) && !session.extension_waits(ticket) {
            session.request(Request::ExtensionStep {
                ticket,
                elapsed_ms: 0,
            });
        }
        session.frame()
    }

    #[test]
    fn browser_refuses_a_program_and_the_module_goes_on() {
        let mut session = Session::new(MemorySource::new(b"abc".to_vec()));
        session.register_extension(include_bytes!(
            "../../../examples/plugins/file-type/file-type.hxe"
        ));
        let index = session.frame().extensions.len() - 1;
        for program in ["file", "diec"] {
            request(
                &mut session,
                &format!(
                    r#"{{"action":"run_extension","index":{index},"arguments":["{program}"]}}"#
                ),
            );
            let frame = step_extension(&mut session);
            assert!(frame.extension_run.is_none());
            let results = frame.extension_results.unwrap();
            assert_eq!(results.summary, format!("{program} was not run"));
            let problem = format!("a browser cannot run {program}");
            assert_eq!(results.problem, Some(problem));
        }
    }

    #[test]
    fn browser_asks_before_the_worker_sends_a_request() {
        let mut session = Session::new(MemorySource::new(b"abc".to_vec()));
        session.register_extension(include_bytes!(
            "../../../examples/plugins/known-file/known-file.hxe"
        ));
        let index = session.frame().extensions.len() - 1;
        assert!(
            session.frame().extensions[index]
                .description
                .contains("sends requests")
        );
        let run = |session: &mut Session<MemorySource>, server: &str| {
            request(
                session,
                &format!(
                    r#"{{"action":"run_extension","index":{index},"arguments":["{server}"]}}"#
                ),
            );
            step_extension(session)
        };
        let decide = |session: &mut Session<MemorySource>, choice: &str| {
            let ticket = session.frame().extension_run.unwrap().ticket;
            request(
                session,
                &format!(r#"{{"action":"extension_request_decide","ticket":{ticket},{choice}}}"#),
            );
            step_extension(session)
        };
        let answer = |session: &mut Session<MemorySource>, outcome: &str| {
            let run = session.frame().extension_run.unwrap();
            let (ticket, number) = (run.ticket, run.request.unwrap().number);
            request(
                session,
                &format!(
                    r#"{{"action":"extension_request_answer","ticket":{ticket},"number":{number},"outcome":{outcome}}}"#
                ),
            );
            step_extension(session)
        };
        let public = "https://hashlookup.circl.lu";
        let local = "http://127.0.0.1:5000";

        let frame = run(&mut session, public);
        let asked = frame.extension_run.unwrap();
        assert_eq!(asked.state, "asking");
        let shown = asked.request.unwrap();
        assert_eq!(shown.method, Some("GET"));
        assert_eq!(shown.origin.as_deref(), Some(public));
        assert!(
            shown
                .url
                .unwrap()
                .starts_with("https://hashlookup.circl.lu/lookup/sha256/BA7816BF")
        );
        assert_eq!(shown.headers.len(), 1);
        assert_eq!(shown.body_length, 0);
        // Nothing else happens in this session, and no answer counts yet.
        request(&mut session, r#"{"action":"goto","input":"1"}"#);
        assert_eq!(session.editor.cursor(), FileOffset::new(0));
        session.add_extension_answer(asked.ticket, 0, b"early".to_vec());
        let frame = answer(&mut session, r#"{"status":200}"#);
        assert_eq!(frame.extension_run.unwrap().state, "asking");

        // A refusal counts for the rest of this run only.
        let frame = decide(&mut session, r#""allow":false"#);
        assert!(frame.extension_run.is_none());
        let results = frame.extension_results.unwrap();
        assert_eq!(results.summary, "The server was not asked");
        assert_eq!(
            results.problem.as_deref(),
            Some("requests to https://hashlookup.circl.lu are refused")
        );
        assert_eq!(
            run(&mut session, public).extension_run.unwrap().state,
            "asking"
        );

        let sending = decide(&mut session, r#""allow":true"#)
            .extension_run
            .unwrap();
        assert_eq!(sending.state, "sending");
        let number = sending.request.unwrap().number;
        assert_eq!(
            session.extension_request_body(sending.ticket),
            Some(&b""[..])
        );
        // An answer to another request changes nothing.
        request(
            &mut session,
            &format!(
                r#"{{"action":"extension_request_answer","ticket":{},"number":{},"outcome":"timeout"}}"#,
                sending.ticket,
                number + 1
            ),
        );
        assert_eq!(session.frame().extension_run.unwrap().state, "sending");
        let receiving = answer(&mut session, r#"{"status":200}"#)
            .extension_run
            .unwrap();
        assert_eq!(receiving.state, "receiving");
        assert_eq!(receiving.request.unwrap().number, number);
        for part in [
            &br#"{"FileName": "a"#[..],
            br#"bc.txt", "FileSize": "3"}"#,
            b"",
        ] {
            session.add_extension_answer(sending.ticket, number, part.to_vec());
            step_extension(&mut session);
        }
        let results = session.frame().extension_results.unwrap();
        assert_eq!(results.summary, "The server knows this file");
        assert_eq!(results.problem, None);
        assert_eq!(results.view[2].text, "Name       abc.txt");

        // A session decision is about one server.
        run(&mut session, public);
        let frame = decide(&mut session, r#""allow":true,"session":true"#);
        assert_eq!(frame.extension_run.unwrap().state, "sending");
        let frame = answer(&mut session, r#""redirect""#);
        let results = frame.extension_results.unwrap();
        assert_eq!(results.summary, "The server did not answer");
        let problem = results.problem.unwrap();
        assert!(problem.contains("does not say where"), "{problem}");
        assert_eq!(
            frame.extensions[index].decided.as_deref(),
            Some("sending requests")
        );
        let frame = run(&mut session, public);
        assert_eq!(frame.extension_run.unwrap().state, "sending");
        request(&mut session, r#"{"action":"extension_cancel"}"#);
        let frame = run(&mut session, local);
        assert_eq!(frame.extension_run.unwrap().state, "asking");

        // Only the page can store a decision.
        let save = r#""allow":false,"session":true,"save":true"#;
        let frame = decide(&mut session, save);
        assert!(frame.request_failed);
        assert!(
            frame.status.contains("cannot store decisions"),
            "{}",
            frame.status
        );
        assert_eq!(frame.extension_run.unwrap().state, "asking");
        request(
            &mut session,
            r#"{"action":"extension_decisions_restore","records":[]}"#,
        );
        let ticket = session.extension_ticket;
        let command =
            format!(r#"{{"action":"extension_request_decide","ticket":{ticket},{save}}}"#);
        request(&mut session, &command);
        let saved = session.frame().saved_extension_decisions.unwrap();
        assert!(step_extension(&mut session).extension_run.is_none());
        assert_eq!(saved.len(), 1);
        assert_eq!(saved[0].origin.as_deref(), Some(local));
        assert!(run(&mut session, local).extension_run.is_none());
        request(
            &mut session,
            &format!(r#"{{"action":"extension_forget","index":{index}}}"#),
        );
        let frame = session.frame();
        assert!(frame.status.contains("asks again before sending requests"));
        assert_eq!(frame.saved_extension_decisions, Some(Vec::new()));
        assert_eq!(
            run(&mut session, public).extension_run.unwrap().state,
            "asking"
        );
    }

    #[test]
    fn browser_offers_the_extension_that_names_the_format() {
        let reader = |bytes: &[u8], load: bool| {
            let mut session = Session::new(MemorySource::new(bytes.to_vec()));
            if load {
                session.register_extension(include_bytes!(
                    "../../../examples/plugins/zip-entries/zip-entries.hxe"
                ));
            }
            let frame = session.frame();
            frame.format_reader.map(|index| {
                let entry = &frame.extensions[index];
                assert!(entry.description.ends_with("· opens with F8"));
                entry.name.clone()
            })
        };
        let empty = b"PK\x05\x06\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0";
        assert_eq!(reader(empty, true).as_deref(), Some("ZIP entries"));
        assert_eq!(reader(empty, false), None);
        assert_eq!(reader(&empty[..3], true), None);
        assert_eq!(reader(&empty[1..], true), None);
    }

    #[test]
    fn browser_cancels_or_times_out_an_analysis_and_rejects_bad_artifacts() {
        let mut session = session_with_plugin();
        let index = analysis_index(&mut session);
        session.request(Request::RunExtension {
            index,
            arguments: Vec::new(),
        });
        let ticket = session.frame().extension_run.unwrap().ticket;
        session.request(Request::ExtensionCancel);
        let frame = session.frame();
        assert!(frame.extension_run.is_none());
        assert_eq!(
            frame.status,
            "Extension canceled; the document is unchanged"
        );
        session.request(Request::ExtensionStep {
            ticket,
            elapsed_ms: 0,
        });
        assert!(session.frame().request_failed);

        // The worker's clock drives the same ten-second deadline.
        session.request(Request::RunExtension {
            index,
            arguments: Vec::new(),
        });
        let ticket = session.frame().extension_run.unwrap().ticket;
        session.request(Request::ExtensionStep {
            ticket,
            elapsed_ms: 10_000,
        });
        let frame = session.frame();
        assert!(frame.extension_run.is_none());
        assert!(frame.request_failed);
        assert!(
            frame.status.contains("10-second time limit"),
            "{}",
            frame.status
        );
        assert!(!session.dirty());

        let before = session.frame().extensions.len();
        let mut other = Session::new(MemorySource::new(padding_sample()));
        other.register_extension(&PLUGIN_ARTIFACT[..PLUGIN_ARTIFACT.len() - 1]);
        let frame = other.frame();
        assert!(frame.request_failed);
        assert_eq!(frame.extensions.len(), before - 1);
        // A second copy of a registered extension is refused.
        session.register_extension(PLUGIN_ARTIFACT);
        assert!(session.frame().request_failed);
        assert_eq!(session.frame().extensions.len(), before);
        // Neither the metadata text nor the bare module is installable.
        let artifact = hiewbie_core::extensions::Artifact::parse(PLUGIN_ARTIFACT).unwrap();
        let module = artifact.module_bytes();
        for bytes in [artifact.manifest().as_bytes(), &module] {
            other.register_extension(bytes);
            let frame = other.frame();
            assert!(frame.request_failed, "{}", frame.status);
            assert_eq!(frame.extensions.len(), before - 1);
            assert!(other.extension_plugins.is_empty());
        }
        // There is no text-only registration path in the JSON protocol.
        assert!(
            serde_json::from_str::<Request>(
                r#"{"action":"register_extension","input":"hiewbie-extension 1"}"#,
            )
            .is_err()
        );
    }

    /// Cancellation, a late step for a retired run, and a timeout keep the
    /// marked block, the cursor, the mode and the bytes, and the next run
    /// completes.
    #[test]
    fn browser_failed_or_late_analysis_keeps_editor_state_and_a_later_run_succeeds() {
        let mut session = session_with_plugin();
        let index = analysis_index(&mut session);
        session.request(Request::Mode { mode: "hex".into() });
        session.request(Request::Goto { input: "8".into() });
        session.request(Request::MarkBlock);
        session.request(Request::Goto { input: "C".into() });
        session.request(Request::MarkBlock);
        session.request(Request::Goto { input: "30".into() });
        let state = |session: &mut Session<MemorySource>| {
            (
                session.editor.block_selection(),
                session.editor.cursor(),
                session.editor.mode(),
                browser_bytes(session),
                session.dirty(),
            )
        };
        let before = state(&mut session);
        assert!(before.0.is_some());

        session.request(Request::RunExtension {
            index,
            arguments: Vec::new(),
        });
        let canceled = session.frame().extension_run.unwrap().ticket;
        session.request(Request::ExtensionCancel);
        assert_eq!(state(&mut session), before);

        session.request(Request::RunExtension {
            index,
            arguments: Vec::new(),
        });
        let timed_out = session.frame().extension_run.unwrap().ticket;
        session.request(Request::ExtensionStep {
            ticket: timed_out,
            elapsed_ms: 10_000,
        });
        assert!(session.frame().request_failed);
        assert_eq!(state(&mut session), before);

        // Late steps for both retired runs are refused and change nothing.
        for ticket in [canceled, timed_out] {
            session.request(Request::ExtensionStep {
                ticket,
                elapsed_ms: 0,
            });
            let frame = session.frame();
            assert!(frame.request_failed);
            assert!(frame.extension_results.is_none());
            assert_eq!(state(&mut session), before);
        }

        session.request(Request::RunExtension {
            index,
            arguments: Vec::new(),
        });
        let frame = session.frame();
        assert!(!frame.request_failed, "{}", frame.status);
        let ticket = frame.extension_run.unwrap().ticket;
        while session.extension_running(ticket) {
            session.request(Request::ExtensionStep {
                ticket,
                elapsed_ms: 0,
            });
        }
        let frame = session.frame();
        assert!(!frame.request_failed, "{}", frame.status);
        let results = frame.extension_results.unwrap();
        assert_eq!(results.rows.len(), 1);
        assert_eq!(results.rows[0].offset, "00000038");
        assert_eq!(state(&mut session), before);
    }

    #[test]
    fn browser_file_set_search_is_bounded_deterministic_and_non_mutating() {
        let source = b"cat dog cat".to_vec();
        let mut session = Session::new(MemorySource::new(source.clone()));
        session.request(Request::FileSetSearchStart {
            ticket: 7,
            input: "cat".into(),
            hex: false,
            backward: false,
            insensitive: false,
        });
        assert_eq!(session.frame().file_set_search.unwrap().state, "searching");
        let hits = file_set_hits(&mut session, 7);
        assert_eq!(
            hits.iter()
                .map(|hit| hit.offset.as_str())
                .collect::<Vec<_>>(),
            ["0", "8"]
        );
        assert!(hits.iter().all(|hit| hit.original == b"cat"));
        assert_eq!(session.editor.cursor(), FileOffset::new(0));
        assert_eq!(session.editor.document().generation(), 0);
        assert!(!session.dirty());

        session.request(Request::FileSetSearchStart {
            ticket: 8,
            input: "63 61 74".into(),
            hex: true,
            backward: true,
            insensitive: false,
        });
        let backward = file_set_hits(&mut session, 8);
        assert_eq!(
            backward
                .iter()
                .map(|hit| hit.offset.as_str())
                .collect::<Vec<_>>(),
            ["8", "0"]
        );
        assert_eq!(session.editor.document().source().as_slice(), source);
    }

    #[test]
    fn browser_file_set_iso_text_reports_variable_spans_and_requires_checked_patches() {
        let source = b"Z\x1b(JQZQ".to_vec();
        let mut session = Session::new(MemorySource::new(source.clone()));
        session.request(Request::Mode {
            mode: "text".into(),
        });
        request(
            &mut session,
            r#"{"action":"text_options","encoding":"whatwg-iso-2022-jp","line_feed":"auto","wrap":true,"tabs":true}"#,
        );
        assert!(!session.request_failed, "{}", session.status);
        session.request(Request::FileSetSearchStart {
            ticket: 21,
            input: "ZQ".into(),
            hex: false,
            backward: true,
            insensitive: false,
        });
        let hits = file_set_hits(&mut session, 21);
        assert_eq!(hits.len(), 2);
        assert_eq!(
            (&*hits[0].offset, &*hits[0].length, &*hits[0].original),
            ("5", "2", b"ZQ".as_slice())
        );
        assert_eq!(
            (&*hits[1].offset, &*hits[1].length, &*hits[1].original),
            ("0", "5", b"Z\x1b(JQ".as_slice())
        );
        session.request(Request::FileSetReplace {
            ticket: 21,
            generation: "0".into(),
            replacement: "N".into(),
            hex: false,
            replacements: vec![FileSetReplacementInput {
                offset: hits[1].offset.clone(),
                original: hits[1].original.clone(),
            }],
        });
        let frame = session.frame();
        assert!(frame.request_failed && !frame.editing && !frame.dirty);
        assert!(frame.status.contains("checked text patch"));
        assert_eq!(session.editor.document().source().as_slice(), source);
    }

    #[test]
    fn browser_file_set_navigation_revalidates_generation_and_source_bytes() {
        let mut session = Session::new(MemorySource::new(b"zero cat tail".to_vec()));
        session.request(Request::FileSetSearchStart {
            ticket: 11,
            input: "cat".into(),
            hex: false,
            backward: false,
            insensitive: false,
        });
        let hit = file_set_hits(&mut session, 11).remove(0);
        session.request(Request::FileSetNavigate {
            ticket: 11,
            generation: "0".into(),
            offset: hit.offset.clone(),
            original: hit.original.clone(),
        });
        assert_eq!(session.editor.cursor(), FileOffset::new(5));
        assert!(!session.frame().request_failed);

        session.editor.dispatch(Command::BeginEdit).unwrap();
        session.editor.dispatch(Command::WriteByte(b'C')).unwrap();
        let changed_cursor = session.editor.cursor();
        session.request(Request::FileSetNavigate {
            ticket: 11,
            generation: "0".into(),
            offset: hit.offset,
            original: hit.original,
        });
        let frame = session.frame();
        assert!(frame.request_failed);
        assert!(frame.status.contains("stale"));
        assert_eq!(session.editor.cursor(), changed_cursor);
    }

    #[test]
    fn browser_file_set_replacement_is_atomic_undoable_and_not_retryable() {
        let source = b"cat cat!".to_vec();
        let mut session = Session::new(MemorySource::new(source.clone()));
        session.request(Request::FileSetSearchStart {
            ticket: 19,
            input: "cat".into(),
            hex: false,
            backward: false,
            insensitive: false,
        });
        let hits = file_set_hits(&mut session, 19);
        let replacements = hits
            .iter()
            .map(|hit| FileSetReplacementInput {
                offset: hit.offset.clone(),
                original: hit.original.clone(),
            })
            .collect::<Vec<_>>();
        session.request(Request::FileSetReplace {
            ticket: 19,
            generation: "0".into(),
            replacement: "dog".into(),
            hex: false,
            replacements,
        });
        let frame = session.frame();
        let applied = frame.file_set_replace.unwrap();
        assert_eq!((applied.state, applied.replacements), ("applied", 2));
        assert!(frame.editing && frame.dirty);
        let mut bytes = vec![0; source.len()];
        session
            .editor
            .document_mut()
            .read_at(FileOffset::new(0), &mut bytes)
            .unwrap();
        assert_eq!(bytes, b"dog dog!");

        session.request(Request::Undo);
        session
            .editor
            .document_mut()
            .read_at(FileOffset::new(0), &mut bytes)
            .unwrap();
        assert_eq!(bytes, source);
        session.request(Request::Redo);
        session
            .editor
            .document_mut()
            .read_at(FileOffset::new(0), &mut bytes)
            .unwrap();
        assert_eq!(bytes, b"dog dog!");

        session.request(Request::FileSetReplace {
            ticket: 19,
            generation: session.editor.document().generation().to_string(),
            replacement: "cat".into(),
            hex: false,
            replacements: vec![FileSetReplacementInput {
                offset: "0".into(),
                original: b"dog".to_vec(),
            }],
        });
        assert!(session.frame().request_failed);
        session.request(Request::Discard);
        assert_eq!(session.editor.document().source().as_slice(), source);

        let mut rejected = Session::new(MemorySource::new(source.clone()));
        rejected.request(Request::FileSetSearchStart {
            ticket: 20,
            input: "cat".into(),
            hex: false,
            backward: false,
            insensitive: false,
        });
        let _ = file_set_hits(&mut rejected, 20);
        rejected.request(Request::FileSetReplace {
            ticket: 20,
            generation: "0".into(),
            replacement: "dog".into(),
            hex: false,
            replacements: vec![
                FileSetReplacementInput {
                    offset: "0".into(),
                    original: b"cat".to_vec(),
                },
                FileSetReplacementInput {
                    offset: "4".into(),
                    original: b"bad".to_vec(),
                },
            ],
        });
        let frame = rejected.frame();
        assert!(frame.request_failed);
        assert!(!frame.editing && !frame.dirty);
        assert_eq!(rejected.editor.document().generation(), 0);
        assert_eq!(rejected.editor.document().source().as_slice(), source);
    }

    fn known_pe_checksum(bytes: &[u8], field: usize) -> u32 {
        let sum: u64 = bytes
            .chunks(2)
            .enumerate()
            .map(|(index, pair)| {
                let at = index * 2;
                let byte = |within: usize| {
                    if (field..field + 4).contains(&(at + within)) {
                        0
                    } else {
                        *pair.get(within).unwrap_or(&0)
                    }
                };
                u64::from(byte(0)) + 256 * u64::from(byte(1))
            })
            .sum();
        let folded = if sum == 0 { 0 } else { (sum - 1) % 65_535 + 1 };
        (folded + bytes.len() as u64) as u32
    }

    fn logical_selection<S: ByteSource>(
        session: &mut Session<S>,
        predicate: impl Fn(&AnalysisRecordFrame) -> bool,
    ) -> (usize, String) {
        session.request(Request::Inspect {
            visible: true,
            record_page: None,
        });
        let mut analysis = session.frame().analysis.unwrap();
        for page in 0..analysis.record_pages.max(1) {
            if page != analysis.record_page {
                session.request(Request::Inspect {
                    visible: true,
                    record_page: Some(page),
                });
                analysis = session.frame().analysis.unwrap();
            }
            if let Some(record) = analysis.records.iter().find(|row| predicate(row)) {
                return (record.index, analysis.token);
            }
        }
        panic!("no matching logical structure record");
    }

    fn open_logical<S: ByteSource>(
        session: &mut Session<S>,
        ticket: u32,
        index: usize,
        token: String,
        role: &str,
    ) -> LogicalFrame {
        session.request(Request::LogicalOpen {
            ticket,
            index,
            role: role.into(),
            token,
        });
        for _ in 0..256 {
            let frame = session.frame().logical.unwrap();
            if frame.state != "scanning" {
                return frame;
            }
            session.request(Request::LogicalStep { ticket });
        }
        panic!("logical decode did not finish within its bounded test steps");
    }

    fn logical_bytes(frame: &LogicalFrame) -> Vec<u8> {
        frame
            .rows
            .iter()
            .flat_map(|row| row.bytes.split_ascii_whitespace())
            .map(|byte| u8::from_str_radix(byte, 16).unwrap())
            .collect()
    }

    #[test]
    fn browser_decodes_all_elf_compression_variants_with_separate_raw_provenance() {
        use elf_compression_fixture::Encoding;

        let cases = [
            (32, false, Encoding::Zlib),
            (32, true, Encoding::Zstd),
            (32, false, Encoding::Gnu),
            (64, true, Encoding::Zlib),
            (64, false, Encoding::Zstd),
            (64, true, Encoding::Gnu),
        ];
        for (ticket, (bits, big, encoding)) in cases.into_iter().enumerate() {
            let original = elf_compression_fixture::elf(bits, big, encoding, false);
            let mut session = Session::new(MemorySource::new(original));
            let (index, token) = logical_selection(&mut session, |row| row.logical_default);
            let logical = open_logical(&mut session, ticket as u32 + 1, index, token, "default");
            assert_eq!(logical.state, "ready");
            assert_eq!(logical_bytes(&logical), elf_compression_fixture::BYTES);
            assert_eq!(logical.logical_start, "0000000000000000");
            assert_eq!(
                logical.section_record.unwrap().offset,
                format!("{:016X}", elf_compression_fixture::section(bits, 1))
            );
            assert_eq!(
                logical.compression_record.unwrap().offset,
                format!("{:016X}", elf_compression_fixture::DATA)
            );
            assert_eq!(
                logical.payload.unwrap().offset,
                format!(
                    "{:016X}",
                    elf_compression_fixture::DATA
                        + elf_compression_fixture::header_len(bits, encoding)
                )
            );
            assert!(!session.dirty());
            session.request(Request::LogicalCancel);
            assert!(session.frame().logical.is_none());
        }
    }

    #[test]
    fn browser_decodes_ne_le_lx_and_keeps_zero_fill_without_a_raw_target() {
        let mut ne = Session::new(MemorySource::new(ne_fixture::with_iterated(false)));
        let (index, token) = logical_selection(&mut ne, |row| row.logical_default);
        let frame = open_logical(&mut ne, 1, index, token, "default");
        assert_eq!(
            logical_bytes(&frame)[..10],
            [0x90, 0xc3, 0x90, 0xc3, 0x90, 0xc3, 0x90, 0xc3, 0xf4, 0xf4]
        );
        assert_eq!(
            frame.payload.unwrap().offset,
            format!("{:016X}", ne_fixture::ITERATED)
        );
        assert!(!ne.dirty());

        let mut le = Session::new(MemorySource::new(linear_fixture::le_iterated(false)));
        let (index, token) =
            logical_selection(&mut le, |row| row.name == "LE.Start" && row.logical_target);
        let frame = open_logical(&mut le, 2, index, token, "target");
        let bytes = logical_bytes(&frame);
        assert_eq!(&bytes[0x20..0x28], &[0xc3, 0x90, 0x90, 0x90, 0, 0, 0, 0]);
        assert!(frame.title.contains("LE iteration records"));

        let mut bytes = linear_fixture::lx_sixpack_chain(false);
        linear_fixture::dword(&mut bytes, linear_fixture::HEADER + 0x4c, 0);
        linear_fixture::dword(&mut bytes, linear_fixture::PAGES, 0x100);
        linear_fixture::dword(&mut bytes, linear_fixture::RESOURCE + 4, 0x100c);
        linear_fixture::dword(&mut bytes, linear_fixture::RESOURCE + 10, 0xffc);
        bytes[linear_fixture::DATA..linear_fixture::DATA + 8].copy_from_slice(b"storedLX");
        let mut lx = Session::new(MemorySource::new(bytes));
        let (index, token) = logical_selection(&mut lx, |row| {
            row.name == "LX.Resource[0] type 9 ID 1" && row.logical_target
        });
        let frame = open_logical(&mut lx, 3, index, token, "target");
        assert_eq!(frame.title, "LE/LX logical range");
        assert_eq!(frame.logical_start, "P1+FFC");
        let mut provenance = Vec::new();
        for page in 0..frame.pages {
            session_to_page(&mut lx, 3, page);
            provenance.extend(
                lx.frame()
                    .logical
                    .unwrap()
                    .parts
                    .into_iter()
                    .map(|part| (part.backing, part.raw.is_some())),
            );
        }
        provenance.sort_unstable();
        provenance.dedup();
        assert_eq!(
            provenance,
            [("packed", true), ("stored", true), ("zero-fill", false)]
        );
        assert!(!lx.dirty());
    }

    fn session_to_page<S: ByteSource>(session: &mut Session<S>, ticket: u32, page: usize) {
        session.request(Request::LogicalPage { ticket, page });
    }

    #[test]
    fn browser_logical_navigation_returns_to_the_same_record_and_rejects_stale_views() {
        use elf_compression_fixture::Encoding;

        let original = elf_compression_fixture::elf(64, false, Encoding::Zlib, false);
        let mut session = Session::new(MemorySource::new(original));
        let (index, token) = logical_selection(&mut session, |row| row.logical_default);
        let frame = open_logical(&mut session, 41, index, token, "default");
        let payload = frame.payload.unwrap();
        session.request(Request::LogicalNavigate {
            ticket: 41,
            target: "payload".into(),
            part: None,
        });
        assert_eq!(
            session.editor.cursor(),
            FileOffset::new(u64::from_str_radix(&payload.offset, 16).unwrap())
        );
        assert!(session.frame().analysis.is_none());
        session.request(Request::Named {
            id: "navigate.return".into(),
            arguments: Map::new(),
        });
        let analysis = session.frame().analysis.unwrap();
        assert_eq!(analysis.selected_record, index);
        assert_eq!(session.editor.cursor(), FileOffset::new(0));
        assert!(!session.dirty());

        let token = analysis.token;
        let frame = open_logical(&mut session, 42, index, token, "default");
        assert_eq!(frame.state, "ready");
        session.editor.dispatch(Command::BeginEdit).unwrap();
        session.editor.dispatch(Command::WriteByte(0)).unwrap();
        assert_eq!(session.frame().logical.unwrap().state, "stale");
        session.request(Request::LogicalNavigate {
            ticket: 42,
            target: "payload".into(),
            part: None,
        });
        assert!(session.frame().request_failed);
        assert!(session.dirty());
        session.request(Request::LogicalCancel);
        assert!(session.dirty());
        session.editor.dispatch(Command::Undo).unwrap();
        assert!(!session.dirty());
    }

    #[test]
    fn browser_logical_payload_above_four_gib_is_not_narrowed() {
        use elf_compression_fixture::Encoding;
        use std::cell::Cell;

        const HIGH: u64 = 1 << 32;
        struct Sparse<'a> {
            original: Vec<u8>,
            bytes_read: &'a Cell<usize>,
        }
        impl ByteSource for Sparse<'_> {
            fn len(&self) -> u64 {
                HIGH + self.original.len() as u64
            }

            fn read_at(&mut self, offset: FileOffset, output: &mut [u8]) -> std::io::Result<usize> {
                self.bytes_read.set(self.bytes_read.get() + output.len());
                let source = if offset.get() >= HIGH {
                    offset.get() - HIGH
                } else {
                    offset.get()
                };
                let start = source as usize;
                let count = output.len().min(self.original.len().saturating_sub(start));
                output[..count].copy_from_slice(&self.original[start..start + count]);
                Ok(count)
            }
        }

        let mut bytes = elf_compression_fixture::elf(64, false, Encoding::Zlib, false);
        elf_compression_fixture::put(
            &mut bytes,
            elf_compression_fixture::section(64, 1) + 24,
            8,
            HIGH + elf_compression_fixture::DATA as u64,
            false,
        );
        let bytes_read = Cell::new(0);
        let mut session = Session::new(Sparse {
            original: bytes,
            bytes_read: &bytes_read,
        });
        let (index, token) = logical_selection(&mut session, |row| row.logical_default);
        let frame = open_logical(&mut session, 51, index, token, "default");
        assert_eq!(logical_bytes(&frame), elf_compression_fixture::BYTES);
        assert_eq!(frame.payload.unwrap().offset, "0000000100000198");
        assert!(bytes_read.get() < 64 * 1024, "{}", bytes_read.get());
    }

    #[test]
    fn browser_logical_cancel_and_corruption_preserve_raw_inspection() {
        use elf_compression_fixture::Encoding;

        let mut bytes = elf_compression_fixture::elf(64, false, Encoding::Zlib, false);
        let payload = elf_compression_fixture::zlib(elf_compression_fixture::BYTES);
        let corrupt = elf_compression_fixture::DATA
            + elf_compression_fixture::header_len(64, Encoding::Zlib)
            + payload.len()
            - 1;
        bytes[corrupt] ^= 1;
        let original = bytes.clone();
        let mut session = Session::new(MemorySource::new(bytes));
        let (index, token) = logical_selection(&mut session, |row| row.logical_default);

        session.request(Request::LogicalOpen {
            ticket: 61,
            index,
            role: "default".into(),
            token,
        });
        assert_eq!(session.frame().logical.unwrap().state, "scanning");
        session.request(Request::LogicalCancel);
        let canceled = session.frame();
        assert!(canceled.logical.is_none());
        let analysis = canceled.analysis.unwrap();
        assert_eq!(analysis.selected_record, index);
        assert!(!session.dirty());

        let failed = open_logical(&mut session, 62, index, analysis.token, "default");
        assert_eq!(failed.state, "error");
        assert!(failed.error.unwrap().contains("corrupt ELF zlib stream"));
        session.request(Request::LogicalCancel);
        let analysis = session.frame().analysis.unwrap();
        let record = analysis
            .records
            .iter()
            .find(|row| row.index == index)
            .unwrap();
        let record_offset = u64::from_str_radix(&record.record_offset, 16).unwrap();
        assert!(record.record_length != "0");
        session.request(Request::InspectNavigate {
            index,
            target: false,
            token: analysis.token,
            resource: false,
        });
        assert_eq!(session.editor.cursor(), FileOffset::new(record_offset));
        session.request(Request::Named {
            id: "navigate.return".into(),
            arguments: Map::new(),
        });
        assert_eq!(session.frame().analysis.unwrap().selected_record, index);
        assert!(!session.dirty());
        let mut actual = vec![0; original.len()];
        session
            .editor
            .document_mut()
            .read_at(FileOffset::new(0), &mut actual)
            .unwrap();
        assert_eq!(actual, original);
    }

    #[test]
    fn browser_rejects_oversized_and_unsupported_logical_views_without_targets() {
        use elf_compression_fixture::Encoding;

        let mut oversized = elf_compression_fixture::elf(64, false, Encoding::Zlib, false);
        elf_compression_fixture::put(
            &mut oversized,
            elf_compression_fixture::DATA + 8,
            8,
            8 * 1024 * 1024 + 1,
            false,
        );
        let mut session = Session::new(MemorySource::new(oversized));
        let (index, token) = logical_selection(&mut session, |row| row.logical_default);
        session.request(Request::LogicalOpen {
            ticket: 71,
            index,
            role: "default".into(),
            token,
        });
        let oversized = session.frame();
        assert!(oversized.request_failed);
        assert!(oversized.logical.is_none());
        assert!(
            oversized
                .status
                .contains("decoded ELF section output bytes")
        );
        assert!(!session.dirty());

        let bytes = linear_fixture::with_first_page_kind(true, 4);
        let original = bytes.clone();
        let mut session = Session::new(MemorySource::new(bytes));
        let (index, token) = logical_selection(&mut session, |row| row.name == "LX.Page[1]");
        let analysis = session.frame().analysis.unwrap();
        let record = analysis
            .records
            .iter()
            .find(|row| row.index == index)
            .unwrap();
        assert_eq!(record.status, "unsupported");
        assert!(!record.logical_default && !record.logical_source && !record.logical_target);
        assert!(record.target_offset.is_none());
        let record_offset = u64::from_str_radix(&record.record_offset, 16).unwrap();
        session.request(Request::LogicalOpen {
            ticket: 72,
            index,
            role: "default".into(),
            token,
        });
        let unsupported = session.frame();
        assert!(unsupported.request_failed);
        assert!(unsupported.logical.is_none());
        assert!(unsupported.status.contains("no supported logical view"));
        session.request(Request::InspectNavigate {
            index,
            target: false,
            token: unsupported.analysis.unwrap().token,
            resource: false,
        });
        assert_eq!(session.editor.cursor(), FileOffset::new(record_offset));
        assert!(!session.dirty());
        let mut actual = vec![0; original.len()];
        session
            .editor
            .document_mut()
            .read_at(FileOffset::new(0), &mut actual)
            .unwrap();
        assert_eq!(actual, original);
    }

    #[test]
    fn browser_keeps_linear_fixup_source_and_destination_coordinates_distinct() {
        let mut session = Session::new(MemorySource::new(linear_fixture::lx_sixpack_chain(false)));
        let (index, token) =
            logical_selection(&mut session, |row| row.logical_source && row.logical_target);
        let source = open_logical(&mut session, 81, index, token, "source");
        assert_eq!(source.state, "ready");
        session.request(Request::LogicalCancel);
        let token = session.frame().analysis.unwrap().token;
        let destination = open_logical(&mut session, 82, index, token, "target");
        assert_eq!(destination.state, "ready");
        assert_ne!(source.logical_start, destination.logical_start);
        assert_eq!(
            (source.role.as_str(), destination.role.as_str()),
            ("source", "target")
        );
        assert!(!session.dirty());
    }

    #[test]
    fn pe_checksum_review_is_bounded_ticketed_and_one_undoable_browser_edit() {
        let field = 0x98 + 64;
        let mut bytes = pe_checksum_fixture::sample(0x8664);
        pe_checksum_fixture::dword(&mut bytes, field, 0x1234_5678);
        bytes.resize(MAX_READ_BYTES + 3, 0);
        bytes[MAX_READ_BYTES - 1..].copy_from_slice(&[0xff, 0xff, 0xff, 0xa1]);
        let expected = known_pe_checksum(&bytes, field);
        let mut session = Session::new(MemorySource::new(bytes.clone()));

        session.request(Request::ChecksumOpen { ticket: 17 });
        let first = session.frame().checksum_review.unwrap();
        assert_eq!((first.ticket, first.state), (17, "scanning"));
        assert_eq!(
            (first.scanned.as_str(), first.total.as_str()),
            ("0", "65539")
        );
        assert!(!session.dirty());

        session.request(Request::ChecksumStep { ticket: 17 });
        let progress = session.frame().checksum_review.unwrap();
        assert_eq!(
            (progress.state, progress.scanned.as_str()),
            ("scanning", "65536")
        );
        session.request(Request::ChecksumStep { ticket: 17 });
        let review = session.frame().checksum_review.unwrap();
        assert_eq!(review.state, "ready");
        assert_eq!(review.format.as_deref(), Some("PE32+"));
        assert_eq!(review.offset.as_deref(), Some("00000000000000D8"));
        assert_eq!(review.stored.as_deref(), Some("12345678"));
        assert_eq!(
            review.proposed.as_deref(),
            Some(format!("{expected:08X}").as_str())
        );
        assert_eq!(review.stored_bytes.as_deref(), Some("78 56 34 12"));
        assert_eq!(
            review.proposed_bytes.as_deref(),
            Some(hex_bytes(&expected.to_le_bytes()).as_str())
        );
        assert!(review.has_certificate);
        assert!(!review.read_only);

        session.request(Request::ChecksumApply { ticket: 16 });
        assert!(
            session
                .frame()
                .status
                .contains("Start the checksum review again")
        );
        assert!(!session.dirty());
        session.request(Request::ChecksumApply { ticket: 17 });
        assert!(session.frame().checksum_review.unwrap().applied);
        assert!(session.editor.is_editing());
        assert!(session.dirty());
        let mut actual = [0; 4];
        session
            .editor
            .document_mut()
            .read_at(FileOffset::new(field as u64), &mut actual)
            .unwrap();
        assert_eq!(actual, expected.to_le_bytes());

        session.request(Request::Undo);
        session
            .editor
            .document_mut()
            .read_at(FileOffset::new(field as u64), &mut actual)
            .unwrap();
        assert_eq!(actual, 0x1234_5678_u32.to_le_bytes());
        session.request(Request::Redo);
        assert_eq!(session.editor.cursor(), FileOffset::new(0));
        session.request(Request::ChecksumCancel);
        assert!(session.frame().checksum_review.is_none());
    }

    #[test]
    fn browser_hem_invocation_detects_the_open_pe_before_registration() {
        let mut session = Session::new(MemorySource::new(pe_checksum_fixture::sample(0x14c)));
        let (_, invocation) = session.begin_hem("portable-pe.exe".into());
        assert_eq!(
            invocation.flags & (hiewbie_hem::abi::flag::PE | hiewbie_hem::abi::flag::FILE),
            hiewbie_hem::abi::flag::PE,
        );
    }

    #[test]
    fn pe_checksum_browser_cancel_and_stale_review_never_mutate_bytes() {
        let bytes = pe_checksum_fixture::sample(0x14c);
        let mut session = Session::new(MemorySource::new(bytes.clone()));
        session.request(Request::ChecksumOpen { ticket: 1 });
        session.request(Request::ChecksumStep { ticket: 1 });
        session.request(Request::ChecksumCancel);
        assert!(session.frame().checksum_review.is_none());
        assert!(!session.dirty());
        assert_eq!(session.editor.document().source().as_slice(), bytes);

        session.request(Request::ChecksumOpen { ticket: 2 });
        session
            .editor
            .document_mut()
            .overwrite(FileOffset::new(0x200), &[0x90])
            .unwrap();
        session.request(Request::ChecksumStep { ticket: 2 });
        let stale = session.frame().checksum_review.unwrap();
        assert_eq!(stale.state, "error");
        assert!(stale.error.unwrap().contains("stale"));
        assert_eq!(session.editor.document().patches().unwrap().len(), 1);

        let mut malformed = pe_checksum_fixture::sample(0x14c);
        pe_checksum_fixture::word(&mut malformed, 0x94, 64);
        let mut malformed = Session::new(MemorySource::new(malformed));
        malformed.request(Request::ChecksumOpen { ticket: 3 });
        let frame = malformed.frame();
        assert!(frame.checksum_review.is_none());
        assert!(frame.request_failed);
        assert!(!malformed.dirty());
    }

    #[test]
    fn pointer_uses_rendered_byte_coordinates_and_honors_nibble_targets() {
        let mut session = Session::new(MemorySource::new(b"ABCD".to_vec()));
        request(&mut session, r#"{"action":"mode","mode":"hex"}"#);
        let frame = session.frame();
        assert_eq!(frame.lines[0].iter().filter_map(|cell| cell.hit).count(), 8);
        assert!(frame.lines[1].iter().all(|cell| cell.hit.is_none()));
        request(
            &mut session,
            r#"{"action":"point","hit":{"offset":2,"column":"high"},"anchor":3}"#,
        );
        let range = session.editor.block_selection().unwrap().range;
        assert_eq!(range.offset.get(), 2);
        assert_eq!(range.len, 2);
        assert!(!session.dirty());
        request(&mut session, r#"{"action":"pointer_return"}"#);
        assert_eq!(session.editor.cursor().get(), 0);
        request(&mut session, r#"{"action":"begin"}"#);
        request(
            &mut session,
            r#"{"action":"point","hit":{"offset":1,"column":"low"}}"#,
        );
        assert!(session.low_nibble);
        assert!(!session.dirty());
        request(&mut session, r#"{"action":"key","input":"A"}"#);
        assert_eq!(
            session.editor.document().patches().unwrap()[0].bytes,
            [0x4A]
        );
        assert!(!session.low_nibble);
        request(&mut session, r#"{"action":"key","input":"B"}"#);
        assert!(session.low_nibble);
        let mut bytes = [0; 4];
        session
            .editor
            .document_mut()
            .read_at(FileOffset::new(0), &mut bytes)
            .unwrap();
        assert_eq!(bytes, [b'A', 0x4A, 0xB3, b'D']);
        request(
            &mut session,
            r#"{"action":"point","hit":{"offset":2,"column":"high"}}"#,
        );
        assert!(!session.low_nibble);
        request(
            &mut session,
            r#"{"action":"point","hit":{"offset":3,"column":"ascii"},"anchor":0}"#,
        );
        assert_eq!(session.editor.cursor().get(), 2);
        assert!(!session.low_nibble);
    }

    fn assert_hex_frame_fits(frame: &Frame, row_bytes: usize) {
        assert!(!frame.request_failed, "{}", frame.status);
        assert_eq!(
            frame.lines[0]
                .iter()
                .filter_map(|cell| cell.hit)
                .filter(|hit| hit.column == PointerColumn::Ascii)
                .count(),
            row_bytes
        );
        for line in &frame.lines {
            let width: usize = line.iter().map(|cell| cell.text.chars().count()).sum();
            assert!(width <= frame.columns, "{width} > {}", frame.columns);
        }
    }

    #[test]
    fn browser_instruction_descriptions_have_their_own_preference() {
        let mut session = Session::new(MemorySource::new(vec![0xb8, 42, 0, 0, 0, 0xc3]));
        session.request(Request::Resize {
            columns: 180,
            rows: 25,
        });
        request(&mut session, r#"{"action":"mode","mode":"decode"}"#);
        session.request(Request::ToggleInspector);
        let shown = session.frame();
        assert!(shown.instruction_descriptions);
        assert!(
            shown
                .inspector
                .unwrap()
                .lines
                .iter()
                .any(|line| line.contains("Writes 42 to EAX"))
        );
        session.request(Request::SetInstructionDescriptions { enabled: false });
        let hidden = session.frame();
        assert!(hidden.inspector.is_some());
        assert!(!hidden.instruction_descriptions);
        assert_eq!(hidden.cursor, shown.cursor);
    }

    #[test]
    fn browser_inspector_keeps_hit_targets_block_and_pending_byte() {
        let mut session = Session::new(MemorySource::new(vec![0x41; 256]));
        request(&mut session, r#"{"action":"mode","mode":"hex"}"#);
        assert!(!session.frame().inspector_enabled);
        request(
            &mut session,
            r#"{"action":"point","hit":{"offset":2,"column":"high"},"anchor":3}"#,
        );
        let mark = session.editor.block_selection().unwrap();
        request(&mut session, r#"{"action":"begin"}"#);
        request(&mut session, r#"{"action":"key","input":"B"}"#);
        let generation = session.editor.document().generation();
        request(&mut session, r#"{"action":"toggle_inspector"}"#);
        for (columns, rows, visible) in [
            (80, 23, false),
            (119, 23, false),
            (120, 23, true),
            (121, 23, true),
            (141, 23, true),
            (142, 23, false),
            (183, 23, false),
            (184, 23, true),
            (185, 23, true),
            (240, 11, false),
            (240, 12, true),
            (240, 13, true),
        ] {
            session.request(Request::Resize { columns, rows });
            let frame = session.frame();
            assert_hex_frame_fits(&frame, if columns >= 142 { 32 } else { 16 });
            assert_eq!(frame.inspector.is_some(), visible);
            if let Some(panel) = frame.inspector {
                assert!(panel.lines.join("\n").contains("Bytes  B1"));
            }
            assert!(frame.low_nibble && frame.dirty);
            assert_eq!(session.editor.cursor().get(), 2);
            assert_eq!(session.editor.document().generation(), generation);
            assert_eq!(session.editor.block_selection(), Some(mark));
        }
        session.request(Request::ToggleInspector);
        request(&mut session, r#"{"action":"key","input":"C"}"#);
        assert_eq!(
            session.editor.document().patches().unwrap()[0].bytes,
            [0xbc]
        );
    }

    #[test]
    fn browser_instruction_relocations_are_read_only_and_follow_the_record() {
        let mut bytes = pe_checksum_fixture::sample(0x14c);
        bytes[0x2a0..0x2a5].copy_from_slice(&[0xb8, 0, 0, 0, 0]);
        pe_checksum_fixture::dword(&mut bytes, 0x98 + 96 + 5 * 8 + 4, 12);
        pe_checksum_fixture::dword(&mut bytes, 0x404, 12);
        pe_checksum_fixture::word(&mut bytes, 0x408, 0x30a1);
        pe_checksum_fixture::word(&mut bytes, 0x40a, 0);
        let mut session = Session::new(MemorySource::new(bytes));
        request(&mut session, r#"{"action":"mode","mode":"decode"}"#);
        request(&mut session, r#"{"action":"goto","input":"2A0"}"#);
        let before = session.frame();
        let open = r#"{"action":"named","id":"analysis.instruction-relocations"}"#;
        request(&mut session, open);
        let shown = session.frame().instruction_relocations.unwrap();
        assert_eq!(shown.address, "000002A0");
        assert_eq!(shown.warning, None);
        assert_eq!(
            shown.rows,
            ["HIGHLOW     bytes 000002A1–000002A4  record 00000408"]
        );
        request(
            &mut session,
            r#"{"action":"close_instruction_relocations"}"#,
        );
        let closed = session.frame();
        assert!(closed.instruction_relocations.is_none());
        assert_eq!(closed.cursor, before.cursor);

        request(&mut session, open);
        request(
            &mut session,
            r#"{"action":"follow_instruction_relocation","index":0}"#,
        );
        let followed = session.frame();
        assert_eq!(followed.mode, "Hex");
        assert_eq!(session.editor.cursor().get(), 0x408);
        assert!(followed.instruction_relocations.is_none());
        assert!(!followed.dirty);
        request(&mut session, r#"{"action":"named","id":"navigate.return"}"#);
        let returned = session.frame();
        assert_eq!(returned.mode, "Decode");
        assert_eq!(returned.cursor, before.cursor);
    }

    #[test]
    fn browser_relocated_digits_survive_selection_and_keep_byte_hits() {
        let (bytes, entry, _) = pe_checksum_fixture::many_base_relocations(0x14c);
        for mode in ["decode", "hex"] {
            let mut session = Session::new(MemorySource::new(bytes.clone()));
            request(
                &mut session,
                &format!(r#"{{"action":"mode","mode":"{mode}"}}"#),
            );
            request(&mut session, r#"{"action":"goto","input":"92A0"}"#);
            for editing in [false, true] {
                if editing {
                    session.editor.dispatch(Command::BeginEdit).unwrap();
                }
                let frame = session.frame();
                let marked = frame
                    .lines
                    .iter()
                    .flatten()
                    .filter(|cell| {
                        cell.style.class() == "relocated"
                            && cell.hit.is_some_and(|hit| {
                                (entry as u64..entry as u64 + 16).contains(&hit.offset)
                            })
                    })
                    .collect::<Vec<_>>();
                let digits: String = marked.iter().map(|cell| cell.text.as_str()).collect();
                assert_eq!(digits, "B0104000", "{mode} {editing}");
                for cell in marked {
                    let hit = cell.hit.unwrap();
                    if mode == "decode" && !editing {
                        assert_eq!(hit.offset, entry as u64);
                        assert_eq!(hit.column, PointerColumn::Byte);
                    } else {
                        assert!((entry as u64 + 1..entry as u64 + 5).contains(&hit.offset));
                        assert_eq!(hit.column, PointerColumn::High);
                    }
                }
            }
        }
    }

    #[test]
    fn browser_pe64_follows_a_dir64_past_the_eager_structure_list() {
        let (bytes, entry, record) = pe_checksum_fixture::many_base_relocations(0x8664);
        let mut session = Session::new(MemorySource::new(bytes));
        request(&mut session, r#"{"action":"mode","mode":"decode"}"#);
        request(&mut session, r#"{"action":"goto","input":"92A0"}"#);
        let before = session.frame();
        assert_eq!(session.editor.cursor().get(), entry as u64);
        request(
            &mut session,
            r#"{"action":"named","id":"analysis.instruction-relocations"}"#,
        );
        let shown = session.frame().instruction_relocations.unwrap();
        assert_eq!(shown.warning, None);
        assert_eq!(
            shown.rows,
            ["DIR64       bytes 000092A2–000092A9  record 0000C650"]
        );
        request(
            &mut session,
            r#"{"action":"follow_instruction_relocation","index":0}"#,
        );
        assert_eq!(session.frame().mode, "Hex");
        assert_eq!(session.editor.cursor().get(), record as u64);
        request(&mut session, r#"{"action":"named","id":"navigate.return"}"#);
        let returned = session.frame();
        assert_eq!(returned.mode, "Decode");
        assert_eq!(returned.cursor, before.cursor);
        assert!(!returned.dirty);
    }

    #[test]
    fn browser_inspector_follows_the_frame_without_consuming_a_return() {
        let mut session = Session::new(MemorySource::new(vec![
            0xeb, 4, 0x90, 0x90, 0x90, 0x90, 0xc3,
        ]));
        request(&mut session, r#"{"action":"toggle_inspector"}"#);
        request(&mut session, r#"{"action":"mode","mode":"decode"}"#);
        request(
            &mut session,
            r#"{"action":"named","id":"analysis.set-architecture","arguments":{"mode":"x86-32"}}"#,
        );
        let history = session.editor.navigation_order();
        for columns in [145, 146, 147, 80, 240] {
            session.request(Request::Resize { columns, rows: 23 });
            let frame = session.frame();
            assert_eq!(frame.inspector.is_some(), columns >= 146);
            if let Some(panel) = frame.inspector {
                assert!(panel.lines.join("\n").contains("00000006  C3"), "{panel:?}");
            }
            assert_eq!(session.editor.navigation_order(), history);
        }
        request(&mut session, r#"{"action":"follow","label":"1"}"#);
        assert_eq!(session.editor.cursor().get(), 6);
        assert!(
            session
                .frame()
                .inspector
                .unwrap()
                .lines
                .join("\n")
                .contains("Address from the stack")
        );
        request(&mut session, r#"{"action":"return_branch"}"#);
        assert_eq!(session.editor.cursor().get(), 0);
        request(&mut session, r#"{"action":"mode","mode":"text"}"#);
        assert!(session.frame().inspector.is_none());
        request(&mut session, r#"{"action":"mode","mode":"hex"}"#);
        assert!(session.frame().inspector.is_some());
    }

    #[test]
    fn browser_hex_rows_use_bounded_power_of_two_widths() {
        let mut session = Session::new(MemorySource::new(vec![b'A'; 256]));
        for (columns, row_bytes) in [
            (28, 2),
            (29, 2),
            (30, 4),
            (45, 4),
            (46, 8),
            (77, 8),
            (78, 16),
            (141, 16),
            (142, 32),
            (240, 32),
            (u16::MAX, 32),
        ] {
            session.request(Request::Resize { columns, rows: 3 });
            let frame = session.frame();
            assert_eq!(frame.columns, usize::from(columns.min(240)));
            assert_hex_frame_fits(&frame, row_bytes);
        }
    }

    #[test]
    fn browser_hex_rows_fit_mapped_and_signed_display_addresses() {
        let mut bytes = pe_checksum_fixture::sample(0x8664);
        bytes[0x98 + 24..0x98 + 32].copy_from_slice(&0x1_4000_0000_u64.to_le_bytes());
        let mut mapped = Session::new(MemorySource::new(bytes));
        mapped.editor.refresh_analysis();
        mapped
            .editor
            .dispatch(Command::GotoFileTarget(FileOffset::new(0x200)))
            .unwrap();
        for (columns, row_bytes) in [(142, 16), (143, 32)] {
            mapped.request(Request::Resize { columns, rows: 3 });
            let frame = mapped.frame();
            assert_hex_frame_fits(&frame, row_bytes);
            assert!(
                frame
                    .lines
                    .iter()
                    .flatten()
                    .any(|cell| cell.text.contains("140001000`"))
            );
        }

        let mut signed = Session::new(MemorySource::new(vec![0; 256]));
        signed
            .editor
            .dispatch(Command::SetDisplayBase(DisplayBaseRequest::Subtract(
                0x1000,
            )))
            .unwrap();
        for (columns, row_bytes) in [(142, 16), (143, 32)] {
            signed.request(Request::Resize { columns, rows: 3 });
            let frame = signed.frame();
            assert_hex_frame_fits(&frame, row_bytes);
            assert!(
                frame.lines[0]
                    .iter()
                    .any(|cell| cell.text.contains("-00001000:"))
            );
        }

        signed
            .editor
            .dispatch(Command::SetDisplayBase(DisplayBaseRequest::Add(u64::MAX)))
            .unwrap();
        // The second row crosses into a 17-digit display address even though
        // the first row still has 16 digits. Check every rendered row's width.
        for (columns, row_bytes) in [(150, 16), (151, 32)] {
            signed.request(Request::Resize { columns, rows: 3 });
            assert_hex_frame_fits(&signed.frame(), row_bytes);
        }
    }

    #[test]
    fn browser_hex_rows_fit_sixteen_digit_offsets_above_four_gib() {
        const TARGET: u64 = 1 << 32;
        struct Sparse;
        impl ByteSource for Sparse {
            fn len(&self) -> u64 {
                TARGET + 256
            }

            fn read_at(&mut self, offset: FileOffset, output: &mut [u8]) -> std::io::Result<usize> {
                let remaining = self.len().checked_sub(offset.get()).ok_or_else(|| {
                    std::io::Error::new(std::io::ErrorKind::InvalidInput, "offset exceeds length")
                })?;
                let count = usize::try_from(remaining.min(output.len() as u64)).unwrap();
                for (index, byte) in output[..count].iter_mut().enumerate() {
                    *byte = (offset.get() + index as u64) as u8;
                }
                Ok(count)
            }
        }
        let mut session = Session::new(Sparse);
        session
            .editor
            .dispatch(Command::GotoFileTarget(FileOffset::new(TARGET + 33)))
            .unwrap();
        session.request(Request::ToggleInspector);
        for columns in [191, 192, 193] {
            session.request(Request::Resize { columns, rows: 23 });
            let frame = session.frame();
            assert_eq!(frame.inspector.is_some(), columns >= 192);
            if let Some(panel) = frame.inspector {
                assert!(panel.lines[1].contains("100000021"));
            }
        }
        for (columns, row_bytes) in [
            (28, 1),
            (30, 2),
            (38, 4),
            (54, 8),
            (85, 8),
            (86, 16),
            (149, 16),
            (150, 32),
            (240, 32),
        ] {
            session.request(Request::Resize { columns, rows: 3 });
            let frame = session.frame();
            assert_hex_frame_fits(&frame, row_bytes);
            assert_eq!(frame.cursor, "0000000100000021");
            assert!(
                frame
                    .lines
                    .iter()
                    .flatten()
                    .filter_map(|cell| cell.hit)
                    .any(|hit| hit.offset >= TARGET)
            );
        }
    }

    /// #1395 and #1426: a name opens Thumb code, and a click keeps it.
    #[test]
    fn browser_click_keeps_the_instruction_set_that_a_name_chose() {
        use object_images::{FIRST_SECTION, Object, Section, Symbol, linked_object};
        let object = Object {
            machine: 40,
            wide: false,
            big: false,
            flags: 0x0500_0000,
        };
        let section = Section {
            name: ".text",
            // add.w r0,r0,r0,lsl #1; movs r0,#1
            code: &[0x00, 0xeb, 0x40, 0x00, 0x01, 0x20].repeat(0x40),
            relocated: &[],
        };
        let function = Symbol {
            name: b"thumb_fn",
            kind: 0x12,
            other: 0,
            section: 1,
            value: 7,
        };
        let image = linked_object(object, &[section], &[], &[function]);
        let mut session = Session::new(MemorySource::new(image));
        session.request(Request::Mode {
            mode: "decode".into(),
        });
        session.request(Request::Goto {
            input: "thumb_fn".into(),
        });
        // The first cell belongs to the bar at the edge.
        let rows = |session: &mut Session<MemorySource>| {
            let rows = decode_rows(&session.frame()).into_iter();
            rows.map(|row| row.chars().skip(1).collect::<String>())
                .collect::<Vec<_>>()
        };
        let before = rows(&mut session);
        assert!(before[1].contains("movs r0,#1"), "{before:?}");
        session.request(Request::Point {
            hit: PointerHit {
                offset: FIRST_SECTION + 6 + 4,
                column: PointerColumn::High,
            },
            anchor: None,
        });
        let row = session.editor.code_rows(1).unwrap().remove(0);
        assert_eq!(row.offset.get(), FIRST_SECTION + 6 + 4);
        assert_eq!(row.mode, Some(DecodeMode::Thumb));
        // The row at the cursor becomes the first one.
        assert_eq!(rows(&mut session)[..20], before[1..21]);
    }

    #[test]
    fn browser_hex_resize_preserves_selection_pending_nibble_and_export_bytes() {
        let original: Vec<u8> = (0..512).map(|offset| offset as u8).collect();
        let mut session = Session::new(MemorySource::new(original.clone()));
        session.request(Request::Point {
            hit: PointerHit {
                offset: 63,
                column: PointerColumn::High,
            },
            anchor: Some(17),
        });
        let selected = session.frame();
        for (columns, row_bytes) in [(78, 16), (142, 32), (240, 32), (46, 8)] {
            session.request(Request::Resize { columns, rows: 4 });
            let frame = session.frame();
            assert_hex_frame_fits(&frame, row_bytes);
            assert_eq!(frame.cursor, selected.cursor);
            assert_eq!(frame.block_offset, selected.block_offset);
            assert_eq!(frame.block_length, selected.block_length);
            assert_eq!(frame.generation, selected.generation);
            assert!(!frame.dirty);
        }
        session.request(Request::Begin);
        session.request(Request::Point {
            hit: PointerHit {
                offset: 31,
                column: PointerColumn::High,
            },
            anchor: None,
        });
        session.request(Request::Key { input: 'A' });
        let edited = session.frame();
        assert!(edited.low_nibble && edited.dirty && edited.editing);
        let mut expected = original.clone();
        expected[31] = 0xaf;
        for (columns, row_bytes) in [(141, 16), (142, 32), (240, 32), (78, 16), (28, 2)] {
            session.request(Request::Resize { columns, rows: 4 });
            let frame = session.frame();
            assert_hex_frame_fits(&frame, row_bytes);
            assert_eq!(frame.cursor, edited.cursor);
            assert_eq!(frame.block_offset, edited.block_offset);
            assert_eq!(frame.block_length, edited.block_length);
            assert_eq!(frame.generation, edited.generation);
            assert!(frame.low_nibble && frame.dirty && frame.editing);
            assert_eq!(current_bytes(&mut session), expected);
        }

        assert_eq!(session.start_copy_export().unwrap(), expected.len() as u64);
        let mut exported = Vec::new();
        loop {
            match session.step_copy_export().unwrap() {
                CopyChunk::Source(range) => exported.extend_from_slice(
                    &original
                        [range.offset.get() as usize..(range.offset.get() + range.len) as usize],
                ),
                CopyChunk::Bytes(bytes) => exported.extend_from_slice(&bytes),
                CopyChunk::Complete => break,
            }
        }
        assert_eq!(exported, expected);
        assert_eq!(session.editor.document().source().as_slice(), original);
    }

    #[test]
    fn integer_reviews_use_exact_byte_order_and_preserve_pending_input_until_a_change() {
        let bytes = [0x12, 0x34, 0x56, 0x78, 0x9a, 0xbc, 0xde, 0xf0, 0x11];
        let mut session = Session::new(MemorySource::new(bytes.to_vec()));
        request(&mut session, r#"{"action":"mode","mode":"hex"}"#);
        request(&mut session, r#"{"action":"begin"}"#);
        request(&mut session, r#"{"action":"key","input":"A"}"#);
        let generation = session.editor.document().generation();
        for (ticket, editor, width, value) in [
            (1, "byte-bits", 8, "A2"),
            (2, "word-bits", 16, "34A2"),
            (3, "dword-bits", 32, "785634A2"),
            (4, "dword-value", 32, "785634A2"),
            (5, "qword-value", 64, "F0DEBC9A785634A2"),
        ] {
            session.request(Request::IntegerOpen {
                ticket,
                editor: editor.into(),
                big_endian: false,
            });
            let view = session.frame().integer_review.unwrap();
            assert_eq!(view.width, width);
            assert_eq!(view.value, value);
            assert_eq!(view.order, "LE");
            assert_eq!(view.start, "0000000000000000");
            assert_eq!(view.end, format!("{:016X}", width / 8 - 1));
            assert!(session.low_nibble);
        }
        request(
            &mut session,
            r#"{"action":"integer_apply","ticket":5,"input":"10000000000000000"}"#,
        );
        assert!(session.frame().integer_review.unwrap().error.is_some());
        assert_eq!(session.editor.document().generation(), generation);
        assert!(session.low_nibble);
        request(
            &mut session,
            r#"{"action":"integer_apply","ticket":5,"input":"F0DEBC9A785634A2"}"#,
        );
        assert!(session.frame().integer_review.unwrap().applied);
        assert_eq!(session.editor.document().generation(), generation);
        assert!(session.low_nibble);

        request(
            &mut session,
            r#"{"action":"integer_open","ticket":6,"editor":"dword-value","big_endian":true}"#,
        );
        let view = session.frame().integer_review.unwrap();
        assert_eq!((view.order, view.value.as_str()), ("BE", "A2345678"));
        request(
            &mut session,
            r#"{"action":"resize","columns":100,"rows":25}"#,
        );
        request(
            &mut session,
            r#"{"action":"integer_apply","ticket":6,"input":"80000001"}"#,
        );
        assert!(session.frame().integer_review.unwrap().applied);
        assert_eq!(session.editor.cursor(), FileOffset::new(0));
        assert!(!session.low_nibble);
        let mut output = [0; 9];
        session
            .editor
            .document_mut()
            .read_at(FileOffset::new(0), &mut output)
            .unwrap();
        assert_eq!(output, [0x80, 0, 0, 1, 0x9a, 0xbc, 0xde, 0xf0, 0x11]);
        request(&mut session, r#"{"action":"undo"}"#);
        session
            .editor
            .document_mut()
            .read_at(FileOffset::new(0), &mut output)
            .unwrap();
        assert_eq!(
            output,
            [0xa2, 0x34, 0x56, 0x78, 0x9a, 0xbc, 0xde, 0xf0, 0x11]
        );
        assert!(session.dirty());
        request(&mut session, r#"{"action":"redo"}"#);
        assert!(session.dirty());
    }

    #[test]
    fn integer_reviews_refuse_stale_and_out_of_bounds_fields() {
        let mut session = Session::new(MemorySource::new(vec![0; 8]));
        request(&mut session, r#"{"action":"mode","mode":"hex"}"#);
        request(
            &mut session,
            r#"{"action":"integer_open","ticket":1,"editor":"byte-bits"}"#,
        );
        assert!(session.frame().integer_review.unwrap().error.is_some());
        request(&mut session, r#"{"action":"begin"}"#);
        request(
            &mut session,
            r#"{"action":"integer_open","ticket":2,"editor":"byte-bits"}"#,
        );
        request(&mut session, r#"{"action":"integer_cancel"}"#);
        request(
            &mut session,
            r#"{"action":"integer_apply","ticket":2,"input":"FF"}"#,
        );
        assert!(session.status.contains("Open the numeric field again"));
        request(&mut session, r#"{"action":"goto","input":"7"}"#);
        request(
            &mut session,
            r#"{"action":"integer_open","ticket":3,"editor":"qword-value"}"#,
        );
        let view = session.frame().integer_review.unwrap();
        assert!(view.error.is_some());
        assert_eq!(view.width, 0);
        assert_eq!(session.editor.cursor(), FileOffset::new(7));
        assert!(!session.dirty());
    }

    #[test]
    fn assembly_seed_comes_from_the_current_edit_site_once() {
        let bytes = [0x8b, 5, 0xfc, 0xff, 0xff, 0xff, 0x90];
        let mut session = Session::new(MemorySource::new(bytes.to_vec()));
        request(&mut session, r#"{"action":"mode","mode":"decode"}"#);
        request(
            &mut session,
            r#"{"action":"named","id":"analysis.set-architecture","arguments":{"mode":"x86-64"}}"#,
        );
        request(&mut session, r#"{"action":"assembly_seed","ticket":6}"#);
        assert!(session.frame().assembly_seed.is_none());
        request(&mut session, r#"{"action":"begin"}"#);
        let generation = session.editor.document().generation();
        request(&mut session, r#"{"action":"assembly_seed","ticket":7}"#);
        let frame = session.frame();
        let seed = frame
            .assembly_seed
            .unwrap_or_else(|| panic!("{}", frame.status));
        assert_eq!(seed.ticket, 7);
        assert_eq!(seed.source, "mov          eax,[2]");
        assert!(session.frame().assembly_seed.is_none());
        assert_eq!(session.editor.cursor(), FileOffset::new(0));
        assert_eq!(session.editor.document().generation(), generation);
        assert!(!session.dirty());
    }

    #[test]
    fn plays_movements_by_rows_like_the_native_editor() {
        let source = b"one\ntwo\nthree\nfour\nfive\n";
        let width = std::num::NonZeroU16::new(4).unwrap();
        let mut native = Editor::new(Document::new(MemorySource::new(source.to_vec())), false);
        native.dispatch(Command::SetMode(ViewMode::Text)).unwrap();
        native.begin_recording().unwrap();
        for (command, text_row) in [
            (Command::MoveTextRows(3), Some(14)),
            (Command::MoveTextRows(-1), Some(8)),
            (Command::SetMode(ViewMode::Hex), None),
            (Command::MoveRows { rows: 2, width }, None),
            (Command::Move(1), None),
            (Command::GotoRowStart { width, phase: 0 }, None),
        ] {
            native.dispatch(command).unwrap();
            if let Some(offset) = text_row {
                native.place_text_row(FileOffset::new(offset));
            }
        }
        assert_eq!(native.cursor(), FileOffset::new(16));
        let macro_file = serde_json::to_vec(&native.finish_recording().unwrap()).unwrap();
        let mut browser = Session::new(MemorySource::new(source.to_vec()));
        browser.start_macro(&macro_file);
        for _ in 0..16 {
            browser.request(Request::MacroStep);
        }
        assert!(!browser.frame().replaying, "{}", browser.frame().status);
        assert_eq!(browser.editor.mode(), ViewMode::Hex);
        assert_eq!(browser.editor.cursor(), FileOffset::new(16));
    }

    #[test]
    fn plays_pages_from_the_recorded_start_and_refuses_another_file() {
        // A page of the native window, an entry into Text and an integer. The
        // recording starts with a marked block (#1478).
        let source: Vec<u8> = "0123456789\r\n".repeat(100).into_bytes();
        let edited = |session: &mut Session<MemorySource>| {
            let mut bytes = vec![0; session.editor.document().len() as usize];
            let document = session.editor.document_mut();
            document.read_at(FileOffset::new(0), &mut bytes).unwrap();
            bytes
        };
        let mut native = Editor::new(Document::new(MemorySource::new(source.clone())), false);
        native.dispatch(Command::SetMode(ViewMode::Hex)).unwrap();
        native
            .dispatch(Command::SelectFileBlock(FileRange {
                offset: FileOffset::new(4),
                len: 4,
            }))
            .unwrap();
        native
            .dispatch(Command::Goto(FileOffset::new(0x25)))
            .unwrap();
        native.begin_recording().unwrap();
        for command in [
            Command::MoveOnScreen {
                key: RowKey::PageDown,
                rows: 23,
                width: std::num::NonZeroU16::new(16),
                inside: 0,
            },
            Command::SetMode(ViewMode::Text),
            Command::SetMode(ViewMode::Hex),
            Command::BeginEdit,
            Command::PutInteger {
                width: IntegerWidth::Word,
                order: Endian::Big,
                value: 0x4142,
            },
        ] {
            native.dispatch(command).unwrap();
        }
        let macro_file = serde_json::to_vec(&native.finish_recording().unwrap()).unwrap();

        let mut other = Session::new(MemorySource::new(vec![0; 50]));
        other.start_macro(&macro_file);
        assert!(other.frame().status.contains("does not match"));
        assert!(!other.frame().replaying && !other.dirty());

        let mut browser = Session::new(MemorySource::new(source.clone()));
        browser.start_macro(&macro_file);
        for _ in 0..16 {
            browser.request(Request::MacroStep);
        }
        assert!(!browser.frame().replaying, "{}", browser.frame().status);
        // Hex gets its byte back from Text, not the start of the line.
        assert_eq!(browser.editor.cursor(), FileOffset::new(0x197));
        let mut expected = source;
        expected[0x195..0x197].copy_from_slice(b"AB");
        assert_eq!(edited(&mut browser), expected);
        assert_eq!(
            browser.editor.block_selection().map(|block| block.range),
            native.block_selection().map(|block| block.range)
        );
    }

    #[test]
    fn refuses_a_recording_that_plays_only_from_a_slot() {
        let mut native = Editor::new(Document::new(MemorySource::new(b"ABCD".to_vec())), false);
        native.dispatch(Command::SetMode(ViewMode::Hex)).unwrap();
        native.dispatch(Command::BeginEdit).unwrap();
        native.begin_recording().unwrap();
        native.dispatch(Command::WriteByte(0xfe)).unwrap();
        let macro_file = serde_json::to_vec(&native.finish_recording().unwrap()).unwrap();
        let mut browser = Session::new(MemorySource::new(b"ABCD".to_vec()));
        browser.start_macro(&macro_file);
        let frame = browser.frame();
        assert!(
            frame.status.contains("started in an edit"),
            "{}",
            frame.status
        );
        assert!(!frame.replaying && !browser.dirty());
    }

    #[test]
    fn plays_a_native_recording_and_checks_preconditions_before_dispatch() {
        let source = b"ABCD";
        let mut native = Editor::new(Document::new(MemorySource::new(source.to_vec())), false);
        for command in [
            Command::SetRawBase(VirtualAddress::new(0x1000)),
            Command::SetDecodeMode(Some(DecodeMode::Aarch64)),
            Command::SetEndian(Some(Endian::Big)),
            Command::SetDisplayBase(DisplayBaseRequest::Add(0x20)),
            Command::SetMode(ViewMode::Code),
            Command::Goto(FileOffset::new(1)),
        ] {
            native.dispatch(command).unwrap();
        }
        native.begin_recording().unwrap();
        for command in [
            Command::GotoFileTarget(FileOffset::new(1)),
            Command::BeginEdit,
            Command::WriteByte(0xfe),
        ] {
            native.dispatch(command).unwrap();
        }
        let macro_file = serde_json::to_vec(&native.finish_recording().unwrap()).unwrap();

        let mut stale = Session::new(MemorySource::new(b"ABCE".to_vec()));
        stale.start_macro(&macro_file);
        assert!(stale.frame().status.contains("sampled bytes"));
        assert_eq!(stale.editor.cursor(), FileOffset::new(0));
        assert!(!stale.dirty());
        assert!(!stale.frame().replaying);

        let mut browser = Session::new(MemorySource::new(source.to_vec()));
        browser.start_macro(&macro_file);
        assert!(browser.frame().replaying);
        assert!(browser.export().is_err());
        request(
            &mut browser,
            r#"{"action":"move","direction":1,"row":true,"page":true}"#,
        );
        assert_eq!(browser.editor.cursor(), FileOffset::new(1));
        browser.editor.refresh_analysis();
        assert_eq!(browser.editor.mode(), ViewMode::Code);
        assert_eq!(
            browser.editor.decode_mode_override(),
            Some(DecodeMode::Aarch64)
        );
        assert_eq!(browser.editor.endian_override(), Some(Endian::Big));
        assert_eq!(
            browser.editor.decode_context().base,
            VirtualAddress::new(0x1000)
        );
        assert_eq!(browser.editor.display_base().delta(), 0x20);
        for _ in 0..4 {
            browser.request(Request::MacroStep);
        }
        assert!(!browser.frame().replaying);
        assert_eq!(browser.editor.cursor(), native.cursor());
        assert_eq!(
            browser.editor.document().generation(),
            native.document().generation()
        );
        assert!(browser.dirty());
        assert_eq!(
            browser.editor.document().patches().unwrap(),
            native.document().patches().unwrap()
        );
        assert_eq!(browser.editor.document().source().as_slice(), source);
    }

    #[test]
    fn validates_every_browser_step_and_cancels_without_discarding_earlier_steps() {
        let mut session = Session::new(MemorySource::new(b"ABCD".to_vec()));
        session.start_macro(
            br#"{
            "schema_version":1, "commands":[
                {"id":"navigate.goto","arguments":{"offset":1}},
                {"id":"edit.delete-bytes","arguments":{"length":1}}
            ]
        }"#,
        );
        assert!(session.frame().replaying);
        session.request(Request::MacroStep);
        session.request(Request::MacroStep);
        assert!(session.frame().status.contains("edit transaction"));
        assert_eq!(session.editor.cursor(), FileOffset::new(1));
        assert!(!session.frame().replaying);

        session.start_macro(
            br#"{
            "schema_version":1, "commands":[
                {"id":"edit.begin"},
                {"id":"edit.write-byte","arguments":{"byte":254}},
                {"id":"edit.write-byte","arguments":{"byte":255}}
            ]
        }"#,
        );
        session.request(Request::MacroStep);
        session.request(Request::MacroStep);
        session.request(Request::MacroCancel);
        assert!(session.frame().status.contains("Macro canceled"));
        assert!(!session.frame().replaying);
        assert!(session.editor.is_editing());
        assert_eq!(session.editor.cursor(), FileOffset::new(2));
        assert_eq!(
            session.editor.document().patches().unwrap()[0].bytes,
            &[254]
        );
        assert_eq!(session.editor.document().source().as_slice(), b"ABCD");
    }

    #[test]
    fn screen_download_encodes_the_saved_frame_without_touching_the_editor() {
        let source = [0x90, 0x03, 0x7f, b'A'];
        let mut session = Session::new(MemorySource::new(source.to_vec()));
        request(&mut session, r#"{"action":"resize","columns":28,"rows":2}"#);
        request(&mut session, r#"{"action":"mode","mode":"text"}"#);
        let before = session.frame();
        let generation = session.editor.document().generation();
        assert!(session.request_screen());
        request(&mut session, r#"{"action":"resize","columns":80,"rows":8}"#);

        let mut expected = b"\x90 \x7fA".to_vec();
        expected.extend([b' '; 23]);
        expected.extend_from_slice(b"\r\n");
        expected.extend([b' '; 27]);
        expected.extend_from_slice(b"\r\n");
        let visible_rows: Vec<String> = before
            .lines
            .iter()
            .map(|row| row.iter().skip(1).map(|cell| cell.text.as_str()).collect())
            .collect();
        let captured = serde_json::to_vec(&serde_json::json!({
            "columns": before.columns - 1,
            "rows": visible_rows,
        }))
        .unwrap();
        assert_eq!(encode_screen_snapshot(&captured).unwrap(), expected);
        assert!(encode_screen_snapshot(br#"{"columns":0,"rows":["test"]}"#).is_none());
        assert!(encode_screen_snapshot(br#"{"columns":240,"rows":[]}"#).is_none());
        assert_eq!(session.editor.document().generation(), generation);
        assert_eq!(session.editor.cursor(), FileOffset::new(0));
        assert!(!session.dirty());
    }

    #[test]
    fn shared_edit_snapshot_and_cancel_preserve_the_source() {
        let original = vec![0xeb, 3, 0x90, 0x90, 0x90, 0xc3, b'A', b'B', 0, 0x80];
        let mut session = Session::new(MemorySource::new(original.clone()));
        request(
            &mut session,
            r#"{"action":"resize","columns":80,"rows":22}"#,
        );
        let frame = session.frame();
        assert_eq!(frame.mode, "Hex");
        assert_eq!(frame.cursor, "0000000000000000");
        assert_eq!(frame.lines.len(), 22);
        assert!(frame.lines[0].iter().any(|cell| cell.text == "Ç"));

        assert!(session.export().is_err());
        request(&mut session, r#"{"action":"goto","input":"07"}"#);
        request(&mut session, r#"{"action":"begin"}"#);
        request(&mut session, r#"{"action":"key","input":"5"}"#);
        assert!(session.frame().dirty);
        assert!(session.low_nibble);
        assert!(!session.export().unwrap().is_empty());
        request(&mut session, r#"{"action":"key","input":"A"}"#);
        assert!(session.frame().dirty);

        request(&mut session, r#"{"action":"mode","mode":"text"}"#);
        assert!(session.frame().dirty);
        assert_eq!(session.frame().mode, "Hex");

        request(&mut session, r#"{"action":"undo"}"#);
        assert!(!session.export().unwrap().is_empty());
        request(&mut session, r#"{"action":"undo"}"#);
        assert!(session.export().unwrap().is_empty());
        request(&mut session, r#"{"action":"redo"}"#);
        request(&mut session, r#"{"action":"redo"}"#);
        let packed = session.export().unwrap();
        let mut expected = 7_u64.to_le_bytes().to_vec();
        expected.extend(1_u32.to_le_bytes());
        expected.push(b'Z');
        assert_eq!(packed, expected);
        assert!(session.frame().editing);
        request(&mut session, r#"{"action":"discard"}"#);
        let frame = session.frame();
        assert!(!frame.editing && !frame.dirty);
        let mut bytes = [0; 10];
        session
            .editor
            .document_mut()
            .read_at(FileOffset::new(0), &mut bytes)
            .unwrap();
        assert_eq!(bytes.as_slice(), original.as_slice());
    }

    #[test]
    fn named_browser_commands_validate_before_changing_the_transaction() {
        let mut session = Session::new(MemorySource::new(b"ABCD".to_vec()));
        request(&mut session, r#"{"action":"named","id":"edit.begin"}"#);
        request(&mut session, r#"{"action":"key","input":"A"}"#);
        let generation = session.editor.document().generation();
        assert!(session.dirty());
        assert!(session.low_nibble);

        for (input, expected) in [
            (
                r#"{"action":"named","id":"edit.delete-bytes","arguments":{"length":5}}"#,
                "exceeds document length",
            ),
            (r#"{"action":"named","id":"file.save"}"#, "download control"),
            (
                r#"{"action":"named","id":"edit.write-byte","arguments":{"byte":256}}"#,
                "expected u8",
            ),
        ] {
            request(&mut session, input);
            assert!(session.frame().status.contains(expected));
            assert!(session.low_nibble);
            assert_eq!(session.editor.cursor(), FileOffset::new(0));
            assert_eq!(session.editor.document().generation(), generation);
            assert!(session.dirty());
        }

        request(&mut session, r#"{"action":"discard"}"#);
        request(&mut session, r#"{"action":"named","id":"edit.begin"}"#);
        request(
            &mut session,
            r#"{"action":"named","id":"navigate.goto","arguments":{"offset":"0x1"}}"#,
        );
        request(
            &mut session,
            r#"{"action":"named","id":"edit.write-byte","arguments":{"byte":"0xFE"}}"#,
        );
        let mut patch = 1_u64.to_le_bytes().to_vec();
        patch.extend(1_u32.to_le_bytes());
        patch.push(0xfe);
        assert_eq!(session.export().unwrap(), patch);
        request(&mut session, r#"{"action":"undo"}"#);
        assert!(!session.dirty());
        request(&mut session, r#"{"action":"named","id":"edit.redo"}"#);
        assert_eq!(session.export().unwrap(), patch);
        assert_eq!(session.editor.document().source().as_slice(), b"ABCD");
    }

    #[test]
    fn named_hex_cells_replay_the_same_bytes_without_a_native_table() {
        let source = b"_A\x04B\x04";
        let mut session = Session::new(MemorySource::new(source.to_vec()));
        for action in [
            r#"{"action":"named","id":"edit.begin"}"#,
            r#"{"action":"named","id":"navigate.goto","arguments":{"offset":2}}"#,
            r#"{"action":"named","id":"edit.write-hex-word","arguments":{"odd":true,"value":88}}"#,
            r#"{"action":"named","id":"edit.write-hex-word","arguments":{"odd":true,"value":89}}"#,
        ] {
            request(&mut session, action);
        }
        assert_eq!(session.editor.cursor(), FileOffset::new(5));
        let mut bytes = [0; 5];
        session
            .editor
            .document_mut()
            .read_at(FileOffset::new(0), &mut bytes)
            .unwrap();
        assert_eq!(&bytes, b"_X\0Y\0");
        request(
            &mut session,
            r#"{"action":"named","id":"edit.append-hex-byte","arguments":{"byte":90}}"#,
        );
        assert_eq!(session.editor.document().len(), 6);
        request(
            &mut session,
            r#"{"action":"named","id":"edit.restore-byte"}"#,
        );
        assert_eq!(session.editor.document().len(), 5);
        request(
            &mut session,
            r#"{"action":"named","id":"edit.restore-hex-word","arguments":{"odd":true,"previous":false}}"#,
        );
        session
            .editor
            .document_mut()
            .read_at(FileOffset::new(0), &mut bytes)
            .unwrap();
        assert_eq!(&bytes, b"_X\0B\x04");
        request(&mut session, r#"{"action":"discard"}"#);
        assert_eq!(session.editor.document().source().as_slice(), source);
        assert!(!session.dirty());
    }

    #[test]
    fn named_xor_pattern_uses_the_portable_browser_transaction() {
        let mut session = Session::new(MemorySource::new(b"ABCD".to_vec()));
        request(&mut session, r#"{"action":"named","id":"edit.begin"}"#);
        request(
            &mut session,
            r#"{"action":"named","id":"edit.xor-pattern","arguments":{"pattern":[16,32]}}"#,
        );
        let mut patch = 0_u64.to_le_bytes().to_vec();
        patch.extend(2_u32.to_le_bytes());
        patch.extend([0x51, 0x62]);
        assert_eq!(session.export().unwrap(), patch);
        assert_eq!(session.editor.cursor(), FileOffset::new(2));
        assert_eq!(session.editor.document().source().as_slice(), b"ABCD");
        request(&mut session, r#"{"action":"undo"}"#);
        assert!(!session.dirty());
    }

    #[test]
    fn browser_thumb_decode_reports_unknown_context_and_renders_proven_it_conditions() {
        let mut bytes = vec![0; 0x400];
        bytes.extend_from_slice(&[0x08, 0xbf, 0x40, 0x1c, 0, 0xbf]); // it eq; addeq; nop
        let mut session = Session::new(MemorySource::new(bytes));
        request(
            &mut session,
            r#"{"action":"named","id":"analysis.set-architecture","arguments":{"mode":"thumb"}}"#,
        );
        request(&mut session, r#"{"action":"mode","mode":"decode"}"#);
        request(
            &mut session,
            r#"{"action":"named","id":"navigate.goto","arguments":{"offset":"0x402"}}"#,
        );
        let unknown = session.frame();
        assert_eq!(unknown.profile, "thumb");
        assert!(decode_rows(&unknown)[0].contains("IT? adds"));
        request(
            &mut session,
            r#"{"action":"named","id":"navigate.goto","arguments":{"offset":"0x400"}}"#,
        );
        let known = session.frame();
        assert!(
            known.lines[1]
                .iter()
                .any(|cell| cell.text.contains("addeq"))
        );
        assert!(!known.lines[1].iter().any(|cell| cell.text.contains("IT?")));
        assert!(!known.dirty);
    }

    #[test]
    fn cpu_catalog_keeps_browser_rows_and_profile_controls_in_sync() {
        let mut session = Session::new(MemorySource::new(vec![0xdc, 0xd1, 0xd9, 0x30, 0xdf]));
        request(
            &mut session,
            r#"{"action":"named","id":"analysis.set-architecture","arguments":{"mode":"x86-16"}}"#,
        );
        request(&mut session, r#"{"action":"mode","mode":"decode"}"#);
        request(&mut session, r#"{"action":"inspect","visible":true}"#);
        let token = session.frame().analysis.unwrap().token;
        request(
            &mut session,
            r#"{"action":"named","id":"analysis.set-cpu-profile","arguments":{"profile":"intel-x87"}}"#,
        );
        let frame = session.frame();
        let panel = frame.analysis.as_ref().unwrap();
        assert_ne!(panel.token, token);
        assert_eq!(frame.profile, "x86-16 intel-x87");
        assert_eq!(panel.cpu_profile.as_deref(), Some("intel-x87"));
        let rows = decode_rows(&frame);
        assert!(
            rows[0].ends_with("fcom st(1) ; Intel reserved alias"),
            "{rows:#?}"
        );
        assert!(rows[2].ends_with(" 00000004: DF #TRUNC"), "{rows:#?}");
        assert!(frame.branches.is_empty());
        request(
            &mut session,
            r#"{"action":"named","id":"analysis.set-cpu-profile","arguments":{"profile":"intel-90672"}}"#,
        );
        let frame = session.frame();
        let rows = decode_rows(&frame);
        assert!(rows[0].contains(" ; reserved x87"), "{rows:#?}");
        assert!(rows[1].ends_with(" ; real/v86 FDP risk"), "{rows:#?}");
        assert!(!frame.dirty);
        for (requested, shown) in [
            ("amd-x87", "amd-x87"),
            ("amd-800f12", "amd-800f12"),
            ("amd-f17-m31-s0", "amd-830f10"),
        ] {
            request(
                &mut session,
                &format!(
                    r#"{{"action":"named","id":"analysis.set-cpu-profile","arguments":{{"profile":"{requested}"}}}}"#
                ),
            );
            let frame = session.frame();
            assert_eq!(frame.profile, format!("x86-16 {shown}"));
            let rows = decode_rows(&frame);
            assert_eq!(frame.analysis.unwrap().cpu_profile.as_deref(), Some(shown));
            assert!(rows[0].contains(" ; AMD reserved x87"), "{rows:#?}");
            assert!(!rows[1].contains(" ; "), "{rows:#?}");
        }
        request(
            &mut session,
            r#"{"action":"named","id":"analysis.set-cpu-profile","arguments":{"profile":"amd-10800f12"}}"#,
        );
        assert_eq!(session.frame().profile, "x86-16 amd-830f10");
        request(
            &mut session,
            r#"{"action":"named","id":"analysis.set-cpu-profile","arguments":{"profile":null}}"#,
        );
        let frame = session.frame();
        assert_eq!(frame.profile, "x86-16");
        assert!(!decode_rows(&frame)[0].contains(" ; "));
    }

    #[test]
    fn browser_rows_use_the_shared_arm_core_profiles() {
        // IT EQ; LDREX.W r0, [r1]; BX LR, then the same bytes as A64 words.
        let mut session = Session::new(MemorySource::new(vec![
            0x08, 0xbf, 0x51, 0xe8, 0x00, 0x0f, 0x70, 0x47, 0x3f, 0x23, 0x03, 0xd5,
        ]));
        request(
            &mut session,
            r#"{"action":"named","id":"analysis.set-architecture","arguments":{"mode":"thumb"}}"#,
        );
        request(&mut session, r#"{"action":"mode","mode":"decode"}"#);
        let set = |session: &mut Session<MemorySource>, profile: &str| {
            request(
                session,
                &format!(
                    r#"{{"action":"named","id":"analysis.set-cpu-profile","arguments":{{"profile":{profile}}}}}"#
                ),
            );
        };
        set(&mut session, r#""cortex-a9-r2p0""#);
        let frame = session.frame();
        assert_eq!(frame.profile, "thumb cortex-a9-r2p0");
        let rows = decode_rows(&frame);
        assert!(
            rows[1].ends_with("ldrexeq r0,[r1] ; LDREXcc monitor risk"),
            "{rows:#?}"
        );
        set(&mut session, r#""cortex-a9-r3p0""#);
        assert!(!decode_rows(&session.frame())[1].contains(" ; "));
        // A Cortex-A9 profile does not describe A64 rows.
        request(
            &mut session,
            r#"{"action":"named","id":"analysis.set-architecture","arguments":{"mode":"aarch64"}}"#,
        );
        let frame = session.frame();
        assert_eq!(frame.profile, "aarch64");
        assert!(decode_rows(&frame)[2].contains("paciasp"));
        let text: String = frame
            .lines
            .iter()
            .flatten()
            .map(|span| span.text.as_str())
            .collect();
        assert!(
            !text.contains("risk") && !text.contains("NOP without"),
            "{text}"
        );
        set(&mut session, r#""cortex-a53-r0p4""#);
        let frame = session.frame();
        assert_eq!(frame.profile, "aarch64 cortex-a53-r0p4");
        assert!(decode_rows(&frame)[2].contains("paciasp ; NOP without PAuth"));
        set(&mut session, r#""cortex-a7-r0p0""#);
        assert_eq!(session.frame().profile, "aarch64 cortex-a53-r0p4");
        set(&mut session, "null");
        let frame = session.frame();
        assert_eq!(frame.profile, "aarch64");
        assert!(!frame.dirty);
    }

    #[test]
    fn browser_uses_the_shared_arm_revision_profile() {
        let mut session = Session::new(MemorySource::new(vec![
            0x08, 0xba, 0x41, 0xf2, 0x34, 0x20, 0x70, 0x47,
        ]));
        request(
            &mut session,
            r#"{"action":"named","id":"analysis.set-architecture","arguments":{"mode":"thumb"}}"#,
        );
        request(
            &mut session,
            r#"{"action":"named","id":"analysis.set-arm-revision","arguments":{"revision":"armv6"}}"#,
        );
        request(&mut session, r#"{"action":"mode","mode":"decode"}"#);
        let frame = session.frame();
        assert_eq!(frame.profile, "thumb armv6");
        assert!(
            frame.lines[1]
                .iter()
                .any(|cell| cell.text.contains("Thumb BL prefix without its suffix"))
        );
        assert!(frame.lines[2].iter().any(|cell| cell.text.contains("#034")));
        assert!(frame.lines[2].iter().all(|cell| !cell.text.contains("IT?")));
        assert!(!frame.dirty);
        request(
            &mut session,
            r#"{"action":"named","id":"analysis.set-arm-revision","arguments":{"revision":"armv6t2"}}"#,
        );
        let frame = session.frame();
        assert_eq!(frame.profile, "thumb armv6t2");
        assert!(frame.lines[1].iter().any(|cell| cell.text.contains("mov")));
        assert!(!frame.dirty);
    }

    #[test]
    fn browser_reference_progress_reports_metadata_before_scanning_and_clears_on_cancel() {
        let mut session = Session::new(MemorySource::new(reference_fixture::modern(6)));
        request(&mut session, r#"{"action":"mode","mode":"hex"}"#);
        session
            .dispatch(Command::GotoFileTarget(FileOffset::new(
                reference_fixture::CODE as u64,
            )))
            .unwrap();
        request(
            &mut session,
            r#"{"action":"named","id":"analysis.find-references"}"#,
        );
        request(&mut session, r#"{"action":"search_step"}"#);
        let frame = session.frame();
        assert!(frame.searching);
        assert!(
            frame.status.starts_with("Preparing references · "),
            "{}",
            frame.status
        );
        assert!(frame.status.ends_with("B read · Esc cancels"));
        request(&mut session, r#"{"action":"search_cancel"}"#);
        let frame = session.frame();
        assert!(!frame.searching);
        assert_eq!(frame.cursor, "0000000000000400");
        assert_eq!(frame.status, "Search canceled");

        request(
            &mut session,
            r#"{"action":"named","id":"analysis.reference-list"}"#,
        );
        request(&mut session, r#"{"action":"reference_step"}"#);
        let first = session.frame().reference_page.unwrap();
        assert_eq!(first.state, "scanning");
        let first_bytes = first.metadata_bytes_read.unwrap();
        assert!(first_bytes > 0);
        assert!(first.rows.is_empty());
        request(&mut session, r#"{"action":"reference_step"}"#);
        let next = session.frame().reference_page.unwrap();
        assert!(next.metadata_bytes_read.unwrap() > first_bytes);
        assert!(next.rows.is_empty());
        request(
            &mut session,
            r#"{"action":"named","id":"analysis.close-reference-list"}"#,
        );
        assert!(session.frame().reference_page.is_none());
        request(
            &mut session,
            r#"{"action":"named","id":"analysis.reference-list"}"#,
        );
        assert!(
            session
                .frame()
                .reference_page
                .unwrap()
                .metadata_bytes_read
                .is_none()
        );
    }

    #[test]
    fn browser_reference_query_applies_explicit_scope_stride_and_raw_candidate_policy() {
        let mut bytes = vec![0x90; 0x40];
        bytes[..5].copy_from_slice(&[0xe9, 0x1b, 0, 0, 0]); // jmp 0x20
        bytes[8..16].copy_from_slice(&0x20_u64.to_le_bytes());
        bytes[0x20] = 0xc3;
        let mut session = Session::new(MemorySource::new(bytes));
        request(
            &mut session,
            r#"{"action":"named","id":"analysis.set-architecture","arguments":{"mode":"x86-64"}}"#,
        );
        request(
            &mut session,
            r#"{"action":"named","id":"analysis.set-raw-base","arguments":{"address":"0"}}"#,
        );
        request(&mut session, r#"{"action":"mode","mode":"decode"}"#);
        request(&mut session, r#"{"action":"goto","input":"20"}"#);
        let cursor = session.editor.cursor();
        let generation = session.editor.document().generation();

        session.request(Request::ReferenceOpen {
            scope: "region".into(),
            bytewise: true,
            raw_pointers: false,
        });
        let rejected = session.frame();
        assert!(rejected.request_failed);
        assert!(rejected.status.contains("no file-backed region"));
        assert_eq!(session.editor.cursor(), cursor);
        assert_eq!(session.editor.document().generation(), generation);
        assert!(!session.editor.reference_bytewise());
        assert!(rejected.reference_page.is_none());

        session.request(Request::ReferenceOpen {
            scope: "selection".into(),
            bytewise: true,
            raw_pointers: true,
        });
        let rejected = session.frame();
        assert!(rejected.request_failed);
        assert!(rejected.status.contains("Complete the marked block first"));
        assert_eq!(session.editor.cursor(), cursor);
        assert!(!session.editor.reference_bytewise());

        session.request(Request::ReferenceOpen {
            scope: "image".into(),
            bytewise: true,
            raw_pointers: true,
        });
        for _ in 0..8 {
            if session
                .editor
                .reference_list()
                .is_some_and(|list| list.progress() != ReferenceListProgress::Scanning)
            {
                break;
            }
            session.request(Request::ReferenceStep);
        }
        let frame = session.frame();
        let page = frame.reference_page.unwrap();
        assert!(frame.reference_query.bytewise);
        assert!(frame.reference_query.raw_pointers_available);
        assert!(page.scope.contains("File 0..40"));
        assert!(page.scope.contains("1b"));
        assert!(page.classes.contains("raw pointer"));
        assert!(page.rows.iter().any(|row| row.offset == "0000000000000000"));
        assert!(page.rows.iter().any(|row| {
            row.offset == "0000000000000008" && row.kind == "Raw pointer candidate"
        }));
        assert_eq!(session.editor.cursor(), cursor);
        assert_eq!(session.editor.document().generation(), generation);
    }

    #[test]
    fn browser_marks_branches_outside_the_file_without_a_key() {
        // jmps +0x70 leaves the file; jmps +0 reaches the next byte.
        let mut session = Session::new(MemorySource::new(vec![0xeb, 0x70, 0xeb, 0, 0xc3]));
        request(
            &mut session,
            r#"{"action":"named","id":"analysis.set-architecture","arguments":{"mode":"x86-32"}}"#,
        );
        request(&mut session, r#"{"action":"mode","mode":"decode"}"#);
        let frame = session.frame();
        let rows = decode_rows(&frame);
        assert!(
            rows[0].ends_with("00000000: EB70 jmps 000000072 --X"),
            "{rows:#?}"
        );
        assert!(
            rows[1].ends_with("00000002: EB00 jmps 000000004 --↓1"),
            "{rows:#?}"
        );
        assert_eq!(frame.branches.len(), 1);
        assert_eq!(frame.branches[0].source, format!("{:016X}", 2));
    }

    #[test]
    fn browser_exposes_separate_checked_branch_destination_and_slot_actions() {
        const BASE: u64 = 0x1_0000_0000;
        let mut bytes = vec![0x90; 0x28];
        bytes[4..10].copy_from_slice(&[0xff, 0x15, 0x06, 0, 0, 0]); // call [rip+6]
        bytes[0x10..0x18].copy_from_slice(&(BASE + 0x20).to_le_bytes());
        bytes[0x20] = 0xc3;
        let mut session = Session::new(MemorySource::new(bytes));
        request(
            &mut session,
            r#"{"action":"named","id":"analysis.set-architecture","arguments":{"mode":"x86-64"}}"#,
        );
        request(
            &mut session,
            r#"{"action":"named","id":"analysis.set-raw-base","arguments":{"address":"0x100000000"}}"#,
        );
        request(&mut session, r#"{"action":"mode","mode":"decode"}"#);
        request(&mut session, r#"{"action":"goto","input":"4"}"#);
        let frame = session.frame();
        assert!(!frame.branches.is_empty(), "{:?}", frame.lines);
        let branch = &frame.branches[0];
        assert_eq!(
            (branch.number, branch.label, branch.source.as_str()),
            (1, '1', "0000000000000004")
        );
        assert_eq!(branch.slot.as_deref(), Some("0000000100000010 (8 bytes)"));
        assert_eq!(branch.target.as_deref(), Some("0000000100000020 (x86-64)"));
        assert!(branch.problem.is_none());
        // The row has a key for the code and one for the cell, and both are
        // actions of one entry.
        assert_eq!(frame.branches.len(), 1);
        let text = decode_rows(&frame);
        assert!(
            text.iter().any(|row| row.ends_with("--↓1 --↓2*")),
            "{text:#?}"
        );
        let code = |frame: &Frame| {
            let part = frame.code_row.iter().find(|(label, _)| *label == "Code");
            part.map(|(_, text)| text.clone())
        };
        let complete = code(&frame).unwrap();
        assert!(complete.starts_with("call q,["), "{complete}");
        assert!(complete.ends_with("--↓1 --↓2*"), "{complete}");
        session.request(Request::Follow { label: '2' });
        let cell = session.frame();
        assert_eq!(
            (cell.mode, cell.cursor.as_str()),
            ("Hex", "0000000000000010")
        );
        assert!(cell.code_row.is_empty());
        session.request(Request::ReturnBranch);
        assert_eq!(session.frame().cursor, "0000000000000004");

        request(
            &mut session,
            r#"{"action":"named","id":"navigate.open-branch-slot","arguments":{"index":1}}"#,
        );
        let slot = session.frame();
        assert_eq!(
            (slot.mode, slot.cursor.as_str()),
            ("Hex", "0000000000000010")
        );
        request(&mut session, r#"{"action":"named","id":"navigate.return"}"#);
        let origin = session.frame();
        assert_eq!(
            (origin.mode, origin.cursor.as_str()),
            ("Decode", "0000000000000004")
        );
        request(
            &mut session,
            r#"{"action":"named","id":"navigate.follow-branch","arguments":{"index":1}}"#,
        );
        let target = session.frame();
        assert_eq!(
            (target.mode, target.cursor.as_str()),
            ("Decode", "0000000000000020")
        );
        request(&mut session, r#"{"action":"named","id":"navigate.return"}"#);
        let returned = session.frame();
        assert_eq!(
            (returned.mode, returned.cursor.as_str()),
            ("Decode", "0000000000000004")
        );
        assert!(!returned.dirty);
    }

    #[test]
    fn decode_up_uses_the_rendered_row_count_at_the_top_of_the_browser_view() {
        let mut session = Session::new(MemorySource::new([0xcd, 0x21].repeat(900)));
        request(
            &mut session,
            r#"{"action":"resize","columns":120,"rows":28}"#,
        );
        request(&mut session, r#"{"action":"mode","mode":"decode"}"#);
        request(&mut session, r#"{"action":"goto","input":"6D1"}"#);
        let before = session.frame();
        assert_eq!(before.cursor, "00000000000006D1");
        assert!(before.lines[0][1].text.contains("000006D1:"));
        request(
            &mut session,
            r#"{"action":"move","direction":-1,"row":true,"page":false}"#,
        );
        let after = session.frame();
        assert_eq!(after.cursor, "00000000000006CF");
        assert!(after.lines[0][1].text.contains("000006CF:"));
        assert_eq!(after.lines[1][1].text, before.lines[0][1].text);
        assert!(!after.dirty);
    }

    #[test]
    fn browser_assembly_uses_the_shared_instruction_span() {
        let mut session = Session::new(MemorySource::new(vec![0xeb, 0x03, 0x90, 0x90, 0x90, 0xc3]));
        request(&mut session, r#"{"action":"mode","mode":"decode"}"#);
        assert_eq!(session.frame().mode, "Decode");
        request(&mut session, r#"{"action":"begin"}"#);
        request(&mut session, r#"{"action":"assembly","input":"nop"}"#);
        let mut bytes = [0; 6];
        session
            .editor
            .document_mut()
            .read_at(FileOffset::new(0), &mut bytes)
            .unwrap();
        assert_eq!(bytes, [0x90, 0x03, 0x90, 0x90, 0x90, 0xc3]);
        request(&mut session, r#"{"action":"undo"}"#);
        assert!(!session.frame().dirty);
    }

    #[test]
    fn browser_keeps_the_stored_bytes_of_an_unchanged_assembler_text() {
        for (mode, original) in [
            ("x86-64", &[0x66, 0x83, 0xc0, 0xf0, 0xc3][..]),
            ("x86-64", &[0xf2, 0xe8, 0, 1, 0, 0, 0x48, 0x89, 0xc3, 0xc3]),
            ("x86-64", &[0x0f, 0x1f, 0x44, 0, 0, 0xc3]),
            ("x86-64", &[0xf3, 0x0f, 0x1e, 0xfa, 0xc3]),
            ("aarch64", &[0x20, 0x30, 0x02, 0x8b]),
            ("x86-64", &[0x48, 0x83, 0xe4, 0xf0, 0xc3, 0x90, 0x90]),
            ("x86-32", &[0xcc, 0x55, 0x8b, 0xec]),
            ("x86-32", &[0x6a, 0xf0, 0xe8, 0, 0, 0, 0]),
        ] {
            let mut session = Session::new(MemorySource::new(original.to_vec()));
            request(&mut session, r#"{"action":"mode","mode":"decode"}"#);
            let architecture = serde_json::json!({
                "action": "named",
                "id": "analysis.set-architecture",
                "arguments": {"mode": mode},
            });
            request(&mut session, &architecture.to_string());
            request(&mut session, r#"{"action":"begin"}"#);
            request(&mut session, r#"{"action":"assembly_seed","ticket":1}"#);
            let source = session.frame().assembly_seed.unwrap().source;
            let review = serde_json::json!({
                "action": "assembly_review",
                "ticket": 2,
                "input": source,
                "candidate": 0,
                "pad": false,
            });
            request(&mut session, &review.to_string());
            let review = session.frame().assembly_review.unwrap();
            assert_eq!(review.following, 0, "{source}");
            request(&mut session, r#"{"action":"assembly_apply","ticket":2}"#);
            assert!(!session.frame().dirty, "{source}");
            let mut bytes = vec![0; original.len()];
            session
                .editor
                .document_mut()
                .read_at(FileOffset::new(0), &mut bytes)
                .unwrap();
            assert_eq!(bytes, original, "{source}");
            assert_ne!(session.editor.cursor(), FileOffset::new(0), "{source}");
        }
    }

    #[test]
    fn browser_reviews_exact_bytes_before_one_confirmed_overwrite() {
        let original = [0xeb, 0x03, 0xcc, 0xc3, 0x90, 0xc3];
        let mut session = Session::new(MemorySource::new(original.to_vec()));
        request(&mut session, r#"{"action":"mode","mode":"decode"}"#);
        request(&mut session, r#"{"action":"begin"}"#);
        request(
            &mut session,
            r#"{"action":"assembly_review","ticket":1,"input":"nop","candidate":0,"pad":false}"#,
        );
        let frame = session.frame();
        assert_eq!(
            frame.assembly_review.unwrap().comparison.as_deref(),
            Some("Before\nEB 03\nAfter\n90 03")
        );
        assert!(!frame.dirty);
        request(&mut session, r#"{"action":"assembly_cancel"}"#);
        request(&mut session, r#"{"action":"assembly_apply","ticket":1}"#);
        assert!(!session.frame().dirty);

        request(
            &mut session,
            r#"{"action":"assembly_review","ticket":2,"input":"nop","candidate":2,"pad":false}"#,
        );
        let frame = session.frame();
        assert!(!frame.dirty);
        let review = frame.assembly_review.unwrap();
        assert_eq!(
            review.comparison.as_deref(),
            Some("Before\nEB 03 CC\nAfter\n0F 1F 00")
        );
        assert_eq!(review.following, 1);
        request(
            &mut session,
            r#"{"action":"assembly_review","ticket":3,"input":"nop","candidate":2,"span":4,"pad":true}"#,
        );
        let frame = session.frame();
        assert_eq!(
            frame.assembly_review.unwrap().comparison.as_deref(),
            Some("Before\nEB 03 CC C3\nAfter\n0F 1F 00 90")
        );
        assert!(!frame.dirty);
        request(&mut session, r#"{"action":"assembly_apply","ticket":2}"#);
        assert!(!session.frame().dirty);
        request(&mut session, r#"{"action":"assembly_apply","ticket":3}"#);
        let frame = session.frame();
        let review = frame.assembly_review.unwrap();
        assert!(review.applied && review.more);
        assert_eq!(frame.cursor, "0000000000000004");

        let read = |session: &mut Session<MemorySource>| {
            let mut bytes = [0; 6];
            session
                .editor
                .document_mut()
                .read_at(FileOffset::new(0), &mut bytes)
                .unwrap();
            bytes
        };
        assert_eq!(read(&mut session), [0x0f, 0x1f, 0, 0x90, 0x90, 0xc3]);
        request(&mut session, r#"{"action":"undo"}"#);
        assert_eq!(read(&mut session), original);
        assert!(!session.frame().dirty);
        request(&mut session, r#"{"action":"redo"}"#);
        assert_eq!(read(&mut session), [0x0f, 0x1f, 0, 0x90, 0x90, 0xc3]);
    }

    #[test]
    fn digits_overwrite_bytes_in_a_decode_edit() {
        let original = [0xb8, 1, 2, 3, 4, 0xc3, 0x90, 0x90];
        let mut session = Session::new(MemorySource::new(original.to_vec()));
        request(
            &mut session,
            r#"{"action":"resize","columns":120,"rows":4}"#,
        );
        request(
            &mut session,
            r#"{"action":"named","id":"analysis.set-architecture","arguments":{"mode":"x86-32"}}"#,
        );
        request(&mut session, r#"{"action":"mode","mode":"decode"}"#);
        request(&mut session, r#"{"action":"key","input":"9"}"#);
        assert!(!session.frame().dirty);
        request(&mut session, r#"{"action":"begin"}"#);

        let row = |session: &mut Session<MemorySource>, index: usize| {
            let frame = session.frame();
            let cells = &frame.lines[index];
            let text: String = cells.iter().map(|cell| cell.text.as_str()).collect();
            let caret: String = cells
                .iter()
                .filter(|cell| matches!(cell.style, Style::Caret))
                .map(|cell| cell.text.as_str())
                .collect();
            (text, caret)
        };
        let (text, caret) = row(&mut session, 0);
        assert!(text.contains(" 00000000: B801020304 "), "{text}");
        assert_eq!(caret, "B");

        // One digit changes half of the byte and keeps the cursor there.
        request(&mut session, r#"{"action":"key","input":"9"}"#);
        let frame = session.frame();
        assert!(frame.dirty && frame.low_nibble);
        assert_eq!(frame.cursor, "0000000000000000");
        let (text, caret) = row(&mut session, 0);
        assert!(text.contains(" 00000000: 98 "), "{text}");
        assert_eq!(caret, "8");
        request(&mut session, r#"{"action":"key","input":"x"}"#);
        request(&mut session, r#"{"action":"key","input":"0"}"#);

        // The page stays, so the result is visible above the cursor.
        assert_eq!(session.frame().cursor, "0000000000000001");
        assert!(row(&mut session, 0).0.contains(" 00000000: 90 "));
        let (text, caret) = row(&mut session, 1);
        assert!(text.contains(" 00000001: 0102 "), "{text}");
        assert_eq!(caret, "0");

        // Left and Right go by bytes, Up and Down go by instructions.
        request(
            &mut session,
            r#"{"action":"move","direction":1,"row":false,"page":false}"#,
        );
        assert_eq!(session.frame().cursor, "0000000000000002");
        assert_eq!(row(&mut session, 1).1, "0");
        request(
            &mut session,
            r#"{"action":"move","direction":1,"row":true,"page":false}"#,
        );
        assert_eq!(session.frame().cursor, "0000000000000003");
        for expected in ["0000000000000001", "0000000000000000"] {
            request(
                &mut session,
                r#"{"action":"move","direction":-1,"row":true,"page":false}"#,
            );
            assert_eq!(session.frame().cursor, expected);
        }
        // An instruction written inside a row becomes the first row.
        request(&mut session, r#"{"action":"goto","input":"2"}"#);
        assert!(row(&mut session, 1).0.contains(" 00000001: 0102 "));
        request(
            &mut session,
            r#"{"action":"assembly_review","ticket":1,"input":"nop","candidate":0,"pad":false}"#,
        );
        request(&mut session, r#"{"action":"assembly_apply","ticket":1}"#);
        request(&mut session, r#"{"action":"assembly_cancel"}"#);
        assert!(row(&mut session, 0).0.contains(" 00000002: 90 "));
        assert_eq!(session.frame().cursor, "0000000000000003");

        // No instruction follows one that ends with the file.
        request(&mut session, r#"{"action":"goto","input":"7"}"#);
        request(
            &mut session,
            r#"{"action":"assembly_review","ticket":2,"input":"int3","candidate":0,"pad":false}"#,
        );
        request(&mut session, r#"{"action":"assembly_apply","ticket":2}"#);
        let review = session.frame().assembly_review.unwrap();
        assert!(review.applied && !review.more);
        request(&mut session, r#"{"action":"assembly_cancel"}"#);

        for _ in 0..4 {
            request(&mut session, r#"{"action":"undo"}"#);
        }
        assert!(!session.frame().dirty);
        request(&mut session, r#"{"action":"goto","input":"0"}"#);
        assert!(row(&mut session, 0).0.contains(" 00000000: B801020304 "));
    }

    /// The text of each row, and the part of it under the caret.
    fn decode_edit(session: &mut Session<MemorySource>) -> (Vec<String>, String) {
        let frame = session.frame();
        let text = |cells: &[Cell], caret: bool| -> String {
            cells
                .iter()
                .filter(|cell| !caret || matches!(cell.style, Style::Caret))
                .map(|cell| cell.text.as_str())
                .collect()
        };
        (
            frame.lines.iter().map(|line| text(line, false)).collect(),
            frame.lines.iter().map(|line| text(line, true)).collect(),
        )
    }

    /// Hex keeps its character column for its next edit. Decode has none.
    #[test]
    fn a_hex_edit_of_characters_does_not_change_a_decode_edit() {
        let mut session = Session::new(MemorySource::new(vec![0xb8, 1, 2, 3, 4, 0xc3, 0x90, 0x90]));
        for input in [
            r#"{"action":"resize","columns":120,"rows":6}"#,
            r#"{"action":"mode","mode":"hex"}"#,
            r#"{"action":"begin"}"#,
            r#"{"action":"input_column"}"#,
        ] {
            request(&mut session, input);
        }
        assert!(session.frame().ascii_input);
        for input in [
            r#"{"action":"discard"}"#,
            r#"{"action":"mode","mode":"decode"}"#,
            r#"{"action":"begin"}"#,
        ] {
            request(&mut session, input);
        }
        assert!(!session.frame().ascii_input);
        assert_eq!(decode_edit(&mut session).1, "B");
        request(&mut session, r#"{"action":"input_nibble","low":true}"#);
        assert!(session.frame().low_nibble);
        assert_eq!(decode_edit(&mut session).1, "8");

        // `b9f`: Backspace takes the F back and keeps the first byte.
        request(&mut session, r#"{"action":"input_nibble","low":false}"#);
        for digit in ["b", "9", "f"] {
            request(
                &mut session,
                &format!(r#"{{"action":"key","input":"{digit}"}}"#),
            );
        }
        request(&mut session, r#"{"action":"restore_previous"}"#);
        let mut bytes = [0; 8];
        session
            .editor
            .document_mut()
            .read_at(FileOffset::new(0), &mut bytes)
            .unwrap();
        assert_eq!(bytes, [0xb9, 1, 2, 3, 4, 0xc3, 0x90, 0x90]);

        for input in [
            r#"{"action":"discard"}"#,
            r#"{"action":"mode","mode":"hex"}"#,
            r#"{"action":"begin"}"#,
        ] {
            request(&mut session, input);
        }
        assert!(session.frame().ascii_input);
    }

    #[test]
    fn a_decode_edit_keeps_its_rows_after_the_last_byte() {
        // A short file, and one with more rows than the page.
        for (bytes, first) in [
            (vec![0x40, 0x41, 0x40, 0xc3], 0),
            (
                [[0x40, 0x41].repeat(31), vec![0x40, 0xc3]].concat(),
                // The page has five instructions and the empty row.
                0x3b,
            ),
        ] {
            let length = bytes.len() as u64;
            let mut session = Session::new(MemorySource::new(bytes));
            for input in [
                r#"{"action":"resize","columns":120,"rows":6}"#,
                r#"{"action":"mode","mode":"decode"}"#,
                r#"{"action":"begin"}"#,
            ] {
                request(&mut session, input);
            }
            while session.editor.cursor().get() + 1 < length {
                // The page of a move is the one that was drawn before it.
                decode_edit(&mut session);
                request(
                    &mut session,
                    r#"{"action":"move","direction":1,"row":true,"page":false}"#,
                );
            }
            let last = format!(" {:08X}: C3", length - 1);
            assert!(
                decode_edit(&mut session)
                    .0
                    .iter()
                    .any(|row| row.contains(&last))
            );
            request(&mut session, r#"{"action":"key","input":"c"}"#);
            request(&mut session, r#"{"action":"key","input":"c"}"#);
            let end = format!("{length:016X}");
            assert_eq!(session.frame().cursor, end);
            let (rows, caret) = decode_edit(&mut session);
            assert!(rows[0].contains(&format!(" {first:08X}: ")), "{rows:#?}");
            assert!(rows.len() <= 6, "{rows:#?}");
            // A short page has blank rows after the end of the file.
            let changed = format!(" {:08X}: CC ", length - 1);
            let index = rows
                .iter()
                .position(|row| row.contains(&changed))
                .unwrap_or_else(|| panic!("{rows:#?}"));
            let empty = &rows[index + 1];
            // The rest of the row has only the position bar.
            let (address, rest) = empty.split_once(':').unwrap();
            assert!(address.ends_with(&format!(" {length:08X}")), "{empty}");
            assert!(!rest.contains(char::is_alphanumeric), "{empty}");
            assert_eq!(caret, " ");

            // Up goes to the changed row, and the page stays.
            request(
                &mut session,
                r#"{"action":"move","direction":-1,"row":true,"page":false}"#,
            );
            assert_eq!(session.editor.cursor().get(), length - 1);
            let (rows, caret) = decode_edit(&mut session);
            assert!(rows[0].contains(&format!(" {first:08X}: ")), "{rows:#?}");
            assert_eq!(caret, "C");
        }
    }

    /// The logical bytes of the document.
    fn bytes(session: &mut Session<MemorySource>) -> Vec<u8> {
        let document = session.editor.document_mut();
        let mut bytes = vec![0; document.len() as usize];
        document.read_at(FileOffset::new(0), &mut bytes).unwrap();
        bytes
    }

    fn type_keys(session: &mut Session<MemorySource>, keys: &str) {
        for key in keys.chars() {
            request(session, &format!(r#"{{"action":"key","input":"{key}"}}"#));
        }
    }

    #[test]
    fn digits_after_the_last_byte_append_bytes() {
        for mode in ["hex", "decode"] {
            let mut session = Session::new(MemorySource::new(vec![0x40, 0x41]));
            for input in [
                r#"{"action":"resize","columns":120,"rows":6}"#,
                &format!(r#"{{"action":"mode","mode":"{mode}"}}"#),
                r#"{"action":"begin"}"#,
            ] {
                request(&mut session, input);
            }
            type_keys(&mut session, "4243");
            assert_eq!(session.frame().cursor, "0000000000000002");
            type_keys(&mut session, "x5");
            assert_eq!(bytes(&mut session), [0x42, 0x43, 0x50], "{mode}");
            assert_eq!(session.frame().cursor, "0000000000000002");
            assert!(session.frame().low_nibble);
            type_keys(&mut session, "16");
            assert_eq!(bytes(&mut session), [0x42, 0x43, 0x51, 0x60], "{mode}");
            for expected in [&[0x42, 0x43, 0x51][..], &[0x42, 0x43, 0x50], &[0x42, 0x43]] {
                request(&mut session, r#"{"action":"undo"}"#);
                assert_eq!(bytes(&mut session), expected, "{mode}");
            }
            request(&mut session, r#"{"action":"discard"}"#);
            assert_eq!(bytes(&mut session), [0x40, 0x41], "{mode}");
        }

        // The character column of Hex.
        let mut session = Session::new(MemorySource::new(vec![0x40]));
        for input in [
            r#"{"action":"mode","mode":"hex"}"#,
            r#"{"action":"begin"}"#,
            r#"{"action":"input_column"}"#,
        ] {
            request(&mut session, input);
        }
        type_keys(&mut session, "AbC");
        assert_eq!(bytes(&mut session), b"AbC");
        assert_eq!(session.frame().cursor, "0000000000000003");
    }

    #[test]
    fn digits_insert_one_byte_in_insert_mode() {
        let mut session = Session::new(MemorySource::new(vec![0x40, 0x4f]));
        for input in [
            r#"{"action":"mode","mode":"hex"}"#,
            r#"{"action":"begin"}"#,
            r#"{"action":"named","id":"edit.toggle-insert"}"#,
        ] {
            request(&mut session, input);
        }
        type_keys(&mut session, "1234");
        assert_eq!(bytes(&mut session), [0x12, 0x34, 0x40, 0x4f]);
        for _ in 0..2 {
            request(
                &mut session,
                r#"{"action":"move","direction":1,"row":false,"page":false}"#,
            );
        }
        type_keys(&mut session, "56");
        assert_eq!(bytes(&mut session), [0x12, 0x34, 0x40, 0x4f, 0x56]);
    }

    #[test]
    fn a_decode_edit_scrolls_by_one_row_and_follows_a_distant_cursor() {
        let mut session = Session::new(MemorySource::new([0x40, 0x41].repeat(32)));
        request(
            &mut session,
            r#"{"action":"resize","columns":120,"rows":4}"#,
        );
        request(&mut session, r#"{"action":"mode","mode":"decode"}"#);
        request(&mut session, r#"{"action":"begin"}"#);
        let rows = session.frame().lines.len() as u64;
        let first = |session: &mut Session<MemorySource>| {
            let text: String = session.frame().lines[0]
                .iter()
                .map(|cell| cell.text.as_str())
                .collect();
            let address = text.split(':').next().unwrap();
            u64::from_str_radix(&address[address.len() - 8..], 16).unwrap()
        };
        for step in 1..rows + 3 {
            request(
                &mut session,
                r#"{"action":"move","direction":1,"row":true,"page":false}"#,
            );
            assert_eq!(
                first(&mut session),
                (step + 1).saturating_sub(rows),
                "{step}"
            );
        }
        request(&mut session, r#"{"action":"goto","input":"30"}"#);
        assert_eq!(first(&mut session), 0x30);
        request(
            &mut session,
            r#"{"action":"move","direction":-1,"row":true,"page":false}"#,
        );
        assert_eq!(first(&mut session), 0x2f);
    }

    #[test]
    fn browser_rejects_an_assembly_review_after_the_cursor_moves() {
        let mut session = Session::new(MemorySource::new(vec![0x90, 0x90, 0xc3]));
        request(&mut session, r#"{"action":"mode","mode":"decode"}"#);
        request(&mut session, r#"{"action":"begin"}"#);
        request(
            &mut session,
            r#"{"action":"assembly_review","ticket":1,"input":"ret","candidate":0,"pad":false}"#,
        );
        assert!(
            session
                .frame()
                .assembly_review
                .unwrap()
                .comparison
                .is_some()
        );
        request(&mut session, r#"{"action":"goto","input":"1"}"#);
        assert_eq!(session.frame().cursor, "0000000000000001");
        request(&mut session, r#"{"action":"assembly_apply","ticket":1}"#);
        let frame = session.frame();
        assert!(!frame.dirty);
        assert!(
            frame
                .assembly_review
                .unwrap()
                .error
                .unwrap()
                .contains("stale")
        );
    }

    #[test]
    fn browser_reviews_only_aligned_aarch64_nop_padding() {
        let original = [
            0xc0, 3, 0x5f, 0xd6, 0xc0, 3, 0x5f, 0xd6, 0xe0, 3, 0x1f, 0xaa,
        ];
        let mut session = Session::new(MemorySource::new(original.to_vec()));
        request(
            &mut session,
            r#"{"action":"named","id":"analysis.set-architecture","arguments":{"mode":"aarch64"}}"#,
        );
        request(&mut session, r#"{"action":"mode","mode":"decode"}"#);
        request(&mut session, r#"{"action":"begin"}"#);
        request(
            &mut session,
            r#"{"action":"assembly_review","ticket":1,"input":"b 8","candidate":0,"span":7,"pad":true}"#,
        );
        let view = session.frame().assembly_review.unwrap();
        assert!(view.comparison.is_none());
        assert!(view.error.unwrap().contains("four-byte-aligned"));

        request(
            &mut session,
            r#"{"action":"assembly_review","ticket":2,"input":"b 8","candidate":0,"span":8,"pad":true}"#,
        );
        let frame = session.frame();
        assert_eq!(
            frame.assembly_review.unwrap().comparison.as_deref(),
            Some("Before\nC0 03 5F D6 C0 03 5F D6\nAfter\n02 00 00 14 1F 20 03 D5")
        );
        assert!(!frame.dirty);
        request(&mut session, r#"{"action":"assembly_apply","ticket":2}"#);
        let mut bytes = [0; 12];
        session
            .editor
            .document_mut()
            .read_at(FileOffset::new(0), &mut bytes)
            .unwrap();
        assert_eq!(
            bytes,
            [2, 0, 0, 0x14, 0x1f, 0x20, 3, 0xd5, 0xe0, 3, 0x1f, 0xaa]
        );
    }

    #[test]
    fn h19_browser_masks_repeat_the_exact_span_and_retain_it_after_cancel() {
        let bytes: Vec<u8> = serde_json::from_str(include_str!(
            "../../../tests/fixtures/h19-instruction-masks.json"
        ))
        .unwrap();
        let mut session = Session::new(MemorySource::new(bytes.clone()));
        request(
            &mut session,
            r#"{"action":"instruction_search","input":"*ret*"}"#,
        );
        for (start, width) in [(1, 1), (3, 3), (7, 1), (9, 3), (13, 1), (15, 1)] {
            if start != 1 {
                request(&mut session, r#"{"action":"search_repeat"}"#);
            }
            request(&mut session, r#"{"action":"search_step"}"#);
            assert_eq!(session.frame().cursor, format!("{start:016X}"));
            assert_eq!(session.editor.last_search_match().unwrap().len, width);
            if start == 3 {
                request(
                    &mut session,
                    r#"{"action":"instruction_search","input":"*mov*"}"#,
                );
                request(&mut session, r#"{"action":"search_cancel"}"#);
                assert_eq!(session.frame().status, "Search canceled");
            }
        }
        let status = session.frame().status;
        request(&mut session, r#"{"action":"search_repeat"}"#);
        assert!(!session.editor.is_searching());
        assert_eq!(session.frame().status, status);
        assert_eq!(session.frame().cursor, "000000000000000F");
        assert_eq!(session.editor.last_search_match().unwrap().len, 1);
        request(
            &mut session,
            r#"{"action":"instruction_search","input":"nop/ret*","backward":true}"#,
        );
        request(&mut session, r#"{"action":"search_step"}"#);
        assert_eq!(session.frame().cursor, "000000000000000E");
        assert_eq!(session.editor.last_search_match().unwrap().len, 2);
        assert!(!session.frame().dirty);
        let mut actual = vec![0; bytes.len()];
        assert_eq!(session.editor.document().len(), bytes.len() as u64);
        session
            .editor
            .document_mut()
            .read_at(FileOffset::new(0), &mut actual)
            .unwrap();
        assert_eq!(actual, bytes);
    }

    #[test]
    fn browser_instruction_search_keeps_slash_sequence_and_relative_semantics() {
        use hiewbie_core::formats::{Endian, VirtualAddress};
        use hiewbie_core::instructions::DecodeMode;

        let branch = |address| {
            hiewbie_core::assembly::assemble(
                "jmp 10",
                DecodeMode::X86_32,
                Endian::Little,
                VirtualAddress::new(address),
                |_| None,
            )
            .unwrap()
            .remove(0)
        };
        let first = branch(0);
        let second = branch(8);
        assert_ne!(first, second);
        let mut bytes = first;
        bytes.push(0x90);
        bytes.resize(8, 0x90);
        bytes.extend(second);
        bytes.push(0x90);
        let mut session = Session::new(MemorySource::new(bytes));

        request(
            &mut session,
            r#"{"action":"instruction_search","input":"jmp 10 / nop"}"#,
        );
        assert_eq!(
            session.frame().status,
            "Searching instructions · Esc cancels"
        );
        request(&mut session, r#"{"action":"search_step"}"#);
        assert_eq!(session.frame().cursor, "0000000000000000");
        assert_eq!(session.frame().status, "Match at 0000000000000000");
        request(
            &mut session,
            r#"{"action":"instruction_search","input":"int3"}"#,
        );
        request(&mut session, r#"{"action":"search_cancel"}"#);
        assert_eq!(session.frame().status, "Search canceled");
        request(&mut session, r#"{"action":"search_repeat"}"#);
        assert!(session.frame().searching);
        request(&mut session, r#"{"action":"search_step"}"#);
        assert_eq!(session.frame().cursor, "0000000000000008");
        assert_eq!(session.frame().status, "Match at 0000000000000008");
        assert!(!session.frame().dirty);
    }

    #[test]
    fn browser_instruction_block_requires_a_complete_mark_and_retains_its_edges() {
        let bytes: Vec<u8> =
            serde_json::from_str(include_str!("../../../tests/fixtures/h19-search.json")).unwrap();
        let scoped = r#"{"action":"instruction_search","input":"mov al,cl","block":true}"#;
        for (end, backward_hit) in [(41, 40), (40, 20)] {
            let mut session = Session::new(MemorySource::new(bytes.clone()));
            request(
                &mut session,
                r#"{"action":"instruction_search","input":"mov al,cl"}"#,
            );
            request(&mut session, r#"{"action":"search_step"}"#);
            assert_eq!(session.editor.cursor(), FileOffset::new(8));
            for marked in [false, true] {
                if marked {
                    session
                        .dispatch(Command::Goto(FileOffset::new(20)))
                        .unwrap();
                    session.dispatch(Command::ToggleBlock).unwrap();
                }
                request(&mut session, scoped);
                assert!(session.frame().status.contains("Mark a block with * first"));
                assert!(!session.frame().searching);
                assert_eq!(session.editor.last_search_hit(), Some(FileOffset::new(8)));
            }
            session
                .dispatch(Command::Goto(FileOffset::new(end)))
                .unwrap();
            session.dispatch(Command::ToggleBlock).unwrap();
            session.dispatch(Command::Goto(FileOffset::new(0))).unwrap();
            request(&mut session, scoped);
            request(&mut session, r#"{"action":"search_step"}"#);
            assert_eq!(session.editor.cursor(), FileOffset::new(20));
            assert!(session.editor.search_uses_block());
            session
                .dispatch(Command::Goto(FileOffset::new(127)))
                .unwrap();
            request(
                &mut session,
                r#"{"action":"instruction_search","input":"mov al,cl","backward":true,"block":true}"#,
            );
            request(&mut session, r#"{"action":"search_step"}"#);
            assert_eq!(session.editor.cursor(), FileOffset::new(backward_hit));
            session.dispatch(Command::ToggleBlock).unwrap();
            request(&mut session, r#"{"action":"search_repeat"}"#);
            request(&mut session, r#"{"action":"search_step"}"#);
            assert_eq!(session.editor.cursor(), FileOffset::new(20));
            assert!(session.editor.search_uses_block());
            assert!(!session.frame().dirty);
        }
    }

    #[test]
    fn browser_other_keeps_scoped_repeat_and_cancel_preserves_search_state() {
        let bytes = b"AAAABAAACCCAAA";
        let mut session = Session::new(MemorySource::new(bytes.to_vec()));
        request(&mut session, r#"{"action":"mode","mode":"hex"}"#);
        session.dispatch(Command::Goto(FileOffset::new(5))).unwrap();
        session.dispatch(Command::ToggleBlock).unwrap();
        session.dispatch(Command::Goto(FileOffset::new(7))).unwrap();
        session.dispatch(Command::ToggleBlock).unwrap();
        session.dispatch(Command::Goto(FileOffset::new(5))).unwrap();
        request(
            &mut session,
            r#"{"action":"search","input":"41","hex":true,"backward":false,"block":true}"#,
        );
        request(&mut session, r#"{"action":"search_step"}"#);
        let pattern = session.editor.highlighted_search_match();
        let origin = session.frame().cursor;
        request(&mut session, r#"{"action":"search_different_byte"}"#);
        assert!(session.frame().searching);
        request(&mut session, r#"{"action":"search_cancel"}"#);
        assert_eq!(session.frame().cursor, origin);
        assert_eq!(session.editor.highlighted_search_match(), pattern);

        assert!(pattern.is_some());
        request(&mut session, r#"{"action":"search_different_byte"}"#);
        request(&mut session, r#"{"action":"search_step"}"#);
        assert_eq!(session.frame().status, "Different byte at 0000000000000008");
        assert!(session.editor.search_uses_block());
        assert!(session.editor.highlighted_search_match().is_none());
        request(&mut session, r#"{"action":"named","id":"navigate.return"}"#);
        assert_eq!(session.frame().cursor, origin);
        request(&mut session, r#"{"action":"search_repeat"}"#);
        request(&mut session, r#"{"action":"search_step"}"#);
        assert_eq!(session.frame().status, "Match at 0000000000000006");
        request(&mut session, r#"{"action":"search_reverse"}"#);
        request(&mut session, r#"{"action":"search_different_byte"}"#);
        request(&mut session, r#"{"action":"search_step"}"#);
        assert_eq!(session.frame().status, "Different byte at 0000000000000004");
        assert!(!session.frame().dirty);
    }

    #[test]
    fn browser_other_reports_boundaries_without_moving_from_a_zero_miss() {
        let mut session = Session::new(MemorySource::new(b"A\0\0\0".to_vec()));
        request(&mut session, r#"{"action":"mode","mode":"hex"}"#);
        session.dispatch(Command::Goto(FileOffset::new(2))).unwrap();
        let origin = session.frame().cursor;
        request(&mut session, r#"{"action":"search_different_byte"}"#);
        request(&mut session, r#"{"action":"search_step"}"#);
        assert_eq!(
            session.frame().status,
            "No different byte found · EOF 0000000000000004"
        );
        assert_eq!(session.frame().cursor, origin);

        request(&mut session, r#"{"action":"search_reverse"}"#);
        session.dispatch(Command::Goto(FileOffset::new(0))).unwrap();
        request(&mut session, r#"{"action":"search_different_byte"}"#);
        request(&mut session, r#"{"action":"search_step"}"#);
        assert_eq!(session.frame().status, "No different byte found");
        assert_eq!(session.frame().cursor, "0000000000000000");
        request(&mut session, r#"{"action":"begin"}"#);
        request(&mut session, r#"{"action":"search_different_byte"}"#);
        assert!(session.frame().request_failed);
        assert!(session.frame().editing);
        assert!(!session.frame().dirty);
        assert!(!session.frame().searching);

        let mut text = Session::new(MemorySource::new(b"AAAA".to_vec()));
        request(&mut text, r#"{"action":"mode","mode":"text"}"#);
        text.dispatch(Command::Goto(FileOffset::new(1))).unwrap();
        request(&mut text, r#"{"action":"search_different_byte"}"#);
        request(&mut text, r#"{"action":"search_step"}"#);
        assert_eq!(text.frame().status, "No different byte found");
        assert_eq!(text.frame().cursor, "0000000000000004");
    }

    #[test]
    fn hex_digits_commit_either_nibble_without_waiting_for_a_pair() {
        let mut session = Session::new(MemorySource::new(vec![0x91, 0x91]));
        request(&mut session, r#"{"action":"begin"}"#);
        request(&mut session, r#"{"action":"input_nibble","low":true}"#);
        request(&mut session, r#"{"action":"key","input":"2"}"#);
        let mut bytes = [0; 2];
        session
            .editor
            .document_mut()
            .read_at(FileOffset::new(0), &mut bytes)
            .unwrap();
        assert_eq!(bytes, [0x92, 0x91]);
        assert_eq!(session.editor.cursor(), FileOffset::new(1));

        request(&mut session, r#"{"action":"key","input":"A"}"#);
        session
            .editor
            .document_mut()
            .read_at(FileOffset::new(0), &mut bytes)
            .unwrap();
        assert_eq!(bytes, [0x92, 0xa1]);
        assert_eq!(session.editor.cursor(), FileOffset::new(1));
        assert!(session.frame().low_nibble);
    }

    #[test]
    fn hex_paste_takes_a_certain_list_of_bytes_or_nothing() {
        let mut session = Session::new(MemorySource::new(vec![0x90; 4]));
        request(&mut session, r#"{"action":"begin"}"#);
        let bytes = |session: &mut Session<MemorySource>| {
            let mut bytes = [0; 4];
            let document = session.editor.document_mut();
            document.read_at(FileOffset::new(0), &mut bytes).unwrap();
            bytes
        };
        for (text, reason) in [
            ("DE AD B", "B has an odd number of digits"),
            ("0xDEAD", "the byte order of 0xDEAD is not known"),
            ("00000000: DE", "00000000: looks like an address"),
        ] {
            let error = session.paste_bytes(text).unwrap_err().to_string();
            assert!(error.contains(reason), "{error}");
            assert_eq!(bytes(&mut session), [0x90; 4]);
            assert!(!session.frame().dirty);
        }
        request(
            &mut session,
            r#"{"action":"paste_bytes","text":"0x1, 0x23, 0x4"}"#,
        );
        assert_eq!(bytes(&mut session), [0x01, 0x23, 0x04, 0x90]);
        assert_eq!(session.frame().status, "Pasted 3 bytes");
    }

    #[test]
    fn hex_backspace_restores_a_pending_high_nibble_or_the_previous_byte() {
        let mut session = Session::new(MemorySource::new(vec![0x91, 0x92]));
        request(&mut session, r#"{"action":"begin"}"#);
        request(&mut session, r#"{"action":"key","input":"A"}"#);
        assert!(session.frame().low_nibble);
        request(&mut session, r#"{"action":"restore_previous"}"#);
        let mut bytes = [0; 2];
        session
            .editor
            .document_mut()
            .read_at(FileOffset::new(0), &mut bytes)
            .unwrap();
        assert_eq!(bytes, [0x91, 0x92]);
        assert_eq!(session.editor.cursor(), FileOffset::new(0));
        assert!(!session.frame().low_nibble);

        request(&mut session, r#"{"action":"key","input":"A"}"#);
        request(&mut session, r#"{"action":"key","input":"5"}"#);
        assert_eq!(session.editor.cursor(), FileOffset::new(1));
        request(&mut session, r#"{"action":"restore_previous"}"#);
        session
            .editor
            .document_mut()
            .read_at(FileOffset::new(0), &mut bytes)
            .unwrap();
        assert_eq!(bytes, [0x91, 0x92]);
        assert_eq!(session.editor.cursor(), FileOffset::new(0));

        let generation = session.editor.document().generation();
        request(&mut session, r#"{"action":"restore_previous"}"#);
        assert_eq!(session.editor.cursor(), FileOffset::new(0));
        assert_eq!(session.editor.document().generation(), generation);
    }

    #[test]
    fn digits_fill_an_empty_file_and_stay_in_a_file_of_one_byte() {
        for mode in ["hex", "decode"] {
            for insert in [false, true] {
                let mut empty = Session::new(MemorySource::new(Vec::new()));
                request(
                    &mut empty,
                    &format!(r#"{{"action":"mode","mode":"{mode}"}}"#),
                );
                request(&mut empty, r#"{"action":"begin"}"#);
                if insert && mode == "hex" {
                    request(
                        &mut empty,
                        r#"{"action":"named","id":"edit.toggle-insert"}"#,
                    );
                }
                assert!(!empty.dirty());
                type_keys(&mut empty, "4");
                assert_eq!(bytes(&mut empty), [0x40], "{mode} {insert}");
                type_keys(&mut empty, "142");
                assert_eq!(bytes(&mut empty), [0x41, 0x42], "{mode} {insert}");
                assert_eq!(empty.editor.cursor(), FileOffset::new(2));
                request(&mut empty, r#"{"action":"discard"}"#);
                assert!(bytes(&mut empty).is_empty(), "{mode} {insert}");
            }
        }

        let mut one = Session::new(MemorySource::new(vec![0x91]));
        request(&mut one, r#"{"action":"begin"}"#);
        request(&mut one, r#"{"action":"input_nibble","low":true}"#);
        request(&mut one, r#"{"action":"key","input":"F"}"#);
        let mut byte = [0];
        one.editor
            .document_mut()
            .read_at(FileOffset::new(0), &mut byte)
            .unwrap();
        assert_eq!(byte, [0x9f]);
        assert_eq!(one.editor.cursor(), FileOffset::new(1));
        assert!(one.dirty());
    }

    #[test]
    fn h25_text_shows_a_fixed_block_touching_parts_of_graphemes_and_a_tab() {
        let bytes = "Xe\u{301}界🙂\tZ".as_bytes().to_vec();
        let mut session = Session::new(MemorySource::new(bytes.clone()));
        request(&mut session, r#"{"action":"mode","mode":"hex"}"#);
        request(
            &mut session,
            r#"{"action":"named","id":"block.select-file-range","arguments":{"offset":3,"length":9}}"#,
        );
        request(&mut session, r#"{"action":"mode","mode":"text"}"#);
        request(
            &mut session,
            r#"{"action":"text_options","encoding":"utf8","line_feed":"auto","wrap":true,"tabs":true}"#,
        );
        request(&mut session, r#"{"action":"goto","input":"0"}"#);
        let frame = session.frame();
        let block = session.editor.block_selection().unwrap().range;
        assert_eq!((block.offset.get(), block.len), (3, 9));
        let marked = frame.lines[0]
            .iter()
            .filter(|cell| matches!(cell.style, Style::Marked))
            .map(|cell| &*cell.text)
            .collect::<Vec<_>>();
        assert_eq!(marked, ["e\u{301}", "界", "🙂", " ", " "]);
        assert_eq!(current_bytes(&mut session), bytes);
        assert!(!session.dirty());
    }

    #[test]
    fn h25_highlights_the_complete_grapheme_for_an_interior_byte_and_a_search() {
        let mut session = Session::new(MemorySource::new(
            "e\u{301}界🙂\tZ\r\nok".as_bytes().to_vec(),
        ));
        request(&mut session, r#"{"action":"mode","mode":"text"}"#);
        request(
            &mut session,
            r#"{"action":"text_options","encoding":"utf8","line_feed":"auto","wrap":true,"tabs":true}"#,
        );
        request(&mut session, r#"{"action":"goto","input":"2"}"#);
        let frame = session.frame();
        let selected = frame.lines[0]
            .iter()
            .find(|c| matches!(c.style, Style::Selected))
            .unwrap();
        assert_eq!(
            (
                &*selected.text,
                selected.columns,
                selected.hit.as_ref().unwrap().offset
            ),
            ("e\u{301}", Some(1), 0)
        );
        assert_eq!(frame.cursor, "0000000000000002");
        request(
            &mut session,
            r#"{"action":"search","input":"界","hex":false,"backward":false,"insensitive":false,"block":false}"#,
        );
        while session.editor.is_searching() {
            session.request(Request::SearchStep);
        }
        let frame = session.frame();
        let hit = frame.lines[0]
            .iter()
            .find(|c| matches!(c.style, Style::Search))
            .unwrap();
        assert_eq!(
            (&*hit.text, hit.columns, hit.hit.as_ref().unwrap().offset),
            ("界", Some(2), 3)
        );
        assert!(!session.editor.document().is_dirty());
    }

    #[test]
    fn text_profile_search_and_highlight_share_exact_source_spans() {
        let mut session = Session::new(MemorySource::new(vec![0x86, b'\n', b'A']));
        request(&mut session, r#"{"action":"mode","mode":"text"}"#);
        request(
            &mut session,
            r#"{"action":"text_options","encoding":"cp866","line_feed":"auto","wrap":true,"tabs":true}"#,
        );
        assert!(session.frame().lines[0].iter().any(|cell| cell.text == "Ж"));
        request(
            &mut session,
            r#"{"action":"search","input":"Ж","hex":false,"backward":false,"insensitive":false,"block":false}"#,
        );
        while session.editor.is_searching() {
            session.request(Request::SearchStep);
        }
        let frame = session.frame();
        assert_eq!(frame.cursor, "0000000000000000");
        assert!(
            frame.lines[0]
                .iter()
                .any(|cell| cell.text == "Ж" && matches!(cell.style, Style::Search))
        );
    }

    #[test]
    fn browser_operands_follow_the_address_column() {
        // mov ecx,[401014h]; mov ecx,[401800h] in memory only;
        // mov rax,401014h; jmp 401014h
        let code = [
            0x8b, 0x0d, 0x0e, 0, 0, 0, 0x8b, 0x0d, 0xf4, 0x07, 0, 0, 0x48, 0xb8, 0x14, 0x10, 0x40,
            0, 0, 0, 0, 0, 0xeb, 0xfc,
        ];
        let mut image = isa_images::pe(0x8664, true, &code);
        let section = 0x58 + 0xf0;
        image[section + 8..][..4].copy_from_slice(&0x1000_u32.to_le_bytes());
        let mut session = Session::new(MemorySource::new(image));
        request(&mut session, r#"{"action":"mode","mode":"decode"}"#);
        request(&mut session, r#"{"action":"goto","input":"200"}"#);
        let operands = |session: &mut Session<MemorySource>| {
            let rows = decode_rows(&session.frame()).into_iter();
            rows.filter_map(|row: String| {
                let at = row.find("mov ").or(row.find("jmps "))?;
                Some(row[at..].to_owned())
            })
            .collect::<Vec<_>>()
        };
        let addresses = [
            "mov ecx,[000401014] --↓1",
            "mov ecx,[000401800]",
            "mov rax,000401014 --↓1",
            "jmps .000401014 --↑2",
        ];
        let offsets = [
            "mov ecx,[000000214] --↓1",
            "mov ecx,[.00401800]",
            "mov rax,000401014 --↓1",
            "jmps 000000214 --↑2",
        ];
        assert_eq!(operands(&mut session), addresses);
        let toggle = r#"{"action":"named","id":"view.toggle-file-offsets"}"#;
        request(&mut session, toggle);
        assert_eq!(operands(&mut session), offsets);
        request(&mut session, toggle);
        assert_eq!(operands(&mut session), addresses);
        request(&mut session, r#"{"action":"begin"}"#);
        // Edit has no keys, so the characters of the immediate stay.
        let edit = [
            "mov ecx,[000000214]",
            "mov ecx,[.00401800]",
            "mov rax,000401014 ;' @►¶'",
            "jmps 000000214",
        ];
        assert_eq!(operands(&mut session), edit);
    }

    #[test]
    fn browser_types_through_the_key_map_that_is_on() {
        let mut session = Session::new(MemorySource::new(b"........".to_vec()));
        session.register_extension(include_bytes!(
            "../../../examples/key-maps/russian-keys.hxe"
        ));
        assert!(session.extension_plugins.is_empty());
        let toggle = |session: &mut Session<MemorySource>| {
            let index = session.frame().extensions.len() - 1;
            assert!(!session.frame().extensions[index].block);
            session.request(Request::RunExtension {
                index,
                arguments: Vec::new(),
            });
            assert!(!session.request_failed, "{}", session.status);
        };
        toggle(&mut session);
        assert!(session.status.starts_with("Russian keyboard: on"));
        request(&mut session, r#"{"action":"mode","mode":"text"}"#);
        session.text_options.encoding = TextEncoding::Utf8;
        request(&mut session, r#"{"action":"begin"}"#);
        for input in ["G", "h"] {
            let action = format!(r#"{{"action":"key","input":"{input}"}}"#);
            request(&mut session, &action);
            assert!(!session.request_failed, "{}", session.status);
        }
        assert_eq!(current_bytes(&mut session), "Пр......".as_bytes());
        request(&mut session, r#"{"action":"discard"}"#);

        // Hex shows bytes as CP437, which has no Russian letters.
        request(&mut session, r#"{"action":"mode","mode":"hex"}"#);
        request(&mut session, r#"{"action":"goto","input":"0"}"#);
        request(&mut session, r#"{"action":"begin"}"#);
        request(&mut session, r#"{"action":"input_column"}"#);
        request(&mut session, r#"{"action":"key","input":"G"}"#);
        assert!(session.request_failed);
        assert!(session.status.contains("Type it in Text"));
        request(&mut session, r#"{"action":"key","input":"?"}"#);
        assert!(!session.request_failed, "{}", session.status);
        assert_eq!(current_bytes(&mut session), b",.......");
        request(&mut session, r#"{"action":"discard"}"#);

        toggle(&mut session);
        assert_eq!(session.status, "Russian keyboard: off");

        session.register_extension(include_bytes!("../../../examples/key-maps/box-drawing.hxe"));
        toggle(&mut session);
        // The next edit starts in the column of the last one.
        request(&mut session, r#"{"action":"begin"}"#);
        for input in ["7", "0", "9"] {
            let action = format!(r#"{{"action":"key","input":"{input}"}}"#);
            request(&mut session, &action);
        }
        // It starts at the first byte, where the discarded one began.
        assert_eq!(current_bytes(&mut session), b"\xda\xc4\xbf.....");
    }

    #[test]
    fn browser_text_character_replaces_exact_utf8_span_and_can_be_undone() {
        let original = "AéB".as_bytes();
        let mut session = Session::new(MemorySource::new(original.to_vec()));
        request(&mut session, r#"{"action":"mode","mode":"text"}"#);
        session.text_options.encoding = TextEncoding::Utf8;
        request(&mut session, r#"{"action":"begin"}"#);
        assert!(session.editor.is_editing());

        request(&mut session, r#"{"action":"goto","input":"2"}"#);
        let generation = session.editor.document().generation();
        request(&mut session, r#"{"action":"key","input":"Z"}"#);
        assert!(session.request_failed);
        assert!(session.status.contains("valid source character boundary"));
        assert_eq!(session.editor.cursor(), FileOffset::new(2));
        assert_eq!(session.editor.document().generation(), generation);
        assert_eq!(current_bytes(&mut session), original);
        assert!(!session.dirty());

        request(
            &mut session,
            r#"{"action":"move","direction":-1,"row":false,"page":false}"#,
        );
        request(&mut session, r#"{"action":"key","input":"🙂"}"#);
        assert!(!session.request_failed);
        assert_eq!(session.editor.cursor(), FileOffset::new(5));
        assert_eq!(current_bytes(&mut session), "A🙂B".as_bytes());
        assert!(
            session.frame().lines[0]
                .iter()
                .any(|cell| { cell.text == "🙂" && matches!(cell.style, Style::Changed) })
        );
        session.request(Request::Undo);
        assert_eq!(current_bytes(&mut session), original);
        assert!(!session.dirty());
        session.request(Request::Redo);
        assert_eq!(current_bytes(&mut session), "A🙂B".as_bytes());
        session.request(Request::Discard);
        assert_eq!(current_bytes(&mut session), original);
        assert!(!session.editor.is_editing());
    }

    #[test]
    fn browser_text_character_dialog_preserves_edits_on_error_cancel_or_stale_target() {
        let mut session = Session::new(MemorySource::new(b"ABC".to_vec()));
        request(&mut session, r#"{"action":"mode","mode":"text"}"#);
        session.text_options.encoding = TextEncoding::Cp437;
        session.request(Request::Begin);

        session.request(Request::TextCharacterOpen { ticket: 1 });
        session.request(Request::TextCharacterApply {
            ticket: 1,
            input: '🙂',
        });
        assert!(session.request_failed);
        assert!(!session.dirty());
        session.request(Request::Resize {
            columns: 60,
            rows: 20,
        });
        session.request(Request::TextCharacterApply {
            ticket: 1,
            input: 'é',
        });
        assert!(!session.request_failed);
        assert_eq!(current_bytes(&mut session), b"\x82BC");
        let generation = session.editor.document().generation();

        session.request(Request::TextCharacterOpen { ticket: 2 });
        session.request(Request::TextCharacterCancel { ticket: 2 });
        session.request(Request::TextCharacterApply {
            ticket: 2,
            input: 'X',
        });
        assert!(session.request_failed);
        session.request(Request::TextCharacterOpen { ticket: 3 });
        request(&mut session, r#"{"action":"goto","input":"2"}"#);
        session.request(Request::TextCharacterApply {
            ticket: 3,
            input: 'X',
        });
        assert!(session.request_failed);
        assert_eq!(session.editor.document().generation(), generation);
        assert_eq!(current_bytes(&mut session), b"\x82BC");
        session.request(Request::Undo);
        assert_eq!(current_bytes(&mut session), b"ABC");
        assert!(!session.dirty());
    }

    #[test]
    fn browser_text_character_pins_auto_endianness_and_appends_at_eof() {
        let original = b"\xFF\xFEA\0";
        let mut session = Session::new(MemorySource::new(original.to_vec()));
        request(&mut session, r#"{"action":"mode","mode":"text"}"#);
        session.text_options.encoding = TextEncoding::Auto;
        session.request(Request::Begin);
        assert_eq!(
            session.frame().text.resolved_encoding,
            TextEncoding::Utf16Le
        );

        // Overwriting the BOM changes the bytes used by Auto detection.
        request(&mut session, r#"{"action":"key","input":"Ω"}"#);
        assert_eq!(current_bytes(&mut session), b"\xA9\x03A\0");
        assert_eq!(
            session.frame().text.resolved_encoding,
            TextEncoding::Utf16Le
        );
        request(
            &mut session,
            r#"{"action":"named","id":"edit.toggle-insert"}"#,
        );
        request(
            &mut session,
            r#"{"action":"named","id":"navigate.goto","arguments":{"offset":"0xffffffffffffffff"}}"#,
        );
        assert_eq!(session.editor.cursor(), FileOffset::new(4));
        request(&mut session, r#"{"action":"key","input":"🙂"}"#);
        assert!(!session.request_failed);
        assert_eq!(current_bytes(&mut session), b"\xA9\x03A\0\x3D\xD8\x42\xDE");
        session.request(Request::Discard);
        assert_eq!(current_bytes(&mut session), original);
    }

    #[test]
    fn browser_auto_detects_legacy_text_and_review_preserves_manual_profile_and_selection() {
        let id = encoding::resolve("windows-1250").unwrap();
        let original =
            encoding::encode(id, &"Příliš žluťoučký kůň úpěl ďábelské ódy.\n".repeat(10)).unwrap();
        let mut session = Session::new(MemorySource::new(original.clone()));
        request(&mut session, r#"{"action":"mode","mode":"text"}"#);
        let frame = session.frame();
        assert_eq!(frame.text.resolved_encoding, TextEncoding::Native(id));
        assert!(
            frame
                .text
                .detection_evidence
                .unwrap()
                .contains("Statistical")
        );
        session.request(Request::Begin);
        request(&mut session, r#"{"action":"key","input":"Č"}"#);
        assert_eq!(
            session.frame().text.resolved_encoding,
            TextEncoding::Native(id)
        );
        assert_eq!(
            current_bytes(&mut session)[0],
            encoding::encode_char(id, 'Č').unwrap()
        );
        session.request(Request::Undo);
        assert_eq!(current_bytes(&mut session), original);
        session.request(Request::Discard);

        let mut binary = b"MZ\0\0".to_vec();
        binary.extend(original);
        let mut session = Session::new(MemorySource::new(binary.clone()));
        request(&mut session, r#"{"action":"mode","mode":"text"}"#);
        assert_eq!(session.frame().text.resolved_encoding, TextEncoding::Cp437);
        let manual = TextEncoding::Native(encoding::resolve("windows-1251").unwrap());
        session.request(Request::TextOptions {
            encoding: manual,
            line_feed: LineFeed::Auto,
            wrap: true,
            tabs: true,
        });
        request(&mut session, r#"{"action":"mode","mode":"hex"}"#);
        request(
            &mut session,
            &format!(
                r#"{{"action":"named","id":"block.select-file-range","arguments":{{"offset":4,"length":{}}}}}"#,
                binary.len() - 4
            ),
        );
        request(&mut session, r#"{"action":"mode","mode":"text"}"#);
        let cursor = session.editor.cursor();
        let block = session.editor.block_selection().unwrap();
        session.request(Request::TextDetect { selection: true });
        let frame = session.frame();
        let review = frame.text_detection.unwrap();
        assert_eq!(review.encoding, Some("windows-1250"));
        assert!(review.selection && review.complete);
        assert_eq!(review.offset, "0000000000000004");
        assert_eq!(review.generation, frame.generation);
        assert_eq!(review.profile, manual);
        assert_eq!(frame.text.resolved_encoding, manual);
        assert_eq!(session.editor.cursor(), cursor);
        assert_eq!(session.editor.block_selection(), Some(block));
        assert_eq!(current_bytes(&mut session), binary);
        assert_eq!(frame.generation, "0");
        assert!(!session.dirty());
        assert!(session.frame().text_detection.is_none());
    }

    #[test]
    fn browser_iso_text_patch_requires_review_and_is_undoable() {
        let original = b"A\x1b$B$\x22$$\x1b(BZ";
        let mut session = Session::new(MemorySource::new(original.to_vec()));
        request(&mut session, r#"{"action":"mode","mode":"text"}"#);
        request(
            &mut session,
            r#"{"action":"text_options","encoding":"iso-2022-jp","line_feed":"auto","wrap":true,"tabs":true}"#,
        );
        assert!(session.frame().text.can_patch);
        assert!(!session.frame().text.can_edit);

        let prepare = |session: &mut Session<_>, ticket| {
            session.request(Request::TextPatchPrepare {
                ticket,
                offset: "4".into(),
                length: "2".into(),
                input: "Q".into(),
            });
        };
        let finish = |session: &mut Session<_>, ticket| {
            for _ in 0..8 {
                session.request(Request::TextPatchStep { ticket });
            }
            serde_json::to_value(session.frame()).unwrap()["text_patch"].clone()
        };
        prepare(&mut session, 1);
        session.request(Request::TextPatchApply { ticket: 1 });
        assert!(session.request_failed);
        assert!(!session.editor.is_editing());
        assert_eq!(current_bytes(&mut session), original);

        prepare(&mut session, 2);
        session.request(Request::TextPatchCancel { ticket: 1 });
        let preview = finish(&mut session, 2);
        assert_eq!(preview["state"], "ready", "{preview}");
        assert_eq!(preview["offset"], "0000000000000001");
        assert_eq!(preview["length"], "5");
        assert_eq!(preview["bytes"], "51 1B 24 42");
        assert_eq!(preview["transitions"], serde_json::json!(["+1  1B 24 42"]));
        assert_eq!(preview["delta"], "-1");
        assert_eq!(current_bytes(&mut session), original);
        session.request(Request::TextPatchCancel { ticket: 2 });
        session.request(Request::TextPatchApply { ticket: 2 });
        assert!(session.request_failed);
        assert!(!session.dirty());

        prepare(&mut session, 3);
        assert_eq!(finish(&mut session, 3)["state"], "ready");
        session.request(Request::TextPatchApply { ticket: 3 });
        assert!(!session.request_failed, "{}", session.status);
        assert!(session.editor.is_editing());
        let revised = b"AQ\x1b$B$$\x1b(BZ";
        assert_eq!(current_bytes(&mut session), revised);
        session.request(Request::Undo);
        assert_eq!(current_bytes(&mut session), original);
        session.request(Request::Redo);
        assert_eq!(current_bytes(&mut session), revised);
        session.request(Request::Discard);
        assert_eq!(current_bytes(&mut session), original);
    }

    #[test]
    fn browser_text_character_rejects_decode_only_profiles_and_raw_payloads() {
        let mut session = Session::new(MemorySource::new(b"ABC".to_vec()));
        request(&mut session, r#"{"action":"mode","mode":"text"}"#);
        request(
            &mut session,
            r#"{"action":"text_options","encoding":"iso-2022-jp","line_feed":"auto","wrap":true,"tabs":true}"#,
        );
        assert!(!session.request_failed);
        assert!(!session.frame().text.can_edit);
        session.request(Request::Begin);
        assert!(session.request_failed);
        assert!(!session.editor.is_editing());

        session.text_options.encoding = TextEncoding::Utf8;
        session.request(Request::Begin);
        request(
            &mut session,
            r#"{"action":"named","id":"edit.write-character","arguments":{"encoded":[65],"replaced":1}}"#,
        );
        assert!(session.request_failed);
        assert!(session.status.contains("through the browser dialog"));
        assert_eq!(current_bytes(&mut session), b"ABC");
        assert!(!session.dirty());
        session.request(Request::Discard);
        session.start_macro(
            br#"{
            "schema_version":1,
            "commands":[
                {"id":"edit.begin"},
                {"id":"edit.write-character","arguments":{"encoded":[65],"replaced":1}}
            ]
        }"#,
        );
        assert!(
            session
                .status
                .contains("Use the browser Write character dialog")
        );
        assert!(!session.editor.is_editing());
        assert!(!session.frame().replaying);
    }

    #[test]
    fn cp866_query_rejects_best_fit_punctuation_without_moving_or_editing() {
        let mut session = Session::new(MemorySource::new(b"before-after".to_vec()));
        session.request(Request::Mode {
            mode: "text".into(),
        });
        session.text_options.encoding = TextEncoding::Cp866;
        let cursor = session.editor.cursor();
        let query = TextQuery::Interactive {
            alignment: Utf16Alignment::Even,
            encoding: None,
        };
        assert!(session.text_search_request("—", false, query).is_err());
        assert!(session.text_search_request("€", false, query).is_err());
        assert_eq!(session.editor.cursor(), cursor);
        assert!(!session.dirty());
    }

    #[test]
    fn native_text_options_preserve_a_running_search_until_explicit_cancellation() {
        let mut session = Session::new(MemorySource::new(b"sample".to_vec()));
        request(&mut session, r#"{"action":"mode","mode":"text"}"#);
        request(
            &mut session,
            r#"{"action":"search","input":"absent","hex":false,"backward":false,"insensitive":false,"block":false}"#,
        );
        assert!(session.editor.is_searching());
        let selection = session.text_options.encoding;
        let cursor = session.editor.cursor();
        let options = r#"{"action":"text_options","encoding":"utf-32le","line_feed":"null","wrap":false,"tabs":false}"#;
        request(&mut session, options);
        assert!(session.request_failed);
        assert!(session.status.contains("cancel the active search"));
        assert!(session.editor.is_searching());
        assert_eq!(session.text_options.encoding, selection);
        assert_eq!(session.editor.cursor(), cursor);
        assert!(session.text_options.wrap);
        assert!(session.text_options.tabs);
        request(&mut session, r#"{"action":"search_cancel"}"#);
        request(&mut session, options);
        assert!(!session.request_failed);
        assert_eq!(
            session.text_options.encoding,
            TextEncoding::Native(hiewbie_core::encoding::EncodingId::UTF32LE)
        );
        assert_eq!(session.editor.document().generation(), 0);
        assert!(!session.dirty());
    }

    #[test]
    fn browser_cold_text_goto_indexes_in_steps_and_can_fall_back_to_hex() {
        let mut bytes = b"\x1b$B".to_vec();
        bytes.extend(b"$\x22".repeat(4 * MAX_READ_BYTES));
        let target = 4 * MAX_READ_BYTES + 1;
        let mut session = Session::new(MemorySource::new(bytes.clone()));
        request(&mut session, r#"{"action":"mode","mode":"text"}"#);
        request(
            &mut session,
            r#"{"action":"text_options","encoding":"iso-2022-jp","line_feed":"lf","wrap":true,"tabs":false}"#,
        );
        let goto = || Request::Goto {
            input: format!("{target:X}"),
        };
        let progress = |session: &mut Session<MemorySource>| {
            serde_json::to_value(session.frame()).unwrap()["text_index"].clone()
        };
        let step = |session: &mut Session<MemorySource>, ticket: u64| {
            request(
                session,
                &format!(r#"{{"action":"text_index_step","ticket":{ticket}}}"#),
            );
        };

        session.request(goto());
        let started = progress(&mut session);
        let ticket = started["ticket"]
            .as_u64()
            .expect("cold Text Goto starts indexing");
        step(&mut session, ticket);
        assert_ne!(
            progress(&mut session)["indexed_until"],
            started["indexed_until"]
        );
        request(&mut session, r#"{"action":"text_index_cancel"}"#);
        let raw = session.frame();
        assert_eq!(raw.mode, "Hex");
        assert_eq!(raw.cursor, format!("{target:016X}"));
        assert!(
            raw.lines
                .iter()
                .flatten()
                .any(|cell| cell.text.contains("24"))
        );
        assert!(!raw.dirty);

        request(&mut session, r#"{"action":"mode","mode":"text"}"#);
        session.request(goto());
        let resumed = progress(&mut session);
        assert_ne!(
            resumed["ticket"]
                .as_u64()
                .expect("Text can retry after cancellation"),
            ticket,
        );
        step(&mut session, ticket);
        assert_eq!(progress(&mut session), resumed);
        step(&mut session, resumed["ticket"].as_u64().unwrap());
        assert!(
            progress(&mut session)["indexed_until"].as_str().unwrap()
                > started["indexed_until"].as_str().unwrap()
        );
        for _ in 0..64 {
            let Some(ticket) = progress(&mut session)["ticket"].as_u64() else {
                break;
            };
            step(&mut session, ticket);
        }
        let result = session.frame();
        assert_eq!(result.mode, "Text");
        assert!(!result.request_failed, "{}", result.status);
        assert!(result.lines.iter().flatten().any(|cell| cell.text == "あ"));
        assert_eq!(result.cursor, format!("{target:016X}"));
        assert_eq!(result.generation, "0");
        assert!(!result.dirty);
        assert_eq!(session.editor.document().source().as_slice(), bytes);
    }

    #[test]
    fn browser_cold_strings_reports_context_progress_and_can_cancel() {
        let target = 2 * MAX_READ_BYTES + 1;
        let mut bytes = b"\x1b$B".to_vec();
        bytes.extend(b"$\x22".repeat(target / 2 + 8));
        let mut session = Session::new(MemorySource::new(bytes.clone()));
        session
            .editor
            .dispatch(Command::SelectFileBlock(FileRange {
                offset: FileOffset::new(target as u64),
                len: 8,
            }))
            .unwrap();
        let open = |ticket| Request::StringsOpen {
            ticket,
            encoding: "whatwg-iso-2022-jp".into(),
            minimum: 4,
            scope: "selection".into(),
            policy: "printable".into(),
            filter: String::new(),
        };
        session.request(open(1));
        session.request(Request::StringsStep { ticket: 1 });
        let frame = session.frame();
        assert!(frame.decoder_indexing);
        let strings = frame.strings.unwrap();
        assert_eq!(strings.state, "scanning");
        assert!(strings.rows.is_empty());
        assert!(
            strings
                .index_status
                .unwrap()
                .contains("Indexing text context")
        );
        session.request(Request::StringsStep { ticket: 1 });
        session.request(Request::StringsCancel);
        assert!(!session.frame().decoder_indexing);
        assert!(!session.dirty());

        session.request(open(2));
        for _ in 0..16 {
            session.request(Request::StringsStep { ticket: 2 });
            if session.editor.strings().unwrap().progress() == StringProgress::Complete {
                break;
            }
        }
        let frame = session.frame();
        assert!(!frame.decoder_indexing);
        let strings = frame.strings.unwrap();
        assert_eq!(strings.state, "complete");
        let hits = session.editor.strings().unwrap().hits();
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].range.offset.get(), target as u64);
        assert_eq!(hits[0].preview, "ああああ");
        assert_eq!(session.editor.document().source().as_slice(), bytes);
    }

    #[test]
    fn hex_search_selects_one_byte_in_both_columns_and_keeps_the_whole_worker_hit() {
        for (input, pattern, len, offsets) in [
            ("!AQA--AAAB--AZA", "41 ?? 41", 3, &[1, 6, 12][..]),
            ("...............ABCD!", "41424344", 4, &[15][..]),
            ("AAAABAAACCCAAA", "4141", 2, &[0, 2, 5, 11][..]),
        ] {
            let mut session = Session::new(MemorySource::new(input.as_bytes().to_vec()));
            let generation = session.editor.document().generation();
            request(&mut session, r#"{"action":"mode","mode":"hex"}"#);
            request(
                &mut session,
                &format!(
                    r#"{{"action":"search","input":"{pattern}","hex":true,"backward":false,"insensitive":false,"block":false}}"#,
                ),
            );
            for (index, &offset) in offsets.iter().enumerate() {
                if index != 0 {
                    request(&mut session, r#"{"action":"search_repeat"}"#);
                }
                request(&mut session, r#"{"action":"search_step"}"#);
                let frame = session.frame();
                assert!(!frame.searching && !frame.editing && !frame.dirty);
                assert_eq!(frame.cursor, format!("{offset:016X}"));
                let hit = session.editor.highlighted_search_match().unwrap();
                assert_eq!((hit.offset.get(), hit.len), (offset, len));
                let cells: Vec<_> = frame
                    .lines
                    .iter()
                    .flatten()
                    .filter(|cell| matches!(cell.style, Style::Search | Style::Selected))
                    .map(|cell| {
                        let source = cell.hit.unwrap();
                        (source.offset, source.column, cell.text.as_str())
                    })
                    .collect();
                assert_eq!(
                    cells,
                    [
                        (offset, PointerColumn::High, "41"),
                        (offset, PointerColumn::Ascii, "A"),
                    ],
                    "{pattern} at {offset}"
                );
            }
            assert_eq!(
                session.editor.document().source().as_slice(),
                input.as_bytes()
            );
            assert_eq!(session.editor.document().generation(), generation);
        }
    }

    #[test]
    fn browser_repeat_advances_by_the_match_forward_and_one_byte_backward() {
        let input = b"AAAABAAACCCAAA";
        for (hex, pattern) in [(true, "41 41"), (false, "AA"), (true, "?1 41")] {
            for (backward, expected) in [(false, [0, 2, 5, 11]), (true, [12, 11, 6, 5])] {
                let mut session = Session::new(MemorySource::new(input.to_vec()));
                let mode = if hex { "hex" } else { "text" };
                session.request(Request::Mode { mode: mode.into() });
                if backward {
                    request(&mut session, r#"{"action":"goto","input":"D"}"#);
                }
                session.request(Request::Search {
                    input: pattern.into(),
                    hex,
                    backward,
                    insensitive: false,
                    alignment: SearchAlignment::Even,
                    encoding: None,
                    block: false,
                    count: false,
                });
                for (index, offset) in expected.into_iter().enumerate() {
                    if index != 0 {
                        session.request(Request::SearchRepeat);
                    }
                    session.request(Request::SearchStep);
                    assert_eq!(
                        session.editor.cursor(),
                        FileOffset::new(offset),
                        "{pattern} backward={backward} hit {index}"
                    );
                    assert_eq!(session.editor.last_search_match().unwrap().len, 2);
                }
                assert!(!session.frame().dirty);
                assert_eq!(session.editor.document().source().as_slice(), input);
            }
        }
    }

    #[test]
    fn browser_search_crosses_pages_with_selected_text_and_masked_hex_profiles() {
        let boundary = MAX_READ_BYTES;
        let mut utf16 = vec![0_u8; boundary + 8];
        let encoded = "🙂"
            .encode_utf16()
            .flat_map(u16::to_le_bytes)
            .collect::<Vec<_>>();
        utf16[boundary - 2..boundary + 2].copy_from_slice(&encoded);
        let mut session = Session::new(MemorySource::new(utf16));
        request(&mut session, r#"{"action":"mode","mode":"text"}"#);
        request(
            &mut session,
            r#"{"action":"text_options","encoding":"utf16-le","line_feed":"auto","wrap":true,"tabs":true}"#,
        );
        request(
            &mut session,
            r#"{"action":"search","input":"🙂","hex":false,"backward":false,"insensitive":false,"block":false}"#,
        );
        while session.editor.is_searching() {
            session.request(Request::SearchStep);
        }
        assert_eq!(
            session.editor.cursor(),
            FileOffset::new((boundary - 2) as u64)
        );

        request(
            &mut session,
            &format!(r#"{{"action":"goto","input":"{:X}"}}"#, boundary + 7),
        );
        request(
            &mut session,
            r#"{"action":"search","input":"🙂","hex":false,"backward":true,"insensitive":false,"block":false}"#,
        );
        while session.editor.is_searching() {
            session.request(Request::SearchStep);
        }
        assert_eq!(
            session.editor.cursor(),
            FileOffset::new((boundary - 2) as u64)
        );

        request(
            &mut session,
            r#"{"action":"text_options","encoding":"cp437","line_feed":"auto","wrap":true,"tabs":true}"#,
        );
        let cursor = session.editor.cursor();
        request(
            &mut session,
            r#"{"action":"search","input":"Ж","hex":false,"backward":false,"insensitive":false,"block":false}"#,
        );
        let rejected = session.frame();
        assert!(rejected.request_failed);
        assert!(rejected.status.contains("outside CP437"));
        assert_eq!(session.editor.cursor(), cursor);

        let mut masked = vec![0_u8; boundary + 4];
        masked[3..5].copy_from_slice(&[0x4a, 0x12]);
        masked[boundary - 1..boundary + 1].copy_from_slice(&[0x4f, 0x82]);
        let mut session = Session::new(MemorySource::new(masked));
        request(
            &mut session,
            &format!(
                r#"{{"action":"named","id":"block.select-file-range","arguments":{{"offset":{},"length":2}}}}"#,
                boundary - 1
            ),
        );
        request(
            &mut session,
            r#"{"action":"search","input":"4? ?2","hex":true,"backward":false,"insensitive":false,"block":true}"#,
        );
        while session.editor.is_searching() {
            session.request(Request::SearchStep);
        }
        assert_eq!(
            session.editor.cursor(),
            FileOffset::new((boundary - 1) as u64)
        );
    }

    #[test]
    fn deleting_a_selected_bookmark_cannot_delete_a_different_slot() {
        let data = vec![0x90; 64];
        for mode in ["text", "hex", "decode"] {
            let mut session = Session::new(MemorySource::new(data.clone()));
            session.apply(Request::Mode { mode: mode.into() }).unwrap();
            let bookmark = |action: &str, slot| Request::Bookmark {
                operation: action.into(),
                slot,
            };
            for at in [2, 4, 6] {
                session
                    .apply(Request::Goto {
                        input: at.to_string(),
                    })
                    .unwrap();
                session.apply(bookmark("store", None)).unwrap();
            }
            session.apply(Request::Goto { input: "7".into() }).unwrap();
            let before = session.frame();
            let top = session.top;
            assert_eq!(before.bookmarks, ['+', '+', '*', ' ', ' ', ' ', ' ', ' ']);
            for slot in [None, Some(0), Some(9)] {
                assert!(session.apply(bookmark("delete", slot)).is_err());
            }
            session.apply(bookmark("delete", Some(8))).unwrap();
            assert_eq!(session.frame().bookmarks, before.bookmarks);
            assert_eq!(session.frame().cursor, before.cursor);
            assert_eq!(session.top, top);
            session.apply(bookmark("delete", Some(2))).unwrap();
            assert_eq!(
                session.frame().bookmarks,
                ['+', ' ', '+', ' ', ' ', ' ', ' ', ' ']
            );
            assert_eq!(session.editor.cursor(), FileOffset::new(4));
            session.apply(bookmark("select", Some(3))).unwrap();
            assert_eq!(session.editor.cursor(), FileOffset::new(6));
            assert_eq!(session.editor.document().generation(), 0);
            assert!(!session.editor.document().is_dirty());
            assert_eq!(browser_bytes(&mut session), data);
        }
    }

    #[test]
    fn calculator_offsets_inspection_and_bookmarks_are_browser_frames() {
        let mut session = Session::new(MemorySource::new((0_u8..16).collect()));
        request(
            &mut session,
            r#"{"action":"calculate","ticket":7,"input":"1+2","checked":true}"#,
        );
        let calculator = session.frame().calculator.unwrap();
        assert_eq!(calculator.ticket, 7);
        assert!(calculator.value.unwrap().starts_with("0000000000000003"));

        request(&mut session, r#"{"action":"offset_table","visible":true}"#);
        let offsets = session.frame().offset_table.unwrap();
        assert_eq!(offsets.rows.len(), 4);
        assert_eq!(offsets.rows[1].little.as_deref(), Some("0000000000000100"));
        assert_eq!(offsets.rows[1].big.as_deref(), Some("0000000000000001"));

        request(&mut session, r#"{"action":"inspect","visible":true}"#);
        let inspection = session.frame().analysis.unwrap();
        assert!(inspection.raw);
        assert!(inspection.fields.is_empty() && inspection.records.is_empty());

        request(&mut session, r#"{"action":"goto","input":"05"}"#);
        request(&mut session, r#"{"action":"bookmark","operation":"store"}"#);
        request(&mut session, r#"{"action":"goto","input":"00"}"#);
        request(
            &mut session,
            r#"{"action":"bookmark","operation":"select","slot":1}"#,
        );
        assert_eq!(session.editor.cursor(), FileOffset::new(5));
        assert_eq!(session.frame().bookmarks[0], '*');

        request(
            &mut session,
            r#"{"action":"named","id":"view.set-display-base","arguments":{"expression":"*100"}}"#,
        );
        let based = session.frame();
        assert_eq!(based.cursor, "0000000000000005");
        assert_eq!(based.display_base, "+FB");
        assert!(
            based.lines[0]
                .iter()
                .any(|cell| cell.text.contains("000000FB:"))
        );
        request(&mut session, r#"{"action":"goto","input":"103"}"#);
        assert_eq!(session.editor.cursor(), FileOffset::new(8));
        request(&mut session, r#"{"action":"named","id":"navigate.return"}"#);
        let returned = session.frame();
        assert_eq!(returned.cursor, "0000000000000005");
        assert_eq!(returned.display_base, "+FB");
        assert_eq!(returned.bookmarks[0], '*');
    }

    #[test]
    fn the_last_calculator_result_survives_errors_and_is_the_dollar_sign() {
        let source: Vec<u8> = (0_u8..32).collect();
        let mut session = Session::new(MemorySource::new(source.clone()));
        assert_eq!(session.frame().calculator_last, "0");
        for (ticket, input, checked, last) in [
            (1, "5*2", false, "A"),
            (2, "$+$", true, "14"),
            (3, "1/0", false, "14"),
            (4, "$$", false, "14"),
            (5, "$-15", false, "FFFFFFFFFFFFFFFF"),
            (6, "$+10", false, "F"),
        ] {
            let text = format!(
                r#"{{"action":"calculate","ticket":{ticket},"input":"{input}","checked":{checked}}}"#
            );
            request(&mut session, &text);
            assert_eq!(session.frame().calculator_last, last, "{input}");
        }
        // The page puts the result into the address entry in this form.
        request(
            &mut session,
            r#"{"action":"goto","input":"000000000000000Fh"}"#,
        );
        assert_eq!(session.editor.cursor(), FileOffset::new(15));
        request(&mut session, r#"{"action":"named","id":"navigate.return"}"#);
        assert_eq!(session.editor.cursor(), FileOffset::new(0));
        assert!(!session.dirty());
        assert_eq!(session.editor.document().source().as_slice(), source);
    }

    #[test]
    fn calculator_uses_pending_bytes_and_preserves_search_and_edit_history() {
        let source = vec![0x80, 0xfe, 0x80, 0xfe, 0x11, 0x22, 0x33, 0x44];
        let mut session = Session::new(MemorySource::new(source.clone()));

        request(
            &mut session,
            r#"{"action":"calculate","ticket":1,"input":"7FFFFFFFFFFFFFFF+1","checked":false}"#,
        );
        let wrapping = session.frame().calculator.unwrap();
        assert_eq!(
            wrapping.value.as_deref(),
            Some("8000000000000000 · -9223372036854775808t")
        );
        request(
            &mut session,
            r#"{"action":"calculate","ticket":2,"input":"7FFFFFFFFFFFFFFF+1","checked":true}"#,
        );
        let checked = session.frame().calculator.unwrap();
        assert!(checked.error.unwrap().contains("overflow"));
        assert_eq!(checked.error_column, Some(17));
        request(
            &mut session,
            r#"{"action":"calculate","ticket":3,"input":"-7t/3t","checked":false}"#,
        );
        assert_eq!(
            session.frame().calculator.unwrap().value.as_deref(),
            Some("FFFFFFFFFFFFFFFE · -2t")
        );
        request(
            &mut session,
            r#"{"action":"calculate","ticket":4,"input":"@W:be+@W:le","checked":false}"#,
        );
        assert_eq!(
            session.frame().calculator.unwrap().value.as_deref(),
            Some("0000000000017F7E · 98174t")
        );

        request(
            &mut session,
            r#"{"action":"search","input":"80 FE","hex":true,"backward":false,"insensitive":false,"block":false}"#,
        );
        while session.editor.is_searching() {
            session.request(Request::SearchStep);
        }
        assert_eq!(session.editor.cursor(), FileOffset::new(0));
        request(
            &mut session,
            r#"{"action":"calculate","ticket":5,"input":"1+1","checked":false}"#,
        );
        request(&mut session, r#"{"action":"search_repeat"}"#);
        while session.editor.is_searching() {
            session.request(Request::SearchStep);
        }
        assert_eq!(session.editor.cursor(), FileOffset::new(2));
        request(&mut session, r#"{"action":"goto","input":"0"}"#);
        request(&mut session, r#"{"action":"begin"}"#);
        request(&mut session, r#"{"action":"key","input":"9"}"#);
        request(
            &mut session,
            r#"{"action":"calculate","ticket":6,"input":"@B","checked":false}"#,
        );
        assert_eq!(
            session.frame().calculator.unwrap().value.as_deref(),
            Some("0000000000000090 · 144t")
        );
        let cursor = session.editor.cursor();
        let generation = session.editor.document().generation();
        request(
            &mut session,
            r#"{"action":"calculate","ticket":7,"input":"1/0","checked":true}"#,
        );
        assert!(session.frame().calculator.unwrap().error.is_some());
        assert_eq!(session.editor.cursor(), cursor);
        assert_eq!(session.editor.document().generation(), generation);
        assert!(session.dirty());
        request(&mut session, r#"{"action":"undo"}"#);
        assert!(!session.dirty());
        request(&mut session, r#"{"action":"redo"}"#);
        assert!(session.dirty());
        request(&mut session, r#"{"action":"discard"}"#);
        assert_eq!(session.editor.document().source().as_slice(), source);

        request(&mut session, r#"{"action":"goto","input":"7"}"#);
        request(
            &mut session,
            r#"{"action":"calculate","ticket":8,"input":"@Q","checked":false}"#,
        );
        let eof = session.frame().calculator.unwrap();
        assert_eq!(eof.error.as_deref(), Some("Need 8 bytes at file offset 7"));
        assert_eq!(session.editor.cursor(), FileOffset::new(7));
        assert_eq!(session.editor.document().source().as_slice(), source);
    }

    #[test]
    fn offset_table_follows_and_returns_above_four_gib_without_narrowing() {
        const TARGET: u64 = 1 << 32;

        struct SparseSource;

        impl ByteSource for SparseSource {
            fn len(&self) -> u64 {
                TARGET + 16
            }

            fn read_at(&mut self, offset: FileOffset, out: &mut [u8]) -> std::io::Result<usize> {
                if offset.get() > self.len() {
                    return Err(std::io::Error::new(
                        std::io::ErrorKind::InvalidInput,
                        "offset exceeds source length",
                    ));
                }
                let count =
                    usize::try_from((self.len() - offset.get()).min(out.len() as u64)).unwrap();
                out[..count].fill(0);
                let pointer = TARGET.to_le_bytes();
                for (index, byte) in out[..count].iter_mut().enumerate() {
                    let absolute = offset.get() + index as u64;
                    if let Ok(pointer_index) = usize::try_from(absolute)
                        && let Some(value) = pointer.get(pointer_index)
                    {
                        *byte = *value;
                    }
                }
                Ok(count)
            }
        }

        let mut session = Session::new(SparseSource);
        request(&mut session, r#"{"action":"offset_table","visible":true}"#);
        let table = session.frame().offset_table.unwrap();
        assert_eq!(table.source, "0000000000000000");
        assert_eq!(table.rows[3].little.as_deref(), Some("0000000100000000"));
        request(
            &mut session,
            r#"{"action":"offset_navigate","width":"qword","order":"little","relative":false,"decode":false}"#,
        );
        assert_eq!(session.editor.cursor(), FileOffset::new(TARGET));
        assert_eq!(session.frame().cursor, "0000000100000000");
        request(&mut session, r#"{"action":"named","id":"navigate.return"}"#);
        assert_eq!(session.editor.cursor(), FileOffset::new(0));
        assert_eq!(session.frame().cursor, "0000000000000000");

        request(
            &mut session,
            &format!(r#"{{"action":"goto","input":"{TARGET:X}"}}"#),
        );
        request(&mut session, r#"{"action":"bookmark","operation":"store"}"#);
        request(&mut session, r#"{"action":"goto","input":"0"}"#);
        request(
            &mut session,
            r#"{"action":"bookmark","operation":"select","slot":1}"#,
        );
        assert_eq!(session.editor.cursor(), FileOffset::new(TARGET));
        assert_eq!(session.frame().cursor, "0000000100000000");

        request(
            &mut session,
            &format!(r#"{{"action":"goto","input":"{:X}"}}"#, TARGET + 15),
        );
        let before = session.frame();
        request(
            &mut session,
            r#"{"action":"offset_navigate","width":"qword","order":"little","relative":false,"decode":false}"#,
        );
        let rejected = session.frame();
        assert!(rejected.request_failed);
        assert_eq!(rejected.cursor, before.cursor);
        assert_eq!(rejected.mode, before.mode);
        assert!(
            rejected.status.contains("exceeds document length"),
            "{}",
            rejected.status
        );
        assert!(!rejected.dirty);
    }

    #[test]
    fn inspection_pages_records_and_restores_the_selected_navigation_origin() {
        // Pages 65 and 66 are beyond the eager 4,096-row budget.
        const RELOCATIONS: usize = 4096 + 130;
        let header = (28 + 4 * RELOCATIONS).next_multiple_of(16);
        let declared = header + 2;
        let mut bytes = vec![0_u8; declared];
        let put16 = |bytes: &mut [u8], at: usize, value: u16| {
            bytes[at..at + 2].copy_from_slice(&value.to_le_bytes());
        };
        bytes[..2].copy_from_slice(b"MZ");
        put16(&mut bytes, 2, (declared % 512) as u16);
        put16(&mut bytes, 4, declared.div_ceil(512) as u16);
        put16(&mut bytes, 6, RELOCATIONS as u16);
        put16(&mut bytes, 8, (header / 16) as u16);
        put16(&mut bytes, 24, 28);
        // The last relocation deliberately has no file-backed target.
        put16(&mut bytes, 28 + 4 * (RELOCATIONS - 1), u16::MAX);
        put16(&mut bytes, 28 + 4 * (RELOCATIONS - 1) + 2, u16::MAX);

        let mut session = Session::new(MemorySource::new(bytes));
        request(
            &mut session,
            r#"{"action":"inspect","visible":true,"record_page":65}"#,
        );
        let inspection = session.frame().analysis.unwrap();
        assert_eq!(inspection.record_total, RELOCATIONS);
        assert_eq!(inspection.record_pages, 67);
        assert_eq!(inspection.record_page, 65);
        assert_eq!(inspection.records.len(), 64);
        assert_eq!(inspection.records[0].index, 4160);
        assert_eq!(inspection.records[63].index, 4223);
        assert_eq!(inspection.selected_record, 4160);
        let token = inspection.token;

        session.request(
            serde_json::from_value(serde_json::json!({
                "action": "inspect_navigate",
                "index": 4161,
                "target": false,
                "token": token,
            }))
            .unwrap(),
        );
        assert_eq!(session.editor.cursor(), FileOffset::new(28 + 4 * 4161));
        assert!(session.frame().analysis.is_none());
        request(&mut session, r#"{"action":"named","id":"navigate.return"}"#);
        let inspection = session.frame().analysis.unwrap();
        assert_eq!(session.editor.cursor(), FileOffset::new(0));
        assert_eq!(inspection.record_page, 65);
        assert_eq!(inspection.selected_record, 4161);

        request(
            &mut session,
            r#"{"action":"inspect","visible":true,"record_page":66}"#,
        );
        let token = session.frame().analysis.unwrap().token;
        session.request(
            serde_json::from_value(serde_json::json!({
                "action": "inspect_navigate",
                "index": RELOCATIONS - 1,
                "target": true,
                "token": token,
            }))
            .unwrap(),
        );
        let frame = session.frame();
        assert!(frame.request_failed);
        assert!(frame.status.contains("no file-backed target"));
        assert_eq!(frame.cursor, "0000000000000000");
        let inspection = frame.analysis.unwrap();
        assert_eq!(inspection.record_page, 66);
        assert_eq!(inspection.selected_record, RELOCATIONS - 1);
    }

    #[test]
    fn inspection_rejects_a_selection_from_an_older_analysis_snapshot() {
        let mut bytes = vec![0_u8; 64];
        bytes[..2].copy_from_slice(b"MZ");
        bytes[2..4].copy_from_slice(&64_u16.to_le_bytes());
        bytes[4..6].copy_from_slice(&1_u16.to_le_bytes());
        bytes[8..10].copy_from_slice(&2_u16.to_le_bytes());
        let mut session = Session::new(MemorySource::new(bytes));
        request(&mut session, r#"{"action":"inspect","visible":true}"#);
        let token = session.frame().analysis.unwrap().token;

        request(
            &mut session,
            r#"{"action":"named","id":"analysis.set-architecture","arguments":{"mode":"x86-64"}}"#,
        );
        let cursor = session.editor.cursor();
        assert!(session.analysis_return.is_none());
        session.request(
            serde_json::from_value(serde_json::json!({
                "action": "inspect_navigate",
                "index": 0,
                "target": false,
                "token": token,
            }))
            .unwrap(),
        );

        let frame = session.frame();
        assert!(frame.request_failed);
        assert!(frame.status.contains("selection is stale"));
        assert_eq!(session.editor.cursor(), cursor);
        assert!(session.analysis_return.is_none());
        assert!(frame.analysis.is_some());
    }

    #[test]
    fn browser_strings_f5_goto_keeps_the_collection_for_return() {
        let bytes = b"first-name\0second-name\0".to_vec();
        let mut session = Session::new(MemorySource::new(bytes.clone()));
        session.request(Request::StringsOpen {
            ticket: 47,
            encoding: "ascii".into(),
            minimum: 4,
            scope: "file".into(),
            policy: "printable".into(),
            filter: String::new(),
        });
        while session.frame().strings.unwrap().state == "scanning" {
            session.request(Request::StringsStep { ticket: 47 });
        }
        session.request(Request::StringsGoto {
            ticket: 47,
            input: "FFFF".into(),
        });
        assert!(session.frame().request_failed);
        assert!(session.frame().strings.is_some());
        assert_eq!(session.editor.cursor(), FileOffset::new(0));

        session.request(Request::StringsGoto {
            ticket: 47,
            input: "10".into(),
        });
        assert!(!session.frame().request_failed);
        assert!(session.frame().strings.is_none());
        assert_eq!(session.editor.cursor(), FileOffset::new(0x10));
        request(&mut session, r#"{"action":"named","id":"navigate.return"}"#);
        assert_eq!(session.editor.cursor(), FileOffset::new(0));
        assert_eq!(session.frame().strings.unwrap().ticket, 47);
        assert_eq!(session.editor.document().source().as_slice(), bytes);
        assert!(!session.dirty());
    }

    #[test]
    fn browser_strings_are_ticketed_paged_and_restore_the_selected_context() {
        let bytes = b"word\0".repeat(513);
        let mut session = Session::new(MemorySource::new(bytes.clone()));
        request(
            &mut session,
            r#"{"action":"strings_open","ticket":41,"encoding":"ascii","minimum":4,"scope":"file","policy":"printable","filter":"w?rd"}"#,
        );
        let first = session.frame().strings.unwrap();
        assert_eq!((first.ticket, first.state), (41, "scanning"));
        assert_eq!(
            (first.range_start.as_str(), first.range_length.as_str()),
            ("0000000000000000", "A05")
        );
        assert!(!session.dirty());

        while session
            .editor
            .strings()
            .is_some_and(|scan| scan.progress() == StringProgress::Scanning)
        {
            session.request(Request::StringsStep { ticket: 41 });
        }
        let page = session.frame().strings.unwrap();
        assert_eq!(page.state, "more");
        assert_eq!(page.rows.len(), 512);
        assert!(page.has_next && !page.has_previous);
        assert_eq!(page.rows[1].offset, "0000000000000005");

        session.request(Request::StringsNavigate {
            ticket: 41,
            index: 1,
            references: false,
        });
        assert_eq!(session.editor.cursor(), FileOffset::new(5));
        assert!(session.frame().strings.is_none());
        request(&mut session, r#"{"action":"named","id":"navigate.return"}"#);
        let returned = session.frame().strings.unwrap();
        assert_eq!((returned.page.as_str(), returned.selected), ("1", 1));
        assert_eq!(session.editor.cursor(), FileOffset::new(0));

        session.request(Request::StringsPage {
            ticket: 41,
            backward: false,
        });
        while session
            .editor
            .strings()
            .is_some_and(|scan| scan.progress() == StringProgress::Scanning)
        {
            session.request(Request::StringsStep { ticket: 41 });
        }
        let last = session.frame().strings.unwrap();
        assert_eq!(last.page, "2");
        assert_eq!(last.rows.len(), 1);
        assert_eq!(last.rows[0].offset, "0000000000000A00");
        assert!(last.has_previous && !last.has_next);
        assert!(!session.dirty());

        session.request(Request::StringsCancel);
        assert!(session.frame().strings.is_none());
        let mut actual = vec![0; bytes.len()];
        session
            .editor
            .document_mut()
            .read_at(FileOffset::new(0), &mut actual)
            .unwrap();
        assert_eq!(actual, bytes);
    }

    #[test]
    fn browser_strings_find_checked_references_and_restore_the_list() {
        let mut bytes = vec![0_u8; 0x50];
        bytes[..5].copy_from_slice(&[0xe9, 0x1b, 0, 0, 0]);
        bytes[0x20..0x25].copy_from_slice(b"Alpha");
        let mut session = Session::new(MemorySource::new(bytes));
        session.request(Request::Mode { mode: "hex".into() });
        request(
            &mut session,
            r#"{"action":"named","id":"analysis.set-architecture","arguments":{"mode":"x86-64"}}"#,
        );
        session.request(Request::StringsOpen {
            ticket: 42,
            encoding: "ascii".into(),
            minimum: 4,
            scope: "file".into(),
            policy: "printable".into(),
            filter: "Alpha".into(),
        });
        while session.frame().strings.unwrap().state == "scanning" {
            session.request(Request::StringsStep { ticket: 42 });
        }
        let index = session.frame().strings.unwrap().rows[0].index;

        session.request(Request::StringsNavigate {
            ticket: 42,
            index,
            references: true,
        });
        while session.frame().searching {
            session.request(Request::SearchStep);
        }
        let hit = session.frame();
        assert_eq!(hit.status, "Match at 0000000000000000");
        assert_eq!(
            (hit.cursor.as_str(), hit.mode),
            ("0000000000000000", "Decode")
        );
        assert!(hit.strings.is_none());

        request(&mut session, r#"{"action":"named","id":"navigate.return"}"#);
        let returned = session.frame();
        assert_eq!(returned.cursor, "0000000000000000");
        assert_eq!(returned.mode, "Hex");
        assert_eq!(returned.strings.unwrap().selected, index);
    }

    #[test]
    fn browser_strings_expose_every_portable_encoding_with_exact_spans() {
        let mut utf16le = Vec::new();
        let mut utf16be = Vec::new();
        for word in "AЖ🦀Z".encode_utf16() {
            utf16le.extend_from_slice(&word.to_le_bytes());
            utf16be.extend_from_slice(&word.to_be_bytes());
        }
        utf16le.extend_from_slice(&0_u16.to_le_bytes());
        utf16be.extend_from_slice(&0_u16.to_be_bytes());
        for (encoding, bytes, preview, offset, length) in [
            ("ascii", b"\0Alpha\0".to_vec(), "Alpha", 1, 5),
            ("cp437", b"\0Caf\x82\0".to_vec(), "Café", 1, 4),
            (
                "cp866",
                b"\0\x8f\xe0\xa8\xa2\xa5\xe2\0".to_vec(),
                "Привет",
                1,
                6,
            ),
            (
                "utf8",
                [vec![0], "AЖ🦀Z".as_bytes().to_vec(), vec![0]].concat(),
                "AЖ🦀Z",
                1,
                8,
            ),
            ("utf16le", utf16le, "AЖ🦀Z", 0, 10),
            ("utf16be", utf16be, "AЖ🦀Z", 0, 10),
        ] {
            let mut session = Session::new(MemorySource::new(bytes));
            request(
                &mut session,
                &format!(
                    r#"{{"action":"strings_open","ticket":1,"encoding":"{encoding}","minimum":4,"scope":"file","policy":"printable","filter":""}}"#
                ),
            );
            session.request(Request::StringsStep { ticket: 1 });
            let frame = session.frame().strings.unwrap();
            assert_eq!(frame.state, "complete", "{encoding}");
            assert_eq!(frame.rows.len(), 1, "{encoding}");
            assert_eq!(frame.rows[0].offset, format!("{offset:016X}"), "{encoding}");
            assert_eq!(frame.rows[0].length, format!("{length:X}"), "{encoding}");
            assert_eq!(frame.rows[0].preview, preview, "{encoding}");
            assert!(!session.dirty());
        }
    }

    #[test]
    fn browser_strings_select_hiew_masks_with_exact_byte_spans() {
        let mut bytes = vec![0; 96];
        bytes[..3].copy_from_slice(b"ABC");
        bytes[16..24].copy_from_slice(b"E\0v\0e\0n\0");
        bytes[33..39].copy_from_slice(b"O\0d\0d\0");
        let all: &[(&str, &str, &str, &str)] = &[
            ("0000000000000000", "3", "ASCII", "ABC"),
            ("0000000000000010", "8", "Unicode/Even", "Even"),
            ("0000000000000021", "6", "Unicode/Odd", "Odd"),
        ];
        let mut session = Session::new(MemorySource::new(bytes));
        for (index, (mask, expected)) in [
            ("A01", all),
            ("A--", &all[..1]),
            ("-0-", &all[1..2]),
            ("--1", &all[2..]),
            ("-01", &all[1..]),
        ]
        .into_iter()
        .enumerate()
        {
            let ticket = index as u32 + 1;
            request(
                &mut session,
                &format!(
                    r#"{{"action":"strings_open","ticket":{ticket},"encoding":"{mask}","minimum":4,"scope":"file","policy":"printable","filter":""}}"#
                ),
            );
            session.request(Request::StringsStep { ticket });
            let frame = session.frame().strings.unwrap();
            assert_eq!(frame.state, "complete");
            assert_eq!(frame.encoding, mask);
            assert_eq!(
                frame
                    .rows
                    .iter()
                    .map(|row| (
                        row.offset.as_str(),
                        row.length.as_str(),
                        row.encoding.as_str(),
                        row.preview.as_str(),
                    ))
                    .collect::<Vec<_>>(),
                expected,
            );
        }
        session.request(Request::StringsCancel);
        assert!(session.frame().strings.is_none());
        assert_eq!(session.editor.cursor(), FileOffset::new(0));
        assert!(!session.dirty());
    }

    #[test]
    fn browser_strings_preserve_u64_offsets_and_reject_stale_navigation() {
        use std::io;

        const START: u64 = u32::MAX as u64 + 5;
        struct Sparse;
        impl ByteSource for Sparse {
            fn len(&self) -> u64 {
                START + 16
            }

            fn read_at(&mut self, offset: FileOffset, output: &mut [u8]) -> io::Result<usize> {
                output.fill(0);
                let value = b"above4g\0";
                for (index, byte) in output.iter_mut().enumerate() {
                    let at = offset.get() + index as u64;
                    if let Some(source) =
                        at.checked_sub(START).and_then(|at| value.get(at as usize))
                    {
                        *byte = *source;
                    }
                }
                Ok(output.len())
            }
        }

        let mut session = Session::new(Sparse);
        request(
            &mut session,
            &format!(
                r#"{{"action":"named","id":"block.select-file-range","arguments":{{"offset":{START},"length":8}}}}"#
            ),
        );
        request(
            &mut session,
            r#"{"action":"strings_open","ticket":9,"encoding":"utf8","minimum":4,"scope":"selection","policy":"alphanumeric","filter":"above*"}"#,
        );
        session.request(Request::StringsStep { ticket: 9 });
        let frame = session.frame().strings.unwrap();
        assert_eq!(frame.state, "complete");
        assert_eq!(frame.rows[0].offset, "0000000100000004");
        assert_eq!(frame.rows[0].preview, "above4g");

        session
            .editor
            .document_mut()
            .overwrite(FileOffset::new(START), b"A")
            .unwrap();
        let stale = session.frame().strings.unwrap();
        assert_eq!(stale.state, "stale");
        let cursor = session.editor.cursor();
        let generation = session.editor.document().generation();
        session.request(Request::StringsNavigate {
            ticket: 9,
            index: 0,
            references: false,
        });
        let rejected = session.frame();
        assert!(rejected.request_failed);
        assert_eq!(session.editor.cursor(), cursor);
        assert_eq!(session.editor.document().generation(), generation);
        assert!(rejected.strings.is_some());
    }

    #[test]
    fn browser_lists_show_the_bytes_of_a_name() {
        // The name of a resource and two characters of a resource string.
        const NAME: usize = 0x400 + 0x140;
        let mut bytes = pe_checksum_fixture::resource_store_sample(0x14c);
        pe_checksum_fixture::word(&mut bytes, 0x470 + 12, 1);
        pe_checksum_fixture::word(&mut bytes, 0x470 + 14, 0);
        pe_checksum_fixture::dword(&mut bytes, 0x470 + 16, 0x8000_0140);
        for (index, unit) in [3, 0x61, 1, 0x200b].into_iter().enumerate() {
            pe_checksum_fixture::word(&mut bytes, NAME + 2 * index, unit);
        }
        let mut session = Session::new(MemorySource::new(bytes));
        request(&mut session, r#"{"action":"inspect","visible":true}"#);
        let inspection = session.frame().analysis.unwrap();
        let shown: Vec<_> = inspection
            .records
            .iter()
            .map(|record| format!("{} {}", record.name, record.detail))
            .collect();
        let text = r#"name "a\x01\x00\x0B\x20""#;
        assert!(shown.iter().any(|row| row.contains(text)), "{shown:#?}");

        let mut bytes = pe_checksum_fixture::string_table_sample(0x14c);
        pe_checksum_fixture::word(&mut bytes, 0x502, 1);
        pe_checksum_fixture::word(&mut bytes, 0x504, 0x5c);
        let mut session = Session::new(MemorySource::new(bytes));
        request(&mut session, r#"{"action":"inspect","visible":true}"#);
        request(
            &mut session,
            r#"{"action":"inspect_resources","visible":true,"page":0}"#,
        );
        let strings = session.frame().analysis.unwrap().resource_strings;
        assert_eq!(strings.rows[0].value, r"\x01\x00\\pha");
    }

    #[test]
    fn browser_pe_resource_strings_keep_record_and_value_targets_distinct() {
        let bytes = pe_checksum_fixture::string_table_sample(0x14c);
        let mut session = Session::new(MemorySource::new(bytes.clone()));
        request(&mut session, r#"{"action":"inspect","visible":true}"#);
        request(
            &mut session,
            r#"{"action":"inspect_resources","visible":true,"page":0}"#,
        );
        let inspection = session.frame().analysis.unwrap();
        let resources = inspection.resource_strings;
        assert!(resources.visible);
        assert_eq!((resources.total, resources.pages), (48, 1));
        let alpha = resources
            .rows
            .iter()
            .find(|row| row.id == 0 && row.language == 1033)
            .unwrap();
        assert_eq!(alpha.record_offset, "0000000000000500");
        assert_eq!(alpha.record_length, "C");
        assert_eq!(alpha.target_offset.as_deref(), Some("0000000000000502"));
        assert_eq!(alpha.target_length.as_deref(), Some("A"));
        assert_eq!(alpha.value, "Alpha");
        let index = alpha.index;
        let token = inspection.token;

        session.request(
            serde_json::from_value(serde_json::json!({
                "action": "inspect_navigate",
                "index": index,
                "target": true,
                "token": token,
                "resource": true,
            }))
            .unwrap(),
        );
        assert_eq!(session.editor.cursor(), FileOffset::new(0x502));
        assert!(session.frame().analysis.is_none());
        request(&mut session, r#"{"action":"named","id":"navigate.return"}"#);
        let returned = session.frame().analysis.unwrap();
        assert!(returned.resource_strings.visible);
        assert_eq!(session.editor.cursor(), FileOffset::new(0));

        let empty = returned
            .resource_strings
            .rows
            .iter()
            .find(|row| row.id == 2 && row.language == 1033)
            .unwrap();
        assert_eq!(empty.record_length, "2");
        assert!(empty.target_offset.is_none());
        assert!(empty.value.is_empty());
        assert!(!session.dirty());
        let mut actual = vec![0; bytes.len()];
        session
            .editor
            .document_mut()
            .read_at(FileOffset::new(0), &mut actual)
            .unwrap();
        assert_eq!(actual, bytes);
    }

    #[test]
    fn browser_pe_resource_strings_keep_malformed_payloads_visible_but_unfollowable() {
        let mut bytes = pe_checksum_fixture::string_table_sample(0x14c);
        pe_checksum_fixture::word(&mut bytes, 0x502, 0xd800);
        let mut session = Session::new(MemorySource::new(bytes));
        request(&mut session, r#"{"action":"inspect","visible":true}"#);
        request(
            &mut session,
            r#"{"action":"inspect_resources","visible":true}"#,
        );
        let resources = session.frame().analysis.unwrap().resource_strings;
        let invalid = resources
            .rows
            .iter()
            .find(|row| row.id == 0 && row.language == 1033)
            .unwrap();
        assert_eq!(invalid.status, "unsupported");
        assert_eq!(invalid.value, "Invalid UTF-16");
        assert_eq!(invalid.record_offset, "0000000000000500");
        assert_eq!(invalid.record_length, "C");
        assert!(invalid.target_offset.is_none());
        assert!(!session.dirty());
    }

    fn current_bytes(session: &mut Session<MemorySource>) -> Vec<u8> {
        let length = session.editor.document().len() as usize;
        let mut bytes = vec![0; length];
        assert_eq!(
            session
                .editor
                .document_mut()
                .read_at(FileOffset::new(0), &mut bytes)
                .unwrap(),
            length
        );
        bytes
    }

    #[test]
    fn browser_structural_copy_stream_reconstructs_insertions_and_deletions() {
        let source = b"ABCD".to_vec();
        let mut session = Session::new(MemorySource::new(source.clone()));
        request(&mut session, r#"{"action":"begin"}"#);
        request(
            &mut session,
            r#"{"action":"named","id":"edit.insert-fill","arguments":{"length":"2","byte":88}}"#,
        );
        request(&mut session, r#"{"action":"goto","input":"3"}"#);
        request(
            &mut session,
            r#"{"action":"named","id":"edit.delete-bytes","arguments":{"length":"1"}}"#,
        );
        let expected = current_bytes(&mut session);
        assert_eq!(expected, b"XXACD");

        assert_eq!(session.start_copy_export().unwrap(), expected.len() as u64);
        let mut reconstructed = Vec::new();
        loop {
            match session.step_copy_export().unwrap() {
                CopyChunk::Source(range) => reconstructed.extend_from_slice(
                    &source[range.offset.get() as usize..(range.offset.get() + range.len) as usize],
                ),
                CopyChunk::Bytes(bytes) => reconstructed.extend_from_slice(&bytes),
                CopyChunk::Complete => break,
            }
        }
        assert_eq!(reconstructed, expected);

        assert_eq!(session.start_copy_export().unwrap(), expected.len() as u64);
        session.cancel_copy_export();
        assert!(session.step_copy_export().is_err());
    }

    #[test]
    fn browser_save_rebases_later_edits_on_materialized_session_bytes() {
        let mut session = Session::new(MemorySource::new(b"ABCD".to_vec()));
        request(&mut session, r#"{"action":"begin"}"#);
        request(
            &mut session,
            r#"{"action":"named","id":"edit.write-byte","arguments":{"byte":88}}"#,
        );
        let saved = current_bytes(&mut session);
        assert_eq!(saved, b"XBCD");

        session.complete_save(MemorySource::new(saved));
        let frame = session.frame();
        assert!(!frame.editing);
        assert!(!frame.dirty);
        assert!(frame.status.contains("download a copy before closing"));

        request(&mut session, r#"{"action":"begin"}"#);
        request(&mut session, r#"{"action":"goto","input":"1"}"#);
        request(
            &mut session,
            r#"{"action":"named","id":"edit.write-byte","arguments":{"byte":89}}"#,
        );
        assert_eq!(current_bytes(&mut session), b"XYCD");
    }

    #[test]
    fn browser_structural_copy_stream_bounds_multi_megabyte_edits_above_four_gib() {
        use std::io;

        const START: u64 = u32::MAX as u64 + 9;
        const INSERTED: u64 = 2 * 1024 * 1024 + 3;

        struct SparseSource {
            largest_read: usize,
        }

        impl ByteSource for SparseSource {
            fn len(&self) -> u64 {
                START + 1
            }

            fn read_at(&mut self, offset: FileOffset, output: &mut [u8]) -> io::Result<usize> {
                if output.len() > MAX_READ_BYTES || offset.get() > self.len() {
                    return Err(io::Error::new(
                        io::ErrorKind::InvalidInput,
                        "invalid bounded sparse read",
                    ));
                }
                self.largest_read = self.largest_read.max(output.len());
                let count =
                    usize::try_from((self.len() - offset.get()).min(output.len() as u64)).unwrap();
                for (index, byte) in output[..count].iter_mut().enumerate() {
                    *byte = offset.get().wrapping_add(index as u64) as u8;
                }
                Ok(count)
            }
        }

        let mut session = Session::new(SparseSource { largest_read: 0 });
        request(&mut session, r#"{"action":"begin"}"#);
        request(
            &mut session,
            &format!(r#"{{"action":"goto","input":"{START:X}"}}"#),
        );
        request(
            &mut session,
            &format!(
                r#"{{"action":"named","id":"edit.insert-fill","arguments":{{"length":{INSERTED},"byte":165}}}}"#
            ),
        );

        assert_eq!(session.start_copy_export().unwrap(), START + 1 + INSERTED);
        let mut source_ranges = Vec::new();
        let mut replacement_bytes = 0_u64;
        let mut replacement_chunks = 0;
        loop {
            match session.step_copy_export().unwrap() {
                CopyChunk::Source(range) => source_ranges.push(range),
                CopyChunk::Bytes(bytes) => {
                    assert!(!bytes.is_empty());
                    assert!(bytes.len() <= MAX_READ_BYTES);
                    assert!(bytes.iter().all(|byte| *byte == 0xa5));
                    replacement_bytes += bytes.len() as u64;
                    replacement_chunks += 1;
                }
                CopyChunk::Complete => break,
            }
        }
        assert_eq!(
            source_ranges,
            [
                FileRange {
                    offset: FileOffset::new(0),
                    len: START,
                },
                FileRange {
                    offset: FileOffset::new(START),
                    len: 1,
                },
            ]
        );
        assert_eq!(replacement_bytes, INSERTED);
        assert_eq!(
            replacement_chunks,
            usize::try_from(INSERTED.div_ceil(MAX_READ_BYTES as u64)).unwrap()
        );
        assert!(session.editor.document().source().largest_read <= MAX_READ_BYTES);

        session.start_copy_export().unwrap();
        session
            .editor
            .document_mut()
            .insert_fill(FileOffset::new(START), 1, 0x5a)
            .unwrap();
        assert!(session.step_copy_export().is_err());
    }

    #[test]
    fn browser_block_transfer_is_checked_and_published_as_one_undoable_edit() {
        let mut session = Session::new(MemorySource::new(b"ABCDEF".to_vec()));
        request(
            &mut session,
            r#"{"action":"named","id":"block.select-file-range","arguments":{"offset":1,"length":2}}"#,
        );
        request(&mut session, r#"{"action":"goto","input":"4"}"#);
        session.request(Request::BlockTransferOpen {
            ticket: 7,
            transfer: "copy".into(),
            placement: "insert".into(),
        });
        for _ in 0..16 {
            if session.frame().block_transfer.unwrap().state == "ready" {
                break;
            }
            session.request(Request::BlockTransferStep { ticket: 7 });
        }
        assert_eq!(session.frame().block_transfer.unwrap().state, "ready");
        session.request(Request::BlockTransferApply { ticket: 7 });
        assert_eq!(current_bytes(&mut session), b"ABCDBCEF");
        session.request(Request::Undo);
        assert_eq!(current_bytes(&mut session), b"ABCDEF");
        session.request(Request::Redo);
        assert_eq!(current_bytes(&mut session), b"ABCDBCEF");
    }

    #[test]
    fn browser_takes_back_one_pending_change() {
        let mut session = Session::new(MemorySource::new(b"ABCDEFGH".to_vec()));
        let read = |session: &mut Session<MemorySource>| {
            let mut bytes = vec![0; session.editor.document().len() as usize];
            let document = session.editor.document_mut();
            document.read_at(FileOffset::new(0), &mut bytes).unwrap();
            bytes
        };
        request(&mut session, r#"{"action":"begin"}"#);
        request(
            &mut session,
            r#"{"action":"named","id":"edit.insert-fill","arguments":{"length":"2","byte":88}}"#,
        );
        session
            .editor
            .dispatch(Command::Goto(FileOffset::new(7)))
            .unwrap();
        session.editor.dispatch(Command::WriteByte(b'!')).unwrap();
        assert_eq!(read(&mut session), b"XXABCDE!GH");
        request(&mut session, r#"{"action":"patch_open","ticket":4}"#);
        assert_eq!(session.frame().patch_review.unwrap().total, 2);
        request(
            &mut session,
            r#"{"action":"patch_take_back","ticket":4,"index":0}"#,
        );
        assert_eq!(read(&mut session), b"ABCDE!GH");
        let review = session.frame().patch_review.unwrap();
        assert_eq!(
            (review.total, review.state, review.visible),
            (1, "ready", true)
        );
        request(
            &mut session,
            r#"{"action":"patch_take_back","ticket":4,"index":1}"#,
        );
        assert!(session.frame().request_failed);
        request(&mut session, r#"{"action":"undo"}"#);
        assert_eq!(read(&mut session), b"XXABCDE!GH");
    }

    #[test]
    fn browser_patch_review_exports_jsonl_and_rejects_stale_or_canceled_work() {
        let mut session = Session::new(MemorySource::new(b"ABCD".to_vec()));
        request(&mut session, r#"{"action":"begin"}"#);
        request(
            &mut session,
            r#"{"action":"named","id":"edit.insert-fill","arguments":{"length":"1","byte":88}}"#,
        );
        session.request(Request::PatchOpen { ticket: 11 });
        let review = session.frame().patch_review.unwrap();
        assert_eq!(review.state, "ready");
        assert_eq!(
            (review.source_length.as_str(), review.target_length.as_str()),
            ("4", "5")
        );

        session.start_patch_export(11).unwrap();
        let mut encoded = Vec::new();
        for _ in 0..64 {
            let (complete, bytes) = session.step_patch_export().unwrap();
            encoded.extend(bytes);
            if complete {
                break;
            }
        }
        let records = std::str::from_utf8(&encoded)
            .unwrap()
            .lines()
            .map(|line| serde_json::from_str::<Value>(line).unwrap())
            .collect::<Vec<_>>();
        assert_eq!(records.first().unwrap()["format"], "hiewbie-patch");
        assert_eq!(records.first().unwrap()["target_length"], 5);
        assert_eq!(records.last().unwrap()["type"], "end");

        session.request(Request::PatchOpen { ticket: 12 });
        session.start_patch_export(12).unwrap();
        session.cancel_patch_export();
        assert!(session.step_patch_export().is_err());

        session.request(Request::PatchOpen { ticket: 13 });
        session.request(Request::Named {
            id: "edit.insert-fill".into(),
            arguments: serde_json::from_value(serde_json::json!({"length": 1, "byte": 89}))
                .unwrap(),
        });
        assert!(session.start_patch_export(13).is_err());
        assert_eq!(session.frame().patch_review.unwrap().state, "stale");
    }
}
