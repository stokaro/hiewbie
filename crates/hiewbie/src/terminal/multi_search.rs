use std::{
    io,
    path::PathBuf,
    sync::atomic::{AtomicBool, AtomicUsize, Ordering},
    time::{Duration, Instant},
};

use hiewbie::file::multi_search::{
    DirectorySelection, FileSet, FileSetIssue, FileSetQuery, FileSetScan, ScanState,
};
use hiewbie_core::{
    InstructionSearchPart, InstructionSearchStep, SearchCase, SearchDirection, SearchRequest,
    Utf16Alignment, formats::Endian, instructions::DecodeMode,
};
use ratatui::{
    Frame,
    crossterm::event::{KeyCode, KeyEvent, KeyModifiers},
    layout::Rect,
    text::Line,
    widgets::Paragraph,
};

use super::list_window::{ListWindow, render_row, row_style, text_width};
use super::modal_keys::{self, Bar, Binding};
use super::render::{PANEL, row, two_title_dialog};
use super::{
    Field, Help, HelpTopic, UiAction, escaped_text, is_control_char, unsafe_terminal_character,
};
use crate::settings::cursor::CaretMode;

const INPUT_LIMIT: usize = 4096;
/// The rows under the reviewed files for the query.
const QUERY_ROWS: u16 = 2;

#[derive(Clone, Copy, Default)]
pub(super) enum Scope {
    #[default]
    Arguments,
    History,
    Directory,
    Current,
}

impl Scope {
    fn next(self) -> Self {
        match self {
            Self::Arguments => Self::History,
            Self::History => Self::Directory,
            Self::Directory | Self::Current => Self::Arguments,
        }
    }

    fn label(self) -> &'static str {
        match self {
            Self::Arguments => "Arguments",
            Self::History => "File history",
            Self::Directory => "Directory",
            Self::Current => "Current file",
        }
    }
}

#[derive(Clone, Copy, Default)]
enum Encoding {
    #[default]
    Hex,
    Utf8,
    Utf16Le,
    Utf16Be,
    Instructions,
}

impl Encoding {
    fn next(self) -> Self {
        match self {
            Self::Hex => Self::Utf8,
            Self::Utf8 => Self::Utf16Le,
            Self::Utf16Le => Self::Utf16Be,
            Self::Utf16Be => Self::Instructions,
            Self::Instructions => Self::Hex,
        }
    }

    fn label(self) -> &'static str {
        match self {
            Self::Hex => "Hex and wildcard",
            Self::Utf8 => "UTF-8",
            Self::Utf16Le => "UTF-16LE",
            Self::Utf16Be => "UTF-16BE",
            Self::Instructions => "Instructions",
        }
    }
}

enum Stage {
    Setup,
    Review(FileSet, Box<FileSetQuery>),
    Results(Box<FileSetScan>),
}

#[derive(Clone, Copy)]
enum Shortcut {
    Help,
    Source,
    Representation,
    Hidden,
    Recursion,
    Direction,
    Case,
    Diagnostics,
    InstructionMode,
    InstructionStep,
    Replace,
}

const HELP: Binding<Shortcut> = Binding::help_key(Shortcut::Help);
const DIAGNOSTICS: Binding<Shortcut> =
    Binding::new(8, "Diag", Shortcut::Diagnostics).documented("Toggle the file-set diagnostics");

/// The search and replacement from HIEW's Ctrl+F3 window. The panel scans
/// the current file with it and opens the replacement review.
struct CurrentReplacement {
    query: FileSetQuery,
    replacement: Vec<u8>,
}

/// What the Ctrl+F3 scan found once it completed.
pub(super) enum CurrentScan {
    Review(Vec<u8>),
    NotFound,
}

pub(super) struct Panel {
    scope: Scope,
    current: Option<Box<CurrentReplacement>>,
    encoding: Encoding,
    pattern: Field<char>,
    directory: Field<char>,
    mask: Field<char>,
    case: SearchCase,
    direction: SearchDirection,
    instruction_mode: Option<DecodeMode>,
    instruction_step: InstructionSearchStep,
    recursive: bool,
    hidden: bool,
    focus: usize,
    selected: usize,
    horizontal: usize,
    /// The rows of the last drawn list, which Page Up and Page Down turn. The
    /// panel is `Sync`, so this is an atomic.
    page: AtomicUsize,
    diagnostics: bool,
    stage: Stage,
    error: String,
    pub(super) help: Option<Help>,
}

