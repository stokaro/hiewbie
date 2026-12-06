use std::sync::Arc;

use hiewbie_core::codepage::{LegacyCodePage, encode_cp437, pc_glyph};
use hiewbie_core::extensions::Catalog;
use hiewbie_core::formats::{Endian, FileRange, HeaderFieldValue};
use hiewbie_core::screen::encode_body;
use hiewbie_core::{
    AssemblyPadding, AssemblyPatch, AssemblySpan, BRANCH_LABELS, BookmarkCommand, BookmarkMark,
    BookmarkViewport, ByteSource, Command, CommandScript, CursorOffsetTarget, Document,
    DocumentRevision, Editor, Effect, FileOffset, HexSearchPattern, InstructionSearchPart,
    InstructionSearchStep, IntegerTarget, IntegerWidth, MAX_READ_BYTES, ReferenceDomain,
    ReferenceList, ReferenceListProgress, ReferenceScope, ScriptPlayback, ScriptStep, SearchCase,
    SearchDirection, SearchProgress, SearchRepeat, SearchRequest, ViewMode, resolve_command,
};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use crate::command_catalog::{Support, support};
use crate::text::{LineFeed, TextEncoding, TextOptions};

#[derive(Deserialize)]
#[serde(tag = "action", rename_all = "snake_case")]
pub(crate) enum Request {
    Named {
        id: String,
        #[serde(default)]
        arguments: Map<String, Value>,
    },
    Resize {
        columns: u16,
        rows: u16,
    },
    Mode {
        mode: String,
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
    Point {
        hit: PointerHit,
        anchor: Option<u64>,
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
    Search {
        input: String,
        hex: bool,
        backward: bool,
        #[serde(default)]
        insensitive: bool,
        #[serde(default)]
        block: bool,
    },
    InstructionSearch {
        input: String,
        #[serde(default)]
        by_byte: bool,
        #[serde(default)]
        backward: bool,
    },
    SearchRepeat,
    SearchReverse,
    SearchStep,
    ReferenceStep,
    SearchCancel,
    MacroStep,
    MacroCancel,
    MarkBlock,
    TextOptions {
        encoding: TextEncoding,
        line_feed: LineFeed,
        wrap: bool,
        tabs: bool,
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
    InspectNavigate {
        index: usize,
        target: bool,
        token: String,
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
    RegisterExtension {
        input: String,
    },
    RunExtension {
        index: usize,
    },
}

#[derive(Clone, Copy, Debug, Serialize)]
#[serde(rename_all = "snake_case")]
enum Style {
    Plain,
    Edge,
    Selected,
    Changed,
    Marked,
    Caret,
    Search,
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
    incomplete_reason: Option<&'static str>,
    position: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    metadata_bytes_read: Option<usize>,
    has_previous: bool,
    rows: Vec<ReferenceRow>,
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
            incomplete_reason: list.incomplete_reason(),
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
    error: Option<String>,
    applied: bool,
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
    encoding_label: &'static str,
    line_feed: LineFeed,
    line_feed_label: &'static str,
    wrap: bool,
    tabs: bool,
    horizontal: usize,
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
    slice_offset: String,
    slice_length: String,
    selected_slice: Option<usize>,
    profile: String,
    profile_overridden: bool,
    profile_mode: Option<String>,
    arm_revision: Option<String>,
    instruction_order: Option<String>,
    raw: bool,
    problem: Option<String>,
    fields: Vec<AnalysisFieldFrame>,
    records: Vec<AnalysisRecordFrame>,
    record_page: usize,
    record_pages: usize,
    record_total: usize,
    selected_record: usize,
    slices: Vec<AnalysisSliceFrame>,
    truncated_fields: usize,
    truncated_records: usize,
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

fn encoded_search_request(
    bytes: Vec<u8>,
    insensitive: bool,
) -> Result<SearchRequest, hiewbie_core::Error> {
    if !insensitive {
        return SearchRequest::bytes(bytes);
    }
    let mut map = std::array::from_fn(|index| index as u8);
    for byte in b'A'..=b'Z' {
        map[usize::from(byte)] = byte.to_ascii_lowercase();
    }
    SearchRequest::mapped_bytes(bytes, Arc::new(map))
}

fn format_address(value: i128, width: usize) -> String {
    if value < 0 {
        format!("-{:0width$X}", value.unsigned_abs())
    } else {
        format!("{:0width$X}", value as u128)
    }
}

#[derive(Debug, Serialize)]
pub(crate) struct Frame {
    mode: &'static str,
    cursor: String,
    profile: String,
    file_offsets: bool,
    display_base: String,
    editing: bool,
    dirty: bool,
    generation: String,
    ascii_input: bool,
    low_nibble: bool,
    searching: bool,
    replaying: bool,
    reference_page: Option<ReferencePage>,
    #[serde(skip_serializing_if = "Option::is_none")]
    assembly_seed: Option<AssemblySeed>,
    assembly_review: Option<AssemblyReviewFrame>,
    #[serde(skip_serializing_if = "Option::is_none")]
    integer_review: Option<IntegerFrame>,
    calculator: Option<CalculatorFrame>,
    text: TextFrame,
    analysis: Option<AnalysisFrame>,
    offset_table: Option<OffsetTableFrame>,
    bookmarks: [char; 8],
    status: String,
    request_failed: bool,
    extensions: Vec<String>,
    block_marked: bool,
    columns: usize,
    lines: Vec<Vec<Cell>>,
}

impl Frame {
    pub(crate) fn export_screen(&self) -> Result<Vec<u8>, &'static str> {
        let rows = self
            .lines
            .iter()
            .map(|cells| cells.iter().skip(1).flat_map(|cell| cell.text.chars()));
        encode_body(self.columns - 1, rows)
    }
}

pub(crate) struct Session<S: ByteSource> {
    editor: Editor<S>,
    top: u64,
    columns: usize,
    rows: usize,
    low_nibble: bool,
    ascii_input: bool,
    text_options: TextOptions,
    text_horizontal: usize,
    status: String,
    request_failed: bool,
    extensions: Catalog,
    replay: Option<ScriptPlayback>,
    reference_visible: bool,
    reference_return: Option<(FileOffset, ViewMode)>,
    reference_selected: usize,
    assembly_seed: Option<AssemblySeed>,
    assembly_review: Option<AssemblyReview>,
    integer_review: Option<IntegerReview>,
    calculator: Option<CalculatorFrame>,
    analysis_visible: bool,
    analysis_record_page: usize,
    analysis_selected: usize,
    analysis_return: Option<(FileOffset, ViewMode)>,
    offsets_visible: bool,
}

impl<S: ByteSource> Session<S> {
    pub(crate) fn new(source: S) -> Self {
        Self {
            editor: Editor::new(Document::new(source), false).with_hiew_x86_decode(),
            top: 0,
            columns: 80,
            rows: 22,
            low_nibble: false,
            ascii_input: false,
            text_options: TextOptions::default(),
            text_horizontal: 0,
            status: String::new(),
            request_failed: false,
            extensions: Catalog::default(),
            replay: None,
            reference_visible: false,
            reference_return: None,
            reference_selected: 0,
            assembly_seed: None,
            assembly_review: None,
            integer_review: None,
            calculator: None,
            analysis_visible: false,
            analysis_record_page: 0,
            analysis_selected: 0,
            analysis_return: None,
            offsets_visible: false,
        }
    }

    pub(crate) fn error(&mut self, error: impl std::fmt::Display) {
        self.status = error.to_string();
        self.request_failed = true;
    }

    pub(crate) fn dirty(&self) -> bool {
        self.editor.document().is_dirty()
    }

    pub(crate) fn request_screen(&mut self) -> bool {
        self.replay.is_none()
            && matches!(
                self.editor.dispatch(Command::ExportScreen),
                Ok(Effect::ExportScreen)
            )
    }

    /// A packed list of the shared document's sorted overwrite ranges.
    pub(crate) fn export(&mut self) -> Result<Vec<u8>, hiewbie_core::Error> {
        if self.replay.is_some() {
            return Err(hiewbie_core::Error::Analysis(
                "Finish or cancel the macro first".into(),
            ));
        }
        self.editor.dispatch(Command::Save)?;
        let patches = self.editor.document().patches();
        let mut bytes = Vec::new();
        for patch in patches {
            bytes.extend_from_slice(&patch.offset.get().to_le_bytes());
            // The shared overlay's total payload is bounded at 1 MiB.
            bytes.extend_from_slice(&(patch.bytes.len() as u32).to_le_bytes());
            bytes.extend_from_slice(&patch.bytes);
        }
        Ok(bytes)
    }

    pub(crate) fn request(&mut self, request: Request) {
        self.request_failed = false;
        self.assembly_seed = None;
        if !matches!(
            request,
            Request::Resize { .. } | Request::IntegerApply { .. }
        ) {
            self.integer_review = None;
        }
        if self.replay.is_some()
            && !matches!(
                request,
                Request::MacroStep | Request::MacroCancel | Request::Resize { .. }
            )
        {
            return;
        }
        if !matches!(
            request,
            Request::SearchStep
                | Request::ReferenceStep
                | Request::MacroStep
                | Request::Resize { .. }
        ) {
            self.status.clear();
        }
        if let Err(error) = self.apply(request) {
            self.error(error);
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
            if let Support::Unsupported(reason) = support(command.id()) {
                return Err(format!(
                    "command {} ({}): {reason}",
                    index + 1,
                    command.id()
                ));
            }
        }
        if let Some(initial) = &script.initial {
            let initial = initial.validate(&mut self.editor)?;
            for (index, command) in initial.iter().enumerate() {
                if let Support::Unsupported(reason) = support(command.id()) {
                    return Err(format!(
                        "initial command {} ({}): {reason}",
                        index + 1,
                        command.id()
                    ));
                }
            }
            for command in initial {
                self.dispatch(command).map_err(|error| error.to_string())?;
            }
        }
        Ok(ScriptPlayback::new(commands))
    }

    fn step_macro(&mut self) {
        let Some(mut replay) = self.replay.take() else {
            return;
        };
        let step = replay.step(&mut self.editor).and_then(|step| match step {
            ScriptStep::Advance(command) => {
                self.dispatch(command)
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
            Request::Named { id, arguments } => {
                let command = resolve_command(&id, &arguments)
                    .map_err(|error| hiewbie_core::Error::Analysis(error.to_string()))?;
                match support(command.id()) {
                    Support::Editor => {}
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
            Request::Resize { columns, rows } => {
                self.columns = usize::from(columns).clamp(28, 180);
                self.rows = usize::from(rows).clamp(1, 80);
                return Ok(());
            }
            Request::Mode { mode } => Command::SetMode(match mode.as_str() {
                "text" => ViewMode::Text,
                "hex" => ViewMode::Hex,
                "decode" => ViewMode::Code,
                _ => return Err(hiewbie_core::Error::Analysis("invalid view mode".into())),
            }),
            Request::Cycle => Command::CycleMode,
            Request::MarkBlock => Command::ToggleBlock,
            Request::RegisterExtension { input } => {
                self.editor.dispatch(Command::OpenExtensions)?;
                self.extensions.register(&input)?;
                self.status = "Extension registered".into();
                return Ok(());
            }
            Request::RunExtension { index } => {
                let (_, operation) = self.extensions.entry(index).ok_or_else(|| {
                    hiewbie_core::Error::Analysis("Extension is no longer available".into())
                })?;
                Command::RunExtension(operation)
            }
            Request::Goto { input } => {
                self.capture_viewport();
                self.editor.goto_display_expression(&input)?;
                self.low_nibble = false;
                return Ok(());
            }
            Request::Point { hit, anchor } => return self.point(hit, anchor),
            Request::PointerReturn if !self.editor.is_editing() => Command::ReturnNavigation,
            Request::PointerReturn => return Ok(()),
            Request::Move {
                direction,
                row,
                page,
            } => {
                let direction = i64::from(direction.signum());
                if self.editor.mode() == ViewMode::Text {
                    let count = if page { self.rows } else { 1 };
                    let cursor = self.editor.cursor().get();
                    let next = crate::text::move_rows(
                        self.editor.document_mut(),
                        cursor,
                        direction as i8,
                        count,
                        self.columns.saturating_sub(1),
                        self.text_options,
                    )?;
                    self.editor.dispatch(Command::Goto(FileOffset::new(next)))?;
                    self.top = next;
                    return Ok(());
                } else if self.editor.mode() == ViewMode::Code {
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
                if self.editor.mode() == ViewMode::Hex && !self.ascii_input && self.low_nibble =>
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
                    && self.editor.mode() == ViewMode::Hex
                    && !self.ascii_input
                {
                    self.low_nibble = low;
                }
                return Ok(());
            }
            Request::Key { input }
                if self.editor.is_editing() && self.editor.mode() == ViewMode::Hex =>
            {
                if self.ascii_input {
                    if !matches!(input, ' '..='~') {
                        return Ok(());
                    }
                    Command::WriteByte(input as u8)
                } else {
                    let Some(digit) = input.to_digit(16) else {
                        return Ok(());
                    };
                    if self.editor.document().is_empty() {
                        return Ok(());
                    }
                    let cursor = self.editor.cursor();
                    let mut byte = [0];
                    if self.editor.document_mut().read_at(cursor, &mut byte)? != 1 {
                        return Err(hiewbie_core::Error::Analysis(
                            "Cannot read the selected byte".into(),
                        ));
                    }
                    let value = if self.low_nibble {
                        byte[0] & 0xf0 | digit as u8
                    } else {
                        (digit as u8) << 4 | byte[0] & 0x0f
                    };
                    self.capture_viewport();
                    self.editor.dispatch(Command::WriteByte(value))?;
                    if self.low_nibble {
                        self.low_nibble = false;
                    } else {
                        self.editor.dispatch(Command::Move(-1))?;
                        self.low_nibble = true;
                    }
                    return Ok(());
                }
            }
            Request::Key { .. } => return Ok(()),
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
                    Ok(()) => review.view.applied = true,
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
            Request::Search {
                input,
                hex,
                backward,
                insensitive,
                block,
            } => {
                let mut request = if hex {
                    SearchRequest::hex(&HexSearchPattern::parse(&input)?)
                } else {
                    self.text_search_request(&input, insensitive)?
                };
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
                self.editor.start_search(request);
                self.status = "Searching · Esc cancels".into();
                return Ok(());
            }
            Request::InstructionSearch {
                input,
                by_byte,
                backward,
            } => {
                self.editor.refresh_analysis();
                let mode = self.editor.decode_context().mode.ok_or_else(|| {
                    hiewbie_core::Error::Analysis(
                        "Select an x86 or AArch64 decode profile first".into(),
                    )
                })?;
                let parts = InstructionSearchPart::parse_sequence(&input)?;
                let mut request = self.editor.instruction_search_request(
                    &parts,
                    mode,
                    if by_byte {
                        InstructionSearchStep::Byte
                    } else {
                        InstructionSearchStep::Command
                    },
                )?;
                if backward {
                    request.direction = SearchDirection::Backward;
                }
                self.editor.start_search(request);
                self.status = "Searching instructions · Esc cancels".into();
                return Ok(());
            }
            Request::SearchRepeat => {
                if !self.editor.is_editing() && !self.editor.is_searching() {
                    self.status = match self.editor.repeat_search() {
                        SearchRepeat::Started => "Searching · Esc cancels",
                        SearchRepeat::NoQuery => "No previous search",
                        SearchRepeat::Exhausted => "No further match; search does not wrap",
                    }
                    .into();
                }
                return Ok(());
            }
            Request::SearchReverse => {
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
            Request::SearchStep => {
                let references = self.editor.is_searching_references();
                self.status = match self.editor.step_search(MAX_READ_BYTES)? {
                    Some(SearchProgress::Pending { next }) => {
                        if let Some(bytes) = self.editor.instruction_search_preparation_bytes_read()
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
                        self.position_search_hit(hit)?;
                        if references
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
                    Some(SearchProgress::NotFound) => "Target not found".into(),
                    Some(SearchProgress::DifferentByteMiss { .. }) => {
                        "No different byte found".into()
                    }
                    None => return Ok(()),
                };
                return Ok(());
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
            Request::SearchCancel => {
                self.editor.cancel_search();
                self.status = "Search canceled".into();
                return Ok(());
            }
            Request::TextOptions {
                encoding,
                line_feed,
                wrap,
                tabs,
            } => {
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
                    self.editor.calculate_checked(&input)
                } else {
                    self.editor.calculate(&input)
                };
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
                }
                return Ok(());
            }
            Request::InspectNavigate {
                index,
                target,
                token,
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
                let command = match operation.as_str() {
                    "store" => Command::Bookmark(BookmarkCommand::Store(BookmarkViewport {
                        top: FileOffset::new(self.top.min(self.editor.cursor().get())),
                        column: if self.editor.mode() == ViewMode::Text {
                            self.text_horizontal as u16
                        } else {
                            0
                        },
                    })),
                    "select" => Command::Bookmark(BookmarkCommand::Select(
                        slot.filter(|slot| (1..=8).contains(slot)).ok_or_else(|| {
                            hiewbie_core::Error::Analysis(
                                "Bookmark slot must be 1 through 8".into(),
                            )
                        })?,
                    )),
                    "recall" => Command::Bookmark(BookmarkCommand::Recall),
                    "delete" => Command::Bookmark(BookmarkCommand::Delete),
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

    fn text_search_request(
        &mut self,
        input: &str,
        insensitive: bool,
    ) -> Result<SearchRequest, hiewbie_core::Error> {
        let encoding =
            crate::text::resolved_encoding(self.text_options, self.editor.document_mut())?;
        let case = if insensitive {
            SearchCase::AsciiInsensitive
        } else {
            SearchCase::Exact
        };
        match encoding {
            TextEncoding::Auto => unreachable!("resolved text encoding cannot be automatic"),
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
                SearchRequest::utf16(bytes, order, false, case)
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
                encoded_search_request(bytes, insensitive)
            }
            TextEncoding::Cp866 => {
                let page = LegacyCodePage::from_number(866)
                    .ok_or(hiewbie_core::Error::InvalidPattern("CP866 is unavailable"))?;
                let mut bytes = Vec::with_capacity(input.len());
                let mut buffer = [0; 4];
                for character in input.chars() {
                    let encoded = page.encode(character, &mut buffer);
                    if encoded == b"?" && character != '?' {
                        return Err(hiewbie_core::Error::InvalidPattern(
                            "the query contains a character outside CP866",
                        ));
                    }
                    bytes.extend_from_slice(encoded);
                }
                encoded_search_request(bytes, insensitive)
            }
        }
    }

    fn text_frame(&mut self) -> TextFrame {
        let resolved_encoding =
            crate::text::resolved_encoding(self.text_options, self.editor.document_mut())
                .unwrap_or(self.text_options.encoding);
        TextFrame {
            encoding: self.text_options.encoding,
            resolved_encoding,
            encoding_label: self.text_options.encoding.label(),
            line_feed: self.text_options.line_feed,
            line_feed_label: self.text_options.line_feed.label(),
            wrap: self.text_options.wrap,
            tabs: self.text_options.tabs,
            horizontal: self.text_horizontal,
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
        let profile = context.mode.map_or_else(String::new, |mode| {
            context
                .arm_revision
                .map_or_else(|| mode.to_string(), |revision| format!("{mode} {revision}"))
        });
        let profile_overridden = self.editor.decode_mode_override().is_some()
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
                slice_offset: "0000000000000000".into(),
                slice_length: format!("{:016X}", self.editor.document().len()),
                selected_slice: None,
                profile,
                profile_overridden,
                profile_mode,
                arm_revision,
                instruction_order,
                raw: true,
                problem,
                fields: Vec::new(),
                records: Vec::new(),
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
        let record_total = image.records.len();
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
            .records
            .iter()
            .enumerate()
            .skip(first_record)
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
            slice_offset: format!("{:016X}", image.slice.offset.get()),
            slice_length: format!("{:X}", image.slice.len),
            selected_slice: image.selected_slice,
            profile,
            profile_overridden,
            profile_mode,
            arm_revision,
            instruction_order,
            raw: false,
            problem,
            fields,
            records,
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
        self.editor.executable().map_or_else(
            || format!("{generation}|raw|{mode}|{revision}|{order}"),
            |image| {
                format!(
                    "{generation}|{}|{}|{}|{:?}|{mode}|{revision}|{order}|{}",
                    image.format,
                    image.slice.offset.get(),
                    image.slice.len,
                    image.selected_slice,
                    image.records.len(),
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
        let before = patch.original();
        let mut after = before.to_vec();
        after[..patch.replacement().len()].copy_from_slice(patch.replacement());
        view.comparison = Some(format!(
            "Before\n{}\nAfter\n{}",
            hex_bytes(before),
            hex_bytes(&after)
        ));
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
            self.dispatch(Command::GotoFileTarget(offset))?;
        }
        if let Some(anchor) = anchor {
            self.dispatch(Command::SelectFileBlock(FileRange {
                offset: FileOffset::new(hit.offset.min(anchor)),
                len: hit.offset.abs_diff(anchor) + 1,
            }))?;
            return Ok(());
        }
        if self.editor.is_editing() && self.editor.mode() == ViewMode::Hex {
            let ascii = hit.column == PointerColumn::Ascii;
            self.ascii_input = ascii;
            self.low_nibble = hit.column == PointerColumn::Low;
        }
        Ok(())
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

    fn position_search_hit(&mut self, hit: FileOffset) -> Result<(), hiewbie_core::Error> {
        match self.editor.mode() {
            ViewMode::Text => {
                let columns = self.columns.saturating_sub(1);
                let row = crate::text::align_row(
                    self.editor.document_mut(),
                    hit.get(),
                    columns,
                    self.text_options,
                )?;
                self.top = crate::text::move_rows(
                    self.editor.document_mut(),
                    row,
                    -1,
                    self.rows / 2,
                    columns,
                    self.text_options,
                )?;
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

    fn dispatch(&mut self, command: Command) -> Result<(), hiewbie_core::Error> {
        if self.editor.is_searching() {
            return Err(hiewbie_core::Error::Analysis(
                "Finish or cancel the active search first".into(),
            ));
        }
        if command == Command::BeginEdit && self.editor.mode() == ViewMode::Text {
            return Err(hiewbie_core::Error::Analysis(
                "Switch to Hex or Decode to edit bytes".into(),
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
        let origin = (self.editor.cursor(), self.editor.mode());
        match self.editor.dispatch(command)? {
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
            _ => {
                return Err(hiewbie_core::Error::Analysis(
                    "This command returned an unsupported browser effect".into(),
                ));
            }
        }
        self.low_nibble = false;
        match command {
            Command::FollowReferenceHit(index) => {
                self.reference_visible = false;
                self.reference_return = Some(origin);
                self.reference_selected = index;
            }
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
            }
            Command::SetDecodeMode(_)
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
        } else if matches!(command, Command::RunExtension(_)) && self.editor.is_editing() {
            self.ascii_input = false;
            self.status = "Block staged · F9 prepares a download · Esc discards".into();
        } else if self.editor.is_searching() {
            self.status = "Searching · Esc cancels".into();
        }
        Ok(())
    }

    fn bytes_per_row(&self) -> usize {
        if self.editor.mode() == ViewMode::Text {
            self.columns.saturating_sub(2)
        } else if self.columns >= 78 {
            16
        } else if self.columns >= 46 {
            8
        } else {
            4
        }
    }

    pub(crate) fn frame(&mut self) -> Frame {
        let mode = self.editor.mode();
        let cursor = self.editor.cursor().get();
        let result = if mode == ViewMode::Code {
            self.code_lines()
        } else if mode == ViewMode::Text {
            self.text_lines()
        } else {
            self.byte_lines()
        };
        let lines = match result {
            Ok(lines) => lines,
            Err(error) => {
                self.error(error);
                Vec::new()
            }
        };
        let context = self.editor.decode_context();
        let profile = match (context.mode, context.arm_revision) {
            (Some(mode), Some(revision)) => format!("{mode} {revision}"),
            (Some(mode), None) => mode.to_string(),
            (None, _) => String::new(),
        };
        let text = self.text_frame();
        let analysis = self.analysis_frame();
        let offset_table = self.offset_table_frame();
        let bookmarks = self.editor.bookmark_marks().map(|mark| match mark {
            BookmarkMark::Empty => ' ',
            BookmarkMark::Stored => '+',
            BookmarkMark::Current => '*',
        });
        let mut frame = Frame {
            mode: match mode {
                ViewMode::Text => "Text",
                ViewMode::Hex => "Hex",
                ViewMode::Code => "Decode",
            },
            cursor: format!("{cursor:016X}"),
            profile,
            file_offsets: self.editor.shows_file_offsets(),
            display_base: format!("{:+X}", self.editor.display_base().delta()),
            editing: self.editor.is_editing(),
            dirty: self.dirty(),
            generation: self.editor.document().generation().to_string(),
            ascii_input: self.ascii_input,
            low_nibble: self.low_nibble,
            searching: self.editor.is_searching() && self.replay.is_none(),
            replaying: self.replay.is_some(),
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
            assembly_seed: self.assembly_seed.take(),
            assembly_review: self
                .assembly_review
                .as_ref()
                .map(|review| review.view.clone()),
            integer_review: self
                .integer_review
                .as_ref()
                .map(|review| review.view.clone()),
            calculator: self.calculator.clone(),
            text,
            analysis,
            offset_table,
            bookmarks,
            status: self.status.clone(),
            request_failed: self.request_failed,
            extensions: (0..self.extensions.len())
                .filter_map(|index| self.extensions.entry(index))
                .map(|(name, _)| name.into())
                .collect(),
            block_marked: self
                .editor
                .block_selection()
                .is_some_and(|block| !block.is_marking),
            columns: self.columns,
            lines,
        };
        frame.lines.resize_with(self.rows, Vec::new);
        for (index, line) in frame.lines.iter_mut().enumerate() {
            let indicator = if index == 0 {
                "↑"
            } else if index + 1 == self.rows {
                "↓"
            } else {
                "░"
            };
            line.insert(0, cell(indicator, Style::Edge));
        }
        frame
    }

    fn text_lines(&mut self) -> Result<Vec<Vec<Cell>>, hiewbie_core::Error> {
        let columns = self.columns.saturating_sub(1);
        let cursor = self.editor.cursor().get();
        if cursor < self.top {
            self.top = crate::text::align_row(
                self.editor.document_mut(),
                cursor,
                columns,
                self.text_options,
            )?;
        }
        let mut rendered = crate::text::render(
            self.editor.document_mut(),
            self.top,
            columns,
            self.rows,
            self.text_horizontal,
            self.text_options,
        )?;
        if cursor >= rendered.end && rendered.rows.len() >= self.rows {
            let row = crate::text::align_row(
                self.editor.document_mut(),
                cursor,
                columns,
                self.text_options,
            )?;
            self.top = crate::text::move_rows(
                self.editor.document_mut(),
                row,
                -1,
                self.rows.saturating_sub(1),
                columns,
                self.text_options,
            )?;
            rendered = crate::text::render(
                self.editor.document_mut(),
                self.top,
                columns,
                self.rows,
                self.text_horizontal,
                self.text_options,
            )?;
        }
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
                            Style::Selected
                        } else {
                            Style::Plain
                        };
                        cell(source.text, style).at(source.offset, PointerColumn::Byte)
                    })
                    .collect()
            })
            .collect())
    }

    fn byte_lines(&mut self) -> Result<Vec<Vec<Cell>>, hiewbie_core::Error> {
        let width = self.bytes_per_row() as u64;
        let cursor = self.editor.cursor().get();
        let row = cursor / width;
        let current_top = self.top / width;
        let first_row = if row < current_top {
            row
        } else if row - current_top >= self.rows as u64 {
            row - (self.rows as u64 - 1)
        } else {
            current_top
        };
        self.top = first_row * width;
        let mut bytes = vec![0; self.rows * width as usize];
        let count = self
            .editor
            .document_mut()
            .read_at(FileOffset::new(self.top), &mut bytes)?;
        Ok(bytes[..count]
            .chunks(width as usize)
            .enumerate()
            .map(|(row, bytes)| {
                let offset = self.top + row as u64 * width;
                let address_width = if self.editor.document().len() > u64::from(u32::MAX) {
                    16
                } else {
                    8
                };
                let (address, mapped) = self.editor.presentation_address(FileOffset::new(offset));
                let address = format_address(address, address_width);
                let marker = if mapped { '`' } else { ':' };
                let mut cells = vec![cell(format!(" {address}{marker}  "), Style::Plain)];
                for index in 0..width as usize {
                    let style = self.byte_style(offset + index as u64, false);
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
                                    cell(format!("{:X}", byte & 15), Style::Plain)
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
                        if (index + 1) % 4 == 0 && index + 1 < width as usize {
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
        if !self.editor.is_editing() && self.search_overlaps(offset, 1) {
            return Style::Search;
        }
        if offset == self.editor.cursor().get() {
            if !self.editor.is_editing() {
                return Style::Selected;
            }
            if ascii == self.ascii_input {
                return Style::Caret;
            }
        }
        if self.is_marked(offset) {
            return Style::Marked;
        }
        if self
            .editor
            .document()
            .is_byte_modified(FileOffset::new(offset))
        {
            Style::Changed
        } else {
            Style::Plain
        }
    }

    fn is_marked(&self, offset: u64) -> bool {
        !self.editor.is_editing()
            && self.editor.block_selection().is_some_and(|block| {
                offset
                    .checked_sub(block.range.offset.get())
                    .is_some_and(|delta| delta < block.range.len)
            })
    }

    fn search_overlaps(&self, offset: u64, len: u64) -> bool {
        self.editor.highlighted_search_match().is_some_and(|range| {
            let source_end = offset.saturating_add(len);
            let match_end = range.offset.get().saturating_add(range.len);
            offset < match_end && range.offset.get() < source_end
        })
    }

    fn code_lines(&mut self) -> Result<Vec<Vec<Cell>>, hiewbie_core::Error> {
        let current = self.editor.cursor();
        let rows = self.editor.code_viewport(current, self.rows)?;
        Ok(rows
            .into_iter()
            .map(|row| {
                let instruction = &row.instruction;
                let (visible_address, _) = self.editor.presentation_address(row.offset);
                let address = format_address(visible_address, 8);
                let label = row
                    .branch_number
                    .and_then(|index| index.checked_sub(1).and_then(|i| BRANCH_LABELS.get(i)))
                    .map_or(' ', |&byte| char::from(byte));
                let bytes = instruction
                    .bytes()
                    .iter()
                    .take(8)
                    .map(|byte| format!("{byte:02X}"))
                    .collect::<String>();
                let style = if row.offset == current {
                    Style::Selected
                } else if self.is_marked(row.offset.get()) {
                    Style::Marked
                } else {
                    Style::Plain
                };
                let context = if row.thumb_it_unknown { "IT? " } else { "" };
                vec![
                    cell(
                        format!(
                            " {address}: {bytes:<16} {label}  {context}{}",
                            instruction.text
                        ),
                        style,
                    )
                    .at(row.offset.get(), PointerColumn::Byte),
                ]
            })
            .collect())
    }
}

#[cfg(test)]
#[path = "../../../tests/fixtures/macho_dyld.rs"]
mod reference_fixture;

#[cfg(test)]
mod tests {
    use super::*;
    use hiewbie_core::formats::VirtualAddress;
    use hiewbie_core::instructions::DecodeMode;
    use hiewbie_core::{DisplayBaseRequest, MemorySource};

    fn request<S: ByteSource>(session: &mut Session<S>, json: &str) {
        session.request(serde_json::from_str(json).unwrap());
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
        assert_eq!(session.editor.document().patches()[0].bytes, [0x4A]);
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
        assert_eq!(seed.source, "mov eax,[rip-0x4]");
        assert!(session.frame().assembly_seed.is_none());
        assert_eq!(session.editor.cursor(), FileOffset::new(0));
        assert_eq!(session.editor.document().generation(), generation);
        assert!(!session.dirty());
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
            browser.editor.document().patches(),
            native.document().patches()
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
        assert!(session.frame().status.contains("fixed-length"));
        assert_eq!(session.editor.cursor(), FileOffset::new(0));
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
        assert_eq!(session.editor.cursor(), FileOffset::new(1));
        assert_eq!(session.editor.document().patches()[0].bytes, &[254]);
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
        assert_eq!(before.export_screen().unwrap(), expected);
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
                r#"{"action":"named","id":"edit.insert-fill","arguments":{"length":1,"byte":0}}"#,
                "fixed-length",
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
        assert!(
            unknown.lines[0]
                .iter()
                .any(|cell| cell.text.contains("IT? adds"))
        );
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
                .any(|cell| cell.text.contains("armv6 Thumb link prefix"))
        );
        assert!(
            frame.lines[2]
                .iter()
                .any(|cell| cell.text.contains("movs r0, 0x34"))
        );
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
        assert!(review.comparison.is_none());
        assert!(review.error.unwrap().contains("Encoding needs 3 bytes"));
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
        assert!(frame.assembly_review.unwrap().applied);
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
    fn hex_nibble_input_is_bounded_for_empty_and_one_byte_documents() {
        let mut empty = Session::new(MemorySource::new(Vec::new()));
        request(&mut empty, r#"{"action":"begin"}"#);
        request(&mut empty, r#"{"action":"key","input":"F"}"#);
        assert_eq!(empty.editor.cursor(), FileOffset::new(0));
        assert!(!empty.dirty());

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
        const RELOCATIONS: usize = 130;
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
            r#"{"action":"inspect","visible":true,"record_page":1}"#,
        );
        let inspection = session.frame().analysis.unwrap();
        assert_eq!(inspection.record_total, RELOCATIONS);
        assert_eq!(inspection.record_pages, 3);
        assert_eq!(inspection.record_page, 1);
        assert_eq!(inspection.records.len(), 64);
        assert_eq!(inspection.records[0].index, 64);
        assert_eq!(inspection.records[63].index, 127);
        assert_eq!(inspection.selected_record, 64);
        let token = inspection.token;

        session.request(
            serde_json::from_value(serde_json::json!({
                "action": "inspect_navigate",
                "index": 65,
                "target": false,
                "token": token,
            }))
            .unwrap(),
        );
        assert_eq!(session.editor.cursor(), FileOffset::new(28 + 4 * 65));
        assert!(session.frame().analysis.is_none());
        request(&mut session, r#"{"action":"named","id":"navigate.return"}"#);
        let inspection = session.frame().analysis.unwrap();
        assert_eq!(session.editor.cursor(), FileOffset::new(0));
        assert_eq!(inspection.record_page, 1);
        assert_eq!(inspection.selected_record, 65);

        request(
            &mut session,
            r#"{"action":"inspect","visible":true,"record_page":2}"#,
        );
        let token = session.frame().analysis.unwrap().token;
        session.request(
            serde_json::from_value(serde_json::json!({
                "action": "inspect_navigate",
                "index": 129,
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
        assert_eq!(inspection.record_page, 2);
        assert_eq!(inspection.selected_record, 129);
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
}
