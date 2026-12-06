use hiewbie_core::codepage::pc_glyph;
use hiewbie_core::extensions::Catalog;
use hiewbie_core::formats::{Endian, FileRange};
use hiewbie_core::screen::encode_body;
use hiewbie_core::{
    AssemblyPadding, AssemblyPatch, AssemblySpan, BRANCH_LABELS, BookmarkViewport, ByteSource,
    Command, CommandScript, Document, DocumentRevision, Editor, Effect, FileOffset,
    HexSearchPattern, InstructionSearchPart, InstructionSearchStep, IntegerTarget, MAX_READ_BYTES,
    ReferenceDomain, ReferenceList, ReferenceListProgress, ReferenceScope, ScriptPlayback,
    ScriptStep, SearchCase, SearchDirection, SearchProgress, SearchRepeat, SearchRequest, ViewMode,
    resolve_command,
};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use crate::command_catalog::{Support, support};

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
    },
    InstructionSearch {
        input: String,
        #[serde(default)]
        by_byte: bool,
        #[serde(default)]
        backward: bool,
    },
    SearchRepeat,
    SearchStep,
    ReferenceStep,
    SearchCancel,
    MacroStep,
    MacroCancel,
    MarkBlock,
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

#[derive(Debug, Serialize)]
pub(crate) struct Frame {
    mode: &'static str,
    cursor: String,
    profile: String,
    editing: bool,
    dirty: bool,
    generation: String,
    ascii_input: bool,
    searching: bool,
    replaying: bool,
    reference_page: Option<ReferencePage>,
    #[serde(skip_serializing_if = "Option::is_none")]
    assembly_seed: Option<AssemblySeed>,
    assembly_review: Option<AssemblyReviewFrame>,
    #[serde(skip_serializing_if = "Option::is_none")]
    integer_review: Option<IntegerFrame>,
    status: String,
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
    nibble: Option<u8>,
    pointer_low: bool,
    ascii_input: bool,
    status: String,
    extensions: Catalog,
    replay: Option<ScriptPlayback>,
    reference_visible: bool,
    reference_return: Option<(FileOffset, ViewMode)>,
    reference_selected: usize,
    assembly_seed: Option<AssemblySeed>,
    assembly_review: Option<AssemblyReview>,
    integer_review: Option<IntegerReview>,
}

impl<S: ByteSource> Session<S> {
    pub(crate) fn new(source: S) -> Self {
        Self {
            editor: Editor::new(Document::new(source), false).with_hiew_x86_decode(),
            top: 0,
            columns: 80,
            rows: 22,
            nibble: None,
            pointer_low: false,
            ascii_input: false,
            status: String::new(),
            extensions: Catalog::default(),
            replay: None,
            reference_visible: false,
            reference_return: None,
            reference_selected: 0,
            assembly_seed: None,
            assembly_review: None,
            integer_review: None,
        }
    }