impl Panel {
    pub(super) fn new() -> Self {
        Self {
            scope: Scope::default(),
            current: None,
            encoding: Encoding::default(),
            pattern: Field::default(),
            directory: Field::new(vec!['.']),
            mask: Field::new(vec!['*']),
            case: SearchCase::Exact,
            direction: SearchDirection::Forward,
            instruction_mode: None,
            instruction_step: InstructionSearchStep::Command,
            recursive: false,
            hidden: false,
            focus: 0,
            selected: 0,
            horizontal: 0,
            page: AtomicUsize::new(1),
            diagnostics: false,
            stage: Stage::Setup,
            error: String::new(),
            help: None,
        }
    }

    pub(super) fn replace_current(query: FileSetQuery, replacement: Vec<u8>) -> Self {
        Self {
            scope: Scope::Current,
            current: Some(Box::new(CurrentReplacement { query, replacement })),
            ..Self::new()
        }
    }

    /// Hands the Ctrl+F3 replacement to the review once the scan of the
    /// current file completed. A partial or canceled scan keeps its results
    /// and diagnostics on screen instead.
    pub(super) fn start_current_replacement(&mut self) -> Option<CurrentScan> {
        let found = self
            .scan()
            .filter(|scan| scan.state() == ScanState::Complete)
            .map(|scan| !scan.hits().is_empty())?;
        let current = self.current.take()?;
        Some(if found {
            CurrentScan::Review(current.replacement)
        } else {
            CurrentScan::NotFound
        })
    }

    pub(super) fn scope(&self) -> Scope {
        self.scope
    }

    pub(super) fn directory(&self) -> Option<DirectorySelection> {
        matches!(self.scope, Scope::Directory).then(|| DirectorySelection {
            root: PathBuf::from(self.directory.text()),
            mask: self.mask.text(),
            recursive: self.recursive,
            include_hidden: self.hidden,
        })
    }

    pub(super) fn caret_mode(&self) -> CaretMode {
        match self.focus {
            0 => &self.pattern,
            1 => &self.directory,
            _ => &self.mask,
        }
        .caret_mode()
    }

    pub(super) fn has_input(&self) -> bool {
        matches!(self.stage, Stage::Setup) && self.current.is_none() && self.help.is_none()
    }

    fn ready_for_replacement(&self) -> bool {
        self.scan()
            .is_some_and(|scan| scan.state() == ScanState::Complete && !scan.hits().is_empty())
    }

    fn bindings(&self) -> Vec<Binding<Shortcut>> {
        use Shortcut::*;

        match &self.stage {
            // Ctrl+F3 already chose the file and the query.
            Stage::Setup if self.current.is_some() => Vec::new(),
            Stage::Setup => {
                let instructions = matches!(self.encoding, Encoding::Instructions);
                vec![
                    HELP,
                    Binding::new(2, "Source", Source)
                        .documented("Cycle Arguments, File history, and Directory")
                        .disabled_if(
                            matches!(self.scope, Scope::Current),
                            "This search is limited to the current file",
                        ),
                    Binding::new(3, "Encode", Representation)
                        .documented("Cycle the query representation"),
                    Binding::new(4, "Hidden", Hidden)
                        .documented("Toggle hidden files for a directory search"),
                    Binding::new(5, "Recur", Recursion)
                        .documented("Toggle recursion for a directory search"),
                    Binding::new(6, "Direct", Direction).documented("Switch the search direction"),
                    Binding::new(7, "Case", Case).documented("Toggle ASCII case sensitivity"),
                    Binding::new(9, if instructions { "Mode" } else { "" }, InstructionMode)
                        .documented("Cycle the instruction decoder")
                        .disabled_if(
                            !instructions,
                            "Choose Instructions as the query representation first",
                        ),
                    Binding::new(10, if instructions { "Step" } else { "" }, InstructionStep)
                        .documented("Switch between instruction and byte stepping")
                        .disabled_if(
                            !instructions,
                            "Choose Instructions as the query representation first",
                        ),
                ]
            }
            Stage::Review(..) => vec![HELP, DIAGNOSTICS],
            Stage::Results(scan) if scan.state() == ScanState::Running => Vec::new(),
            Stage::Results(_) => {
                let ready = self.ready_for_replacement();
                vec![
                    HELP,
                    DIAGNOSTICS,
                    Binding::new(9, if ready { "Replac" } else { "" }, Replace)
                        .documented("Prepare a reviewed replacement using these hits")
                        .disabled_if(!ready, "Replacement requires a completed search with hits"),
                ]
            }
        }
    }

    pub(super) fn render_functions(&self, frame: &mut Frame<'_>, area: Rect, held: KeyModifiers) {
        let modifiers =
            held.intersection(KeyModifiers::SHIFT | KeyModifiers::CONTROL | KeyModifiers::ALT);
        modal_keys::render_layer(frame, area, &self.bindings(), Bar::TwelveSlots, modifiers);
    }

    pub(super) fn paste_limit(&self) -> Option<usize> {
        self.has_input().then_some(INPUT_LIMIT)
    }

    fn field(&mut self) -> &mut Field<char> {
        match self.focus {
            1 => &mut self.directory,
            2 => &mut self.mask,
            _ => &mut self.pattern,
        }
    }

    pub(super) fn paste(&mut self, data: Result<&str, &'static str>) {
        if self.has_input() {
            self.error = data
                .and_then(|input| {
                    super::field::check_paste(input, INPUT_LIMIT)?;
                    self.field().put_text(input, INPUT_LIMIT)
                })
                .err()
                .unwrap_or_default()
                .into();
        }
    }

    pub(super) fn query(&self) -> Result<FileSetQuery, hiewbie_core::Error> {
        if let Some(current) = &self.current {
            return Ok(current.query.clone());
        }
        let pattern = self.pattern.text();
        let mut query = match self.encoding {
            Encoding::Instructions => {
                return Ok(FileSetQuery::Instructions {
                    parts: InstructionSearchPart::parse_sequence(&pattern)?,
                    mode: self.instruction_mode,
                    step: self.instruction_step,
                    direction: self.direction,
                });
            }
            Encoding::Hex => SearchRequest::hex(&hiewbie_core::HexSearchPattern::parse(&pattern)?),
            Encoding::Utf8 => SearchRequest::utf8(pattern, self.case)?,
            Encoding::Utf16Le | Encoding::Utf16Be => {
                let little = matches!(self.encoding, Encoding::Utf16Le);
                let bytes = pattern
                    .encode_utf16()
                    .flat_map(|code| {
                        if little {
                            code.to_le_bytes()
                        } else {
                            code.to_be_bytes()
                        }
                    })
                    .collect();
                let endian = if little { Endian::Little } else { Endian::Big };
                SearchRequest::utf16(bytes, endian, Utf16Alignment::Both, self.case)?
            }
        };
        query.direction = self.direction;
        Ok(FileSetQuery::Bytes(
            query.with_non_overlapping_forward_repeat(),
        ))
    }

    pub(super) fn reviewed(&mut self, result: Result<(FileSet, FileSetQuery), String>) {
        match result {
            // The Ctrl+F3 window already named the file and the query.
            Ok((set, query)) if self.current.is_some() => {
                self.stage = Stage::Results(Box::new(FileSetScan::new(set, query)));
                self.error.clear();
            }
            Ok((set, query)) => {
                self.stage = Stage::Review(set, Box::new(query));
                self.selected = 0;
                self.horizontal = 0;
                self.diagnostics = false;
                self.error.clear();
            }
            Err(error) => self.error = error,
        }
    }

    pub(super) fn error(&mut self, error: impl ToString) {
        self.error = error.to_string();
    }

    pub(super) fn scan(&self) -> Option<&FileSetScan> {
        match &self.stage {
            Stage::Results(scan) => Some(scan),
            _ => None,
        }
    }

    fn page(&self) -> usize {
        self.page.load(Ordering::Relaxed)
    }

    fn row_count(&self) -> usize {
        match &self.stage {
            Stage::Setup => 0,
            Stage::Review(set, _) if self.diagnostics => set.issues().len(),
            Stage::Review(set, _) => set.paths().len(),
            Stage::Results(scan) if self.diagnostics => scan.issues().count(),
            Stage::Results(scan) => scan.hits().len(),
        }
    }