    pub(crate) fn error(&mut self, error: impl std::fmt::Display) {
        self.status = error.to_string();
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
        if self.nibble.is_some() {
            return Err(hiewbie_core::Error::Analysis(
                "Complete the pending hex byte or press Backspace".into(),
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
        if self.editor.is_editing() || self.editor.is_searching() || self.nibble.is_some() {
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
            let (mode, offset) = initial.validate(&mut self.editor)?;
            for command in [Command::SetMode(mode), Command::Goto(offset)] {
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
                if self.nibble.is_some()
                    && !matches!(command, Command::RestorePreviousByte | Command::DiscardEdit)
                {
                    return Err(hiewbie_core::Error::Analysis(
                        "Complete the pending hex byte or press Backspace".into(),
                    ));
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
                self.editor.goto_expression(&input)?;
                self.nibble = None;
                self.pointer_low = false;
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
                if self.editor.mode() == ViewMode::Code {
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
            Request::RestorePrevious => Command::RestorePreviousByte,
            Request::InputColumn => {
                self.nibble = None;
                self.pointer_low = false;
                self.ascii_input = !self.ascii_input;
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
                    if let Some(high) = self.nibble {
                        Command::WriteByte(high << 4 | digit as u8)
                    } else if self.pointer_low {
                        let offset = self.editor.cursor();
                        let mut byte = [0];
                        if self.editor.document_mut().read_at(offset, &mut byte)? == 0 {
                            return Ok(());
                        }
                        Command::WriteByte(byte[0] & 0xF0 | digit as u8)
                    } else {
                        if !self.editor.document().is_empty() {
                            self.nibble = Some(digit as u8);
                        }
                        return Ok(());
                    }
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
                        self.nibble = None;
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
            } => {
                let mut request = if hex {
                    SearchRequest::hex(&HexSearchPattern::parse(&input)?)
                } else {
                    SearchRequest::utf8(input, SearchCase::Exact)?
                };
                if backward {
                    request.direction = SearchDirection::Backward;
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
        };
        self.dispatch(command)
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
            if self.ascii_input != ascii {
                self.nibble = None;
            }
            self.ascii_input = ascii;
            self.pointer_low = hit.column == PointerColumn::Low;
        }
        Ok(())
    }

    fn capture_viewport(&mut self) {
        let cursor = self.editor.cursor().get();
        self.editor.set_navigation_viewport(BookmarkViewport {
            top: FileOffset::new(self.top.min(cursor)),
            column: 0,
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
        if matches!(command, Command::RestorePreviousByte) && self.nibble.take().is_some() {
            return Ok(());
        }
        if command == Command::CycleMode && self.editor.is_editing() {
            return Ok(());
        }
        if matches!(command, Command::SetMode(_)) && self.editor.is_editing() {
            return Err(hiewbie_core::Error::Analysis(
                "Finish or discard the edit before switching modes".into(),
            ));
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
            }
            Effect::PositionViewport(offset) => self.top = offset.get(),
            _ => {
                return Err(hiewbie_core::Error::Analysis(
                    "This command returned an unsupported browser effect".into(),
                ));
            }
        }
        self.nibble = None;
        self.pointer_low = false;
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
        let mut frame = Frame {
            mode: match mode {
                ViewMode::Text => "Text",
                ViewMode::Hex => "Hex",
                ViewMode::Code => "Decode",
            },
            cursor: format!("{cursor:016X}"),
            profile,
            editing: self.editor.is_editing(),
            dirty: self.dirty(),
            generation: self.editor.document().generation().to_string(),
            ascii_input: self.ascii_input,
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
            status: self.status.clone(),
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
                if self.editor.mode() == ViewMode::Text {
                    return bytes
                        .iter()
                        .enumerate()
                        .map(|(index, &byte)| {
                            let at = offset + index as u64;
                            cell(
                                pc_glyph(byte),
                                if at == cursor {
                                    Style::Selected
                                } else {
                                    Style::Plain
                                },
                            )
                            .at(at, PointerColumn::Byte)
                        })
                        .collect();
                }
                let address_width = if self.editor.document().len() > u64::from(u32::MAX) {
                    16
                } else {
                    8
                };
                let mut cells = vec![cell(format!(" {offset:0address_width$X}:  "), Style::Plain)];
                for index in 0..width as usize {
                    let style = self.byte_style(offset + index as u64, false);
                    if let Some(&byte) = bytes.get(index) {
                        let at = offset + index as u64;
                        if matches!(style, Style::Caret) {
                            let digit = self.nibble.unwrap_or(byte >> 4);
                            let (high, low) = if self.nibble.is_some() {
                                (Style::Changed, Style::Caret)
                            } else if self.pointer_low {
                                (Style::Plain, Style::Caret)
                            } else {
                                (Style::Caret, Style::Plain)
                            };
                            cells
                                .push(cell(format!("{digit:X}"), high).at(at, PointerColumn::High));
                            cells.push(
                                cell(format!("{:X}", byte & 15), low).at(at, PointerColumn::Low),
                            );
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

    fn code_lines(&mut self) -> Result<Vec<Vec<Cell>>, hiewbie_core::Error> {
        let current = self.editor.cursor();
        let rows = self.editor.code_viewport(current, self.rows)?;
        Ok(rows
            .into_iter()
            .map(|row| {
                let instruction = &row.instruction;
                let address = instruction.address.get();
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
                            " {address:08X}: {bytes:<16} {label}  {context}{}",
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
    use hiewbie_core::MemorySource;

    fn request(session: &mut Session<MemorySource>, json: &str) {
        session.request(serde_json::from_str(json).unwrap());
    }

    #[test]
    fn pointer_uses_rendered_byte_coordinates_and_preserves_partial_edits() {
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
        assert!(session.pointer_low);
        assert!(!session.dirty());
        request(&mut session, r#"{"action":"key","input":"A"}"#);
        assert_eq!(session.editor.document().patches()[0].bytes, [0x4A]);
        request(&mut session, r#"{"action":"key","input":"B"}"#);
        assert_eq!(session.nibble, Some(0xB));
        request(
            &mut session,
            r#"{"action":"point","hit":{"offset":2,"column":"high"}}"#,
        );
        assert_eq!(session.nibble, Some(0xB));
        request(
            &mut session,
            r#"{"action":"point","hit":{"offset":3,"column":"ascii"},"anchor":0}"#,
        );
        assert_eq!(session.editor.cursor().get(), 2);
        assert_eq!(session.nibble, Some(0xB));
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
            (1, "byte-bits", 8, "12"),
            (2, "word-bits", 16, "3412"),
            (3, "dword-bits", 32, "78563412"),
            (4, "dword-value", 32, "78563412"),
            (5, "qword-value", 64, "F0DEBC9A78563412"),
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
            assert_eq!(session.nibble, Some(0xa));
        }
        request(
            &mut session,
            r#"{"action":"integer_apply","ticket":5,"input":"10000000000000000"}"#,
        );
        assert!(session.frame().integer_review.unwrap().error.is_some());
        assert_eq!(session.editor.document().generation(), generation);
        assert_eq!(session.nibble, Some(0xa));
        request(
            &mut session,
            r#"{"action":"integer_apply","ticket":5,"input":"F0DEBC9A78563412"}"#,
        );
        assert!(session.frame().integer_review.unwrap().applied);
        assert_eq!(session.editor.document().generation(), generation);
        assert_eq!(session.nibble, Some(0xa));

        request(
            &mut session,
            r#"{"action":"integer_open","ticket":6,"editor":"dword-value","big_endian":true}"#,
        );
        let view = session.frame().integer_review.unwrap();
        assert_eq!((view.order, view.value.as_str()), ("BE", "12345678"));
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
        assert_eq!(session.nibble, None);
        let mut output = [0; 9];
        session
            .editor
            .document_mut()
            .read_at(FileOffset::new(0), &mut output)
            .unwrap();
        assert_eq!(output, [0x80, 0, 0, 1, 0x9a, 0xbc, 0xde, 0xf0, 0x11]);
        request(&mut session, r#"{"action":"undo"}"#);
        assert!(!session.dirty());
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
        assert_eq!(browser.editor.cursor(), FileOffset::new(0));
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
        assert!(!session.frame().dirty);
        assert!(session.export().is_err());
        request(&mut session, r#"{"action":"key","input":"A"}"#);
        assert!(session.frame().dirty);

        request(&mut session, r#"{"action":"mode","mode":"text"}"#);
        assert!(session.frame().dirty);
        assert_eq!(session.frame().mode, "Hex");

        request(&mut session, r#"{"action":"undo"}"#);
        assert!(session.export().unwrap().is_empty());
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

        for (input, expected) in [
            (
                r#"{"action":"named","id":"navigate.goto","arguments":{"offset":1}}"#,
                "pending hex byte",
            ),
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
            assert_eq!(session.nibble, Some(10));
            assert_eq!(session.editor.cursor(), FileOffset::new(0));
            assert_eq!(session.editor.document().generation(), generation);
            assert!(!session.dirty());
        }

        request(
            &mut session,
            r#"{"action":"named","id":"edit.restore-previous-byte"}"#,
        );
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
}