    pub(super) fn scan_slice(&mut self, cancel: &AtomicBool) {
        let Stage::Results(scan) = &mut self.stage else {
            return;
        };
        let until = Instant::now() + Duration::from_millis(32);
        while scan.state() == ScanState::Running {
            if cancel.load(Ordering::Acquire) {
                scan.cancel();
                break;
            }
            scan.step();
            if Instant::now() >= until {
                break;
            }
        }
    }

    fn run_shortcut(&mut self, shortcut: Shortcut) -> UiAction {
        match shortcut {
            Shortcut::Help => {
                let topic = match self.stage {
                    Stage::Setup => HelpTopic::FileSetSetup,
                    Stage::Review(..) => HelpTopic::FileSetReview,
                    Stage::Results(_) => HelpTopic::FileSetResults,
                };
                self.help = Some(Help::new(topic).with_bindings(&self.bindings()));
            }
            Shortcut::Source => {
                self.scope = self.scope.next();
                self.focus = 0;
            }
            Shortcut::Representation => self.encoding = self.encoding.next(),
            Shortcut::Hidden => self.hidden = !self.hidden,
            Shortcut::Recursion => self.recursive = !self.recursive,
            Shortcut::Direction => {
                self.direction = match self.direction {
                    SearchDirection::Forward => SearchDirection::Backward,
                    SearchDirection::Backward => SearchDirection::Forward,
                };
            }
            Shortcut::Case => {
                self.case = match self.case {
                    SearchCase::Exact => SearchCase::AsciiInsensitive,
                    SearchCase::AsciiInsensitive => SearchCase::Exact,
                };
            }
            Shortcut::Diagnostics => {
                self.diagnostics = !self.diagnostics;
                self.selected = 0;
                self.horizontal = 0;
            }
            Shortcut::InstructionMode => {
                self.instruction_mode = match self.instruction_mode {
                    None => Some(DecodeMode::X86_16),
                    Some(DecodeMode::X86_16) => Some(DecodeMode::X86_32),
                    Some(DecodeMode::X86_32) => Some(DecodeMode::X86_64),
                    Some(DecodeMode::X86_64) => Some(DecodeMode::Arm),
                    Some(DecodeMode::Arm) => Some(DecodeMode::Thumb),
                    Some(DecodeMode::Thumb) => Some(DecodeMode::Aarch64),
                    _ => None,
                };
            }
            Shortcut::InstructionStep => {
                self.instruction_step = match self.instruction_step {
                    InstructionSearchStep::Command => InstructionSearchStep::Byte,
                    InstructionSearchStep::Byte => InstructionSearchStep::Command,
                };
            }
            Shortcut::Replace => return UiAction::OpenReplace,
        }
        UiAction::Continue
    }

    pub(super) fn key(&mut self, key: KeyEvent) -> Option<UiAction> {
        let Some(key) = Help::route_key(&mut self.help, key) else {
            return Some(UiAction::Continue);
        };
        if key.code == KeyCode::Esc || is_control_char(key, 'c') {
            if let Stage::Results(scan) = &mut self.stage
                && scan.state() == ScanState::Running
            {
                scan.cancel();
                return Some(UiAction::Continue);
            }
            if matches!(self.stage, Stage::Review(..)) {
                self.stage = Stage::Setup;
                return Some(UiAction::Continue);
            }
            return None;
        }
        if let Some(shortcut) = modal_keys::action(&self.bindings(), key) {
            return Some(
                shortcut.map_or(UiAction::Continue, |shortcut| self.run_shortcut(shortcut)),
            );
        }
        let plain = key.modifiers.is_empty();
        match &mut self.stage {
            Stage::Setup if self.current.is_some() => {
                if key.code == KeyCode::Enter && plain {
                    return Some(UiAction::ReviewMultiFiles);
                }
            }
            Stage::Setup => match key.code {
                KeyCode::Enter if plain => return Some(UiAction::ReviewMultiFiles),
                KeyCode::Tab if plain && matches!(self.scope, Scope::Directory) => {
                    self.focus = (self.focus + 1) % 3;
                }
                _ => self.edit_field(key),
            },
            Stage::Review(..) | Stage::Results(_) if plain => match key.code {
                KeyCode::Enter if matches!(self.stage, Stage::Review(..)) => {
                    let Stage::Review(set, query) =
                        std::mem::replace(&mut self.stage, Stage::Setup)
                    else {
                        unreachable!();
                    };
                    self.stage = Stage::Results(Box::new(FileSetScan::new(set, *query)));
                    self.selected = 0;
                    self.horizontal = 0;
                    self.diagnostics = false;
                }
                KeyCode::Enter if !self.diagnostics && self.selected < self.row_count() => {
                    return Some(UiAction::OpenMultiSearchHit(self.selected));
                }
                KeyCode::Down => {
                    self.selected = (self.selected + 1).min(self.row_count().saturating_sub(1))
                }
                KeyCode::Up => self.selected = self.selected.saturating_sub(1),
                KeyCode::PageDown => {
                    self.selected =
                        (self.selected + self.page()).min(self.row_count().saturating_sub(1))
                }
                KeyCode::PageUp => self.selected = self.selected.saturating_sub(self.page()),
                KeyCode::Left => self.horizontal = self.horizontal.saturating_sub(16),
                KeyCode::Right => self.horizontal = (self.horizontal + 16).min(INPUT_LIMIT),
                KeyCode::Home => self.selected = 0,
                KeyCode::End => self.selected = self.row_count().saturating_sub(1),
                _ => {}
            },
            _ => {}
        }
        Some(UiAction::Continue)
    }

    fn edit_field(&mut self, key: KeyEvent) {
        if self.field().edits(key) {
            self.error.clear();
        } else if let KeyCode::Char(ch) = key.code
            && matches!(key.modifiers, KeyModifiers::NONE | KeyModifiers::SHIFT)
            && !unsafe_terminal_character(ch)
        {
            self.error = self
                .field()
                .type_char(ch, INPUT_LIMIT)
                .err()
                .unwrap_or_default()
                .into();
        }
    }

    fn title(&self) -> &'static str {
        if matches!(self.scope, Scope::Current) {
            "Replace in current file"
        } else {
            "Find in files"
        }
    }

    pub(super) fn render(&self, frame: &mut Frame<'_>, area: Rect) {
        match &self.stage {
            Stage::Setup => self.render_setup(frame, area),
            Stage::Review(set, _) => self.render_review(frame, area, set),
            Stage::Results(scan) => self.render_results(frame, area, scan),
        }
    }

    fn render_setup(&self, frame: &mut Frame<'_>, area: Rect) {
        // Enter does not scan yet, it lists the files first.
        let keys = if self.has_input() {
            " 'Enter' = review the files "
        } else {
            ""
        };
        let title = format!(" {} ", self.title());
        let keys = Line::from(keys).centered();
        let body = two_title_dialog(frame, area, 76, 15, title.into(), keys).content;
        let mut lines = Vec::new();
        if self.current.is_some() {
            lines.push(Line::raw("Preparing the current file"));
        } else {
            lines.push(Line::raw(format!(
                "Source: {}    Pattern: {}    {:?}",
                self.scope.label(),
                self.encoding.label(),
                self.direction
            )));
            lines.push(Line::raw(format!(
                "{}Query: {}",
                if self.focus == 0 { "> " } else { "  " },
                escaped_text(&self.pattern.text())
            )));
            if matches!(self.scope, Scope::Directory) {
                lines.push(Line::raw(format!(
                    "{}Root: {}",
                    if self.focus == 1 { "> " } else { "  " },
                    escaped_text(&self.directory.text())
                )));
                lines.push(Line::raw(format!(
                    "{}Mask: {}",
                    if self.focus == 2 { "> " } else { "  " },
                    escaped_text(&self.mask.text())
                )));
                lines.push(Line::raw(format!(
                    "Hidden: {}   Recursive: {}",
                    self.hidden, self.recursive
                )));
            }
            if matches!(self.encoding, Encoding::Instructions) {
                lines.push(Line::raw(format!(
                    "Decoder: {} · Step: {:?}",
                    self.decoder_name(),
                    self.instruction_step
                )));
            } else {
                lines.push(Line::raw(format!("Case: {:?}", self.case)));
            }
        }
        if !self.error.is_empty() {
            lines.insert(0, Line::raw(escaped_text(&self.error)));
        }
        frame.render_widget(Paragraph::new(lines).style(PANEL), body);
        if self.has_input() {
            let field = match self.focus {
                1 => &self.directory,
                2 => &self.mask,
                _ => &self.pattern,
            };
            let y = 1 + self.focus as u16 + u16::from(!self.error.is_empty());
            let label_width = [9u16, 8, 8][self.focus];
            let text: String = field.values().iter().take(field.caret()).collect();
            let x = label_width.saturating_add(Line::raw(escaped_text(&text)).width() as u16);
            let line = row(body, y);
            if line.width > 0 && line.height > 0 {
                frame.set_cursor_position((line.x + x.min(line.width - 1), line.y));
            }
        }
    }

    fn decoder_name(&self) -> String {
        self.instruction_mode
            .map_or_else(|| "Inferred".to_owned(), |mode| mode.to_string())
    }

    /// The files of the set. The query is under the list.
    fn render_review(&self, frame: &mut Frame<'_>, area: Rect, set: &FileSet) {
        let window = ListWindow::new(area, text_width(area), QUERY_ROWS);
        let mut state = vec![format!("{} files to scan", set.paths().len())];
        if matches!(self.scope, Scope::Directory) {
            state.extend([
                format!("Mask {}", escaped_text(&self.mask.text())),
                format!("hidden {}", self.hidden),
                format!("recursive {}", self.recursive),
            ]);
        }
        let (state, mut note) = window.state(state);
        let options = if matches!(self.encoding, Encoding::Instructions) {
            format!(
                "{} · {:?} · first encoding per instruction",
                self.decoder_name(),
                self.instruction_step
            )
        } else {
            format!("Case: {:?}", self.case)
        };
        note.insert(
            0,
            format!(
                "{} · {} · {:?} · {options}",
                self.scope.label(),
                self.encoding.label(),
                self.direction
            ),
        );
        if !self.error.is_empty() {
            note.insert(0, escaped_text(&self.error));
        }
        let title = Line::from(format!(" {} ", self.title())).centered();
        let body = window
            .render(frame, title, Line::from(state).centered())
            .content;
        if self.diagnostics {
            self.render_rows(frame, body, set.issues().iter().map(issue_text));
        } else {
            let paths = set.paths();
            self.render_rows(
                frame,
                body,
                paths.map(|path| escaped_text(&path.to_string_lossy())),
            );
        }
        // The query can be long, so it has a row of its own.
        let query = escaped_text(&self.pattern.text());
        window.notes(frame, &[note.join(" | "), query]);
    }

    fn render_results(&self, frame: &mut Frame<'_>, area: Rect, scan: &FileSetScan) {
        let window = ListWindow::new(area, text_width(area), 1);
        let (done, total) = scan.progress();
        let (state, mut note) = window.state([
            self.title().to_owned(),
            format!(
                "{:?}: {done}/{total} files · {} hits",
                scan.state(),
                scan.hits().len()
            ),
        ]);
        // The columns scroll sideways with the rows.
        let shifted = |at: usize| at.checked_sub(self.horizontal);
        let labels: Vec<_> = if self.diagnostics {
            vec![(1, "File · Problem")]
        } else {
            [(5, "Offset"), (18, "Bytes"), (24, "File")]
                .into_iter()
                .filter_map(|(at, label)| Some((shifted(at)?, label)))
                .collect()
        };
        let body = window
            .render(frame, window.columns(&labels), Line::from(state).centered())
            .content;
        if self.diagnostics {
            self.render_rows(frame, body, scan.issues().map(issue_text));
        } else {
            self.render_rows(
                frame,
                body,
                scan.rows().map(|(path, hit)| {
                    format!(
                        "{:016X} {:>6} {}",
                        hit.offset.get(),
                        hit.original.len(),
                        escaped_text(&path.to_string_lossy())
                    )
                }),
            );
        }
        if !self.error.is_empty() {
            note.insert(0, escaped_text(&self.error));
        }
        window.note(frame, &note.join(" | "));
    }

    /// The page of rows with the selected one.
    fn render_rows(&self, frame: &mut Frame<'_>, body: Rect, rows: impl Iterator<Item = String>) {
        let page = usize::from(body.height).max(1);
        self.page.store(page, Ordering::Relaxed);
        let first = self.selected / page * page;
        for (index, text) in rows.skip(first).take(page).enumerate() {
            let text: String = text.chars().skip(self.horizontal).collect();
            let style = row_style(first + index == self.selected);
            render_row(frame, body, index, &text, style);
        }
    }
}

fn issue_text(issue: &FileSetIssue) -> String {
    format!(
        "{} · {}",
        escaped_text(&issue.path.to_string_lossy()),
        escaped_text(&issue.message)
    )
}

pub(super) fn advance(
    ui: &mut super::Ui<hiewbie::file::FileSource>,
    terminal: &mut ratatui::Terminal<super::EditorBackend<impl io::Write>>,
    guard: &mut super::TerminalGuard,
) -> io::Result<()> {
    use ratatui::crossterm::event::{Event, KeyEventKind};
    let canceled = AtomicBool::new(false);
    let resumed = std::cell::Cell::new(false);
    guard.set_input_caret(None)?;
    terminal.draw(|frame| ui.render(frame))?;
    let Some(super::Dialog::MultiSearch(panel)) = &mut ui.dialog else {
        return Ok(());
    };
    super::save::file_write_with_events(
        || {
            panel.scan_slice(&canceled);
            Ok::<_, io::Error>(())
        },
        |timeout| guard.poll_worker_event(timeout, &resumed),
        |event, _| {
            if let Some(Event::Key(key)) = event
                && key.kind != KeyEventKind::Release
                && (key.code == KeyCode::Esc || is_control_char(key, 'c'))
            {
                canceled.store(true, Ordering::Release);
            }
            Ok(())
        },
    )??;
    if canceled.load(Ordering::Acquire)
        && let Stage::Results(scan) = &mut panel.stage
    {
        scan.cancel();
    }
    super::redraw_after_worker_resume(terminal, &resumed)
}

pub(super) fn review(
    ui: &mut super::Ui<hiewbie::file::FileSource>,
    terminal: &mut ratatui::Terminal<super::EditorBackend<impl io::Write>>,
    guard: &mut super::TerminalGuard,
    deferred: &mut super::save::DeferredInputs,
    paths: Vec<PathBuf>,
    selection: Option<DirectorySelection>,
    query: FileSetQuery,
) -> io::Result<()> {
    let resumed = std::cell::Cell::new(false);
    ui.notice("Reviewing file set");
    terminal.draw(|frame| ui.render(frame))?;
    let result = super::save::prepare_cancellable_with_events(
        |cancel| FileSet::prepare(paths, selection.as_ref(), || cancel.load(Ordering::Acquire)),
        |timeout| guard.poll_worker_input(timeout, &resumed),
        |_| {
            super::redraw_after_worker_resume(terminal, &resumed)?;
            terminal.draw(|frame| ui.render(frame))?;
            Ok(())
        },
        deferred,
    )?;
    super::redraw_after_worker_resume(terminal, &resumed)?;
    if let Some(super::Dialog::MultiSearch(panel)) = &mut ui.dialog {
        panel.reviewed(match result {
            Some(Ok(set)) => Ok((set, query)),
            Some(Err(error)) => Err(error.to_string()),
            None => Err("File set review canceled".into()),
        });
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn setup_shortcuts_and_help_agree_on_instruction_and_scope_availability() {
        let mut ordinary = Panel::new();
        let current = Panel {
            scope: Scope::Current,
            ..Panel::new()
        };
        let cases = [
            (&ordinary, 2, true),
            (&current, 2, false),
            (&ordinary, 9, false),
            (&current, 10, false),
        ];
        for (panel, slot, available) in cases {
            let key = KeyEvent::new(KeyCode::F(slot), KeyModifiers::NONE);
            let bindings = panel.bindings();
            let row = bindings
                .iter()
                .filter_map(Binding::help)
                .find(|row| row.key == key)
                .unwrap();
            assert_eq!(row.available, available);
            assert_eq!(
                modal_keys::action(&bindings, key).unwrap().is_ok(),
                available
            );
        }

        ordinary.encoding = Encoding::Instructions;
        ordinary.pattern = Field::new("nop".chars().collect());
        ordinary.key(KeyEvent::new(KeyCode::F(9), KeyModifiers::NONE));
        ordinary.key(KeyEvent::new(KeyCode::F(10), KeyModifiers::NONE));
        assert_eq!(ordinary.instruction_mode, Some(DecodeMode::X86_16));
        assert_eq!(ordinary.instruction_step, InstructionSearchStep::Byte);
        assert_eq!(ordinary.pattern.text(), "nop");
    }
}
