use std::cell::Cell;
use std::path::{Path, PathBuf};

use hiewbie::file::{self, FileSource, SaveError};
use hiewbie_core::{
    ByteSource, Error, FileOffset, TransformAction,
    formats::FileRange,
    transform::{
        MAX_TRANSFORM_SOURCE, TRANSFORM_REGISTERS, TransformError, TransformProgram,
        TransformSource, TransformWidth, instruction_count,
    },
};
use ratatui::{
    Frame,
    crossterm::event::{KeyCode, KeyEvent, KeyModifiers},
    layout::Rect,
    text::{Line, Span},
    widgets::{Paragraph, Wrap},
};

use super::{
    Dialog, Field, FileAccess, Help, HelpTopic, Ui, UiAction, is_control_char,
    modal_keys::{self, Bar, Binding},
    render::{
        ACTIVE_SEARCH_FIELD, FOCUSED_ROW, PANEL, dialog_surface, render_compact_alert,
        render_edit_field,
    },
    unsafe_terminal_character,
};
use crate::settings::cursor::CaretMode;

const PATH_LIMIT: usize = 4096;
const PREVIEW_BYTES: usize = 24;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum FileOperation {
    Load,
    Store,
    Export,
}

impl FileOperation {
    fn title(self) -> &'static str {
        match self {
            Self::Load => " Load Crypt program ",
            Self::Store => " Store Crypt program ",
            Self::Export => " Export Crypt preview ",
        }
    }
}

enum Page {
    /// The program list with the register column.
    Draft,
    /// The instruction field over the selected line. After Insert, Enter
    /// stores the line and closes the field as in HIEW 8.63; otherwise Enter
    /// stores it and edits the next line.
    Instruction {
        field: Field<char>,
        insert: bool,
    },
    Running,
    Preview,
    File {
        operation: FileOperation,
        path: Field<char>,
    },
}

#[derive(Clone, Copy)]
enum Shortcut {
    Help,
    Size,
    Direction,
    Clear,
    ClearRegisters,
    GoError,
    Exit,
    Store,
    Load,
    Trace,
    Export,
}

const HELP: Binding<Shortcut> = Binding::help_key(Shortcut::Help);
const FILE_BINDINGS: &[Binding<Shortcut>] = &[HELP];
const INSTRUCTION_BINDINGS: &[Binding<Shortcut>] = &[HELP];
const PREVIEW_BINDINGS: &[Binding<Shortcut>] = &[
    HELP,
    Binding::new(9, "Export", Shortcut::Export)
        .documented("Choose a new file for the preview bytes"),
];
const EXIT: Binding<Shortcut> =
    Binding::new(7, "Exit", Shortcut::Exit).documented("Keep the program and return to the editor");
const EXIT_TO_PREVIEW: Binding<Shortcut> = Binding::new(7, "Exit", Shortcut::Exit)
    .documented("Keep the program and preview the output for the block");
/// The modifiers that select a layer of the function bar.
const LAYERS: KeyModifiers = KeyModifiers::SHIFT
    .union(KeyModifiers::CONTROL)
    .union(KeyModifiers::ALT);

/// HIEW's alert when Enter stores a line that is not an instruction.
const ILLEGAL_INSTRUCTION: &str = "Illegal instruction";

/// The program list bindings, indexed by whether the draft has an
/// instruction error (1) and whether it has an instruction (2).
const BLOCK_BINDINGS: [[Binding<Shortcut>; 10]; 4] = [
    draft_bindings(EXIT_TO_PREVIEW, false, false),
    draft_bindings(EXIT_TO_PREVIEW, true, false),
    draft_bindings(EXIT_TO_PREVIEW, false, true),
    draft_bindings(EXIT_TO_PREVIEW, true, true),
];
const EDIT_BINDINGS: [[Binding<Shortcut>; 10]; 4] = [
    draft_bindings(EXIT, false, false),
    draft_bindings(EXIT, true, false),
    draft_bindings(EXIT, false, true),
    draft_bindings(EXIT, true, true),
];

const fn draft_bindings(
    exit: Binding<Shortcut>,
    has_error: bool,
    has_program: bool,
) -> [Binding<Shortcut>; 10] {
    [
        HELP,
        Binding::new(2, "Size", Shortcut::Size).documented("Cycle the input unit size"),
        Binding::new(3, "Direct", Shortcut::Direction).documented("Switch traversal direction"),
        Binding::new(4, "Clear", Shortcut::Clear)
            .documented("Clear the program and interpreter state"),
        Binding::new(5, "ClrReg", Shortcut::ClearRegisters).documented("Clear saved registers"),
        Binding::new(6, "GoErr", Shortcut::GoError)
            .documented("Go to the instruction at the last program error")
            .disabled_if(!has_error, "No instruction error for the current draft"),
        exit,
        Binding::new(9, "Store", Shortcut::Store).documented("Choose a new file for the program"),
        Binding::new(10, "Load", Shortcut::Load).documented("Choose a Crypt program to load"),
        // HIEW 8.63 labels F11 only at 100 columns but traces at 80 too.
        Binding::new(11, "Trace", Shortcut::Trace)
            .documented("Run the instruction at the start line on the registers")
            .disabled_if(!has_program, "Enter a Crypt instruction first"),
    ]
}

/// HIEW 8.63 draws the Crypt window 64 cells wide, including its margin.
const WINDOW_WIDTH: u16 = 64;
/// The line number, the start marker and the instruction text.
const NUMBER_WIDTH: u16 = 3;
const INSTRUCTION_WIDTH: u16 = 30;
/// The instruction field: 30 cells inside a 38×5 window with its margin.
const FIELD_WINDOW: (u16, u16) = (38, 5);

struct ProgramDiagnostic {
    program: String,
    line: usize,
    error: TransformError,
}

/// What the window shows from the editor besides the program.
pub(super) struct CryptState<'a> {
    pub(super) progress: Option<(usize, usize)>,
    pub(super) output: Option<&'a [u8]>,
    pub(super) read_only: bool,
    pub(super) registers: [u64; 16],
    /// The zero-based program line where the next run starts.
    pub(super) start_line: usize,
}

pub(super) struct Panel {
    action: TransformAction,
    settings: TransformSource,
    lines: Vec<String>,
    /// The selected line. `lines.len()` selects the empty line after the program.
    selected: usize,
    /// The list rows of the last frame, for PgUp and PgDn.
    list_rows: Cell<usize>,
    preview: Option<FileRange>,
    page: Page,
    error: Option<String>,
    diagnostic: Option<ProgramDiagnostic>,
    /// HIEW's red alert over the window, such as `Division by 0` from Trace.
    /// The next key closes it and does nothing else.
    alert: Option<&'static str>,
    /// The Shift, Ctrl or Alt layer of the last key. HIEW 8.63 keeps it on
    /// the program list bar after the release, until the next key.
    layer: KeyModifiers,
    pub(super) help: Option<Help>,
}

impl Panel {
    fn new(action: TransformAction, settings: TransformSource) -> Self {
        let lines: Vec<String> = settings.source.lines().map(str::to_owned).collect();
        Self {
            action,
            selected: lines.len(),
            lines,
            settings,
            list_rows: Cell::new(1),
            preview: None,
            page: Page::Draft,
            error: None,
            diagnostic: None,
            alert: None,
            layer: KeyModifiers::NONE,
            help: None,
        }
    }

    pub(super) fn source(&self) -> String {
        self.lines.join("\n")
    }

    /// Whether a line holds an instruction rather than a comment.
    fn has_instruction(&self) -> bool {
        self.lines.iter().any(|line| instruction_count(line) != 0)
    }

    fn set_source(&mut self, source: &str) {
        self.lines = source.lines().map(str::to_owned).collect();
        self.selected = self.lines.len();
    }

    fn draft(&mut self) {
        self.page = Page::Draft;
    }

    fn file(&mut self, operation: FileOperation) {
        self.page = Page::File {
            operation,
            path: Field::default(),
        };
        self.error = None;
    }

    fn retain_settings(&mut self) -> TransformSource {
        self.settings.source = self.source();
        self.settings.clone()
    }

    fn bindings(&self) -> &'static [Binding<Shortcut>] {
        if self.alert.is_some() {
            return &[];
        }
        match self.page {
            Page::Draft => {
                let available = usize::from(self.current_diagnostic().is_some())
                    + 2 * usize::from(self.has_instruction());
                if self.action == TransformAction::Block {
                    &BLOCK_BINDINGS[available]
                } else {
                    &EDIT_BINDINGS[available]
                }
            }
            Page::Instruction { .. } => INSTRUCTION_BINDINGS,
            Page::Preview => PREVIEW_BINDINGS,
            Page::File { .. } => FILE_BINDINGS,
            Page::Running => &[],
        }
    }

    fn help_topic(&self) -> HelpTopic {
        match self.page {
            Page::Preview => HelpTopic::CryptPreview,
            Page::File { .. } => HelpTopic::CryptPath,
            Page::Instruction { .. } => HelpTopic::CryptInstruction,
            _ if self.action == TransformAction::Settings => HelpTopic::CryptSettings,
            _ => HelpTopic::CryptDraft,
        }
    }

    pub(super) fn render_functions(
        &self,
        frame: &mut Frame<'_>,
        area: Rect,
        held_modifiers: KeyModifiers,
    ) {
        let sticky = if matches!(self.page, Page::Draft) {
            self.layer
        } else {
            KeyModifiers::NONE
        };
        let modifiers = (held_modifiers | sticky).intersection(LAYERS);
        // HIEW 8.63 draws twelve slots; wide screens show the last two.
        modal_keys::render_layer(frame, area, self.bindings(), Bar::TwelveSlots, modifiers);
    }

    pub(super) fn caret_mode(&self) -> CaretMode {
        match &self.page {
            Page::Instruction { field, .. } | Page::File { path: field, .. } => field.caret_mode(),
            _ => CaretMode::Overwrite,
        }
    }

    /// Only the instruction field shows the terminal caret.
    pub(super) fn has_caret(&self) -> bool {
        self.help.is_none() && self.alert.is_none() && matches!(self.page, Page::Instruction { .. })
    }

    pub(super) fn paste_limit(&self) -> Option<usize> {
        if self.help.is_some() || self.alert.is_some() {
            return None;
        }
        match self.page {
            Page::Draft | Page::Instruction { .. } => Some(MAX_TRANSFORM_SOURCE),
            Page::File { .. } => Some(PATH_LIMIT),
            _ => None,
        }
    }

    pub(super) fn paste(&mut self, data: Result<&str, &'static str>) {
        if self.paste_limit().is_none() {
            return;
        }
        let budget = self.line_budget();
        self.error = data
            .and_then(|data| match &mut self.page {
                Page::Draft => {
                    let data = data.replace("\r\n", "\n");
                    if data
                        .chars()
                        .any(|ch| unsafe_terminal_character(ch) && !matches!(ch, '\n' | '\t'))
                    {
                        return Err("Crypt program input contains a control character");
                    }
                    let pasted: Vec<String> = data.lines().map(str::to_owned).collect();
                    let added = pasted.iter().map(|line| line.len() + 1).sum::<usize>();
                    if self.source().len() + added > MAX_TRANSFORM_SOURCE {
                        return Err("Input limit reached");
                    }
                    let at = self.selected.min(self.lines.len());
                    self.selected = at + pasted.len();
                    self.lines.splice(at..at, pasted);
                    Ok(())
                }
                Page::Instruction { field, .. } => {
                    if data.contains(['\r', '\n']) {
                        return Err("Paste one Crypt instruction at a time");
                    }
                    if data
                        .chars()
                        .any(|ch| unsafe_terminal_character(ch) && ch != '\t')
                    {
                        return Err("Crypt program input contains a control character");
                    }
                    field.put_text(data, budget)
                }
                Page::File { path, .. } => {
                    super::field::check_paste(data, PATH_LIMIT)?;
                    path.put_text(data, PATH_LIMIT)
                }
                _ => Ok(()),
            })
            .err()
            .map(str::to_owned);
        self.discard_stale_diagnostic();
    }

    /// The bytes that the selected line can hold within the source limit.
    fn line_budget(&self) -> usize {
        let others = self
            .lines
            .iter()
            .enumerate()
            .filter(|(index, _)| *index != self.selected)
            .map(|(_, line)| line.len() + 1)
            .sum::<usize>();
        MAX_TRANSFORM_SOURCE.saturating_sub(others)
    }

    fn select(&mut self, line: usize) {
        self.selected = line.min(self.lines.len());
    }

    fn open_field(&mut self, text: &str, insert: bool) {
        self.page = Page::Instruction {
            field: Field::new(text.chars().collect()),
            insert,
        };
    }

    /// Store the field text as HIEW does: refuse a line that is not an
    /// instruction, then edit the next line, or close the field after Insert.
    /// Blank and comment lines are valid, as the owner approved in CRY-01.
    fn store_instruction(&mut self) {
        let Page::Instruction { field, insert } = &self.page else {
            return;
        };
        let text = field.text();
        let insert = *insert;
        if text.is_empty() && self.selected == self.lines.len() {
            self.draft();
            return;
        }
        if text.len() > self.line_budget() {
            self.file_failed("Input limit reached");
            return;
        }
        if hiewbie_core::transform::check_line(&text).is_err() {
            self.alert = Some(ILLEGAL_INSTRUCTION);
            return;
        }
        if let Some(line) = self.lines.get_mut(self.selected) {
            *line = text;
        } else {
            self.lines.push(text);
        }
        self.discard_stale_diagnostic();
        if insert {
            self.draft();
            return;
        }
        self.select(self.selected + 1);
        let following = self.lines.get(self.selected).map_or("", String::as_str);
        let following = following.to_owned();
        self.open_field(&following, false);
    }

    /// Insert an empty line after the selected one and edit it, as HIEW's
    /// Insert does.
    fn insert_line(&mut self) {
        if self.source().len() >= MAX_TRANSFORM_SOURCE {
            self.file_failed("Input limit reached");
            return;
        }
        let at = (self.selected + 1).min(self.lines.len());
        self.lines.insert(at, String::new());
        self.select(at);
        self.discard_stale_diagnostic();
        self.open_field("", true);
    }

    fn edit_instruction(&mut self, key: KeyEvent) {
        let budget = self.line_budget();
        if let Page::Instruction { field, .. } = &mut self.page
            && let Err(error) = edit_field(field, key, budget)
        {
            self.file_failed(error);
        }
    }

    fn list_key(&mut self, key: KeyEvent) {
        let rows = self.list_rows.get().max(1);
        match (key.code, key.modifiers) {
            (KeyCode::Up, KeyModifiers::NONE) => self.select(self.selected.saturating_sub(1)),
            (KeyCode::Down, KeyModifiers::NONE) => self.select(self.selected + 1),
            (KeyCode::PageUp, KeyModifiers::NONE) => {
                self.select(self.selected.saturating_sub(rows - 1));
            }
            (KeyCode::PageDown, KeyModifiers::NONE) => self.select(self.selected + rows - 1),
            (KeyCode::Home, KeyModifiers::NONE) => self.select(0),
            (KeyCode::End, KeyModifiers::NONE) => self.select(self.lines.len()),
            (KeyCode::Enter, KeyModifiers::NONE) => {
                let text = self.lines.get(self.selected).cloned().unwrap_or_default();
                self.open_field(&text, false);
            }
            // Ctrl+B stands in for the Insert key that a Mac keyboard lacks.
            (KeyCode::Insert, KeyModifiers::NONE)
            | (KeyCode::Char('b' | 'B'), KeyModifiers::CONTROL) => self.insert_line(),
            (KeyCode::Delete, KeyModifiers::NONE) => {
                if self.selected < self.lines.len() {
                    self.lines.remove(self.selected);
                    self.discard_stale_diagnostic();
                }
            }
            (KeyCode::Char(ch), KeyModifiers::NONE | KeyModifiers::SHIFT)
                if !unsafe_terminal_character(ch) =>
            {
                self.open_field(&ch.to_string(), false);
            }
            _ => {}
        }
    }

    fn current_diagnostic(&self) -> Option<&ProgramDiagnostic> {
        self.diagnostic
            .as_ref()
            .filter(|diagnostic| diagnostic.program == self.source())
    }

    fn discard_stale_diagnostic(&mut self) {
        if self.current_diagnostic().is_none() {
            self.diagnostic = None;
        }
    }

    fn program_failed(&mut self, error: TransformError) {
        self.file_failed(&error);
        let program = self.source();
        self.diagnostic = error.source_line(&program).map(|line| ProgramDiagnostic {
            program,
            line,
            error,
        });
    }

    fn focus_error(&mut self) {
        let Some(diagnostic) = self.current_diagnostic() else {
            return;
        };
        let line = diagnostic.line;
        let message = diagnostic.error.to_string();
        self.select(line);
        self.draft();
        self.file_failed(message);
    }

    fn file_failed(&mut self, error: impl ToString) {
        self.error = Some(super::escaped_text(&error.to_string()));
    }

    fn title(&self) -> Line<'static> {
        Line::raw(match &self.page {
            Page::File { operation, .. } => operation.title().to_owned(),
            Page::Preview => " Crypt preview ".to_owned(),
            Page::Running => " Crypt progress ".to_owned(),
            Page::Draft | Page::Instruction { .. } => format!(
                "══[{:>5}/{:<8}]",
                self.settings.width.label(),
                self.settings.direction.label()
            ),
        })
    }

    pub(super) fn render(&self, frame: &mut Frame<'_>, area: Rect, state: &CryptState<'_>) {
        let height = area.height.saturating_sub(4);
        let body = dialog_surface(frame, area, WINDOW_WIDTH, height, self.title(), PANEL);
        let mut lines = match &self.page {
            Page::Draft | Page::Instruction { .. } => {
                self.render_list(frame, body, state);
                if let Page::Instruction { field, .. } = &self.page {
                    render_instruction_field(frame, area, field, self.has_caret());
                }
                if let Some(alert) = self.alert {
                    render_compact_alert(frame, area, alert);
                }
                return;
            }
            Page::Running => {
                let (done, total) = state.progress.unwrap_or_default();
                vec![
                    Line::raw(format!("Processed {done} / {total} bytes")),
                    Line::raw("Esc cancels"),
                ]
            }
            Page::Preview => {
                let bytes = state.output.unwrap_or_default();
                let mut lines = vec![Line::raw(format!(
                    "{} bytes at file offset 0x{:X}",
                    bytes.len(),
                    self.preview.map_or(0, |range| range.offset.get())
                ))];
                for (index, chunk) in bytes[..bytes.len().min(PREVIEW_BYTES)]
                    .chunks(8)
                    .enumerate()
                {
                    let data = chunk
                        .iter()
                        .map(|value| format!("{value:02X}"))
                        .collect::<Vec<_>>()
                        .join(" ");
                    lines.push(Line::raw(format!("+{:04X}  {data}", index * 8)));
                }
                if bytes.len() > PREVIEW_BYTES {
                    lines.push(Line::raw("Full output is available through Export."));
                }
                lines.push(Line::raw(if state.read_only {
                    "Read-only | Esc Back"
                } else {
                    "Enter Apply | Esc Back"
                }));
                lines
            }
            Page::File { operation, path } => vec![
                Line::raw(if *operation == FileOperation::Load {
                    "Program path"
                } else {
                    "New destination path"
                }),
                field_line(path, usize::from(body.width)),
                Line::raw("Enter Confirm | Esc Back"),
            ],
        };
        if let Some(error) = &self.error {
            lines.insert(0, Line::raw(error));
        }
        frame.render_widget(
            Paragraph::new(lines)
                .style(PANEL)
                .wrap(Wrap { trim: false }),
            body,
        );
    }

    /// Draw the numbered program on the left and the registers on the right.
    fn render_list(&self, frame: &mut Frame<'_>, body: Rect, state: &CryptState<'_>) {
        let separator = NUMBER_WIDTH + 1 + INSTRUCTION_WIDTH;
        if body.height == 0 || body.width <= separator {
            return;
        }
        let mut rows = usize::from(body.height);
        if let Some(error) = &self.error {
            rows -= 1;
            frame.render_widget(
                Paragraph::new(error.as_str()).style(PANEL),
                Rect::new(body.x, body.bottom() - 1, body.width, 1),
            );
        }
        self.list_rows.set(rows.max(1));
        let first = self.selected.saturating_sub(rows.saturating_sub(1));
        let selected_row = matches!(self.page, Page::Draft | Page::Instruction { .. });
        // The gutter numbers instructions as LOOP does and stays blank on
        // blank and comment lines (CRY-01). Without them it shows HIEW's
        // line numbers.
        let mut number = self.lines[..first.min(self.lines.len())]
            .iter()
            .filter(|line| instruction_count(line) != 0)
            .count();
        for row in 0..rows {
            let y = body.y + row as u16;
            let index = first + row;
            let text = if index <= self.lines.len() {
                let instruction = self.lines.get(index).map_or("", String::as_str);
                let marker = if index == state.start_line {
                    '→'
                } else {
                    ' '
                };
                let gutter = if index == self.lines.len() || instruction_count(instruction) != 0 {
                    number += 1;
                    number.to_string()
                } else {
                    String::new()
                };
                format!(
                    "{gutter:>3}{marker}{}",
                    super::escaped_text(&instruction.replace('\t', " "))
                )
            } else {
                String::new()
            };
            let list = Rect::new(body.x, y, separator, 1);
            frame.render_widget(Paragraph::new(text).style(PANEL), list);
            if selected_row && index == self.selected {
                frame.buffer_mut().set_style(
                    Rect::new(body.x + 1, y, separator - 1, 1),
                    ACTIVE_SEARCH_FIELD,
                );
            }
            let register =
                TRANSFORM_REGISTERS
                    .get(row)
                    .map_or_else(String::new, |(name, index)| {
                        let value = state.registers[*index];
                        format!(
                            " {name:<3}={:08X}`{:08X} ",
                            value >> 32,
                            value & 0xFFFF_FFFF
                        )
                    });
            frame.render_widget(
                Paragraph::new(format!("│{register}")).style(PANEL),
                Rect::new(body.x + separator, y, body.width - separator, 1),
            );
        }
    }
}

fn render_instruction_field(frame: &mut Frame<'_>, area: Rect, field: &Field<char>, caret: bool) {
    let (width, height) = FIELD_WINDOW;
    let body = dialog_surface(frame, area, width, height, Line::default(), PANEL);
    if body.height == 0 || body.width < 3 {
        return;
    }
    let input = Rect::new(
        body.x + 1,
        body.y,
        (body.width - 2).min(INSTRUCTION_WIDTH),
        1,
    );
    render_edit_field(
        frame,
        input,
        &field.text(),
        caret.then_some(field.caret()),
        ACTIVE_SEARCH_FIELD,
        true,
    );
}

fn field_line(field: &Field<char>, width: usize) -> Line<'static> {
    let scroll = field.caret().saturating_sub(width.saturating_sub(1));
    let before = field.values()[scroll..field.caret()]
        .iter()
        .collect::<String>();
    let after = &field.values()[field.caret()..];
    let cell = after.first().copied().unwrap_or(' ');
    Line::from(vec![
        Span::raw(before),
        Span::styled(cell.to_string(), FOCUSED_ROW),
        Span::raw(after.iter().skip(1).collect::<String>()),
    ])
}

fn edit_field(field: &mut Field<char>, key: KeyEvent, limit: usize) -> Result<(), &'static str> {
    if !field.edits(key)
        && matches!(key.modifiers, KeyModifiers::NONE | KeyModifiers::SHIFT)
        && let KeyCode::Char(ch) = key.code
        && !unsafe_terminal_character(ch)
    {
        field.type_char(ch, limit)?;
    }
    Ok(())
}

impl<S: ByteSource> Ui<S> {
    pub(super) fn open_transform(&mut self, action: TransformAction) {
        match self.editor.transform_range(action, self.crypt.width) {
            Ok(_) => {
                let mut panel = Panel::new(action, self.crypt.clone());
                // Ctrl+F7 and Alt+F3 open the window with their layer on the bar.
                panel.layer = self.held_function_layer();
                if action == TransformAction::Value && !panel.settings.source.trim().is_empty() {
                    self.start_transform_preview(&mut panel);
                }
                self.dialog = Some(Dialog::Crypt(Box::new(panel)));
            }
            Err(error) => self.notice(error.to_string()),
        }
    }

    pub(super) fn crypt_state(&self, panel: &Panel) -> CryptState<'_> {
        CryptState {
            progress: self.editor.transform_progress(),
            output: self.editor.transform_output(),
            read_only: self.editor.is_read_only(),
            registers: self.editor.transform_registers(),
            start_line: self.editor.transform_start_line(&panel.source()),
        }
    }

    fn start_transform_preview(&mut self, panel: &mut Panel) {
        self.crypt = panel.retain_settings();
        panel.diagnostic = None;
        panel.preview = None;
        let result = self
            .editor
            .transform_range(panel.action, panel.settings.width)
            .and_then(|range| {
                let range = range.unwrap_or(FileRange {
                    offset: FileOffset::new(0),
                    len: 0,
                });
                let program = TransformProgram::parse(&panel.settings.source)?;
                self.editor.start_transform(
                    panel.action,
                    range,
                    program,
                    panel.settings.width,
                    panel.settings.direction,
                )?;
                panel.preview = Some(range);
                Ok(())
            });
        match result {
            Ok(()) => panel.page = Page::Running,
            Err(Error::Transform(error)) => panel.program_failed(error),
            Err(error) => panel.file_failed(error),
        }
    }

    pub(super) fn transform_key(&mut self, mut panel: Box<Panel>, key: KeyEvent) -> UiAction {
        panel.layer = key.modifiers.intersection(LAYERS);
        // As in HIEW 8.63 any key closes the alert and does nothing else.
        if panel.alert.take().is_some() {
            self.dialog = Some(Dialog::Crypt(panel));
            return UiAction::Continue;
        }
        if panel.help.is_some() && modal_keys::action(modal_keys::HELP_KEYS, key).is_some() {
            panel.help = None;
            self.dialog = Some(Dialog::Crypt(panel));
            return UiAction::Continue;
        }
        let Some(key) = Help::route_key(&mut panel.help, key) else {
            self.dialog = Some(Dialog::Crypt(panel));
            return UiAction::Continue;
        };
        let bindings = panel.bindings();
        if let Some(binding) = modal_keys::action(bindings, key) {
            if let Ok(shortcut) = binding
                && self.transform_shortcut(&mut panel, shortcut)
            {
                return UiAction::Continue;
            }
            self.dialog = Some(Dialog::Crypt(panel));
            return UiAction::Continue;
        }
        let cancel = key.code == KeyCode::Esc || is_control_char(key, 'c');
        let plain = key.modifiers == KeyModifiers::NONE;
        let mut action = UiAction::Continue;
        match &mut panel.page {
            Page::Draft => {
                if cancel {
                    self.crypt = panel.retain_settings();
                    return action;
                }
                panel.error = None;
                let typed = matches!(key.modifiers, KeyModifiers::NONE | KeyModifiers::SHIFT);
                match key.code {
                    // HIEW 8.63 moves the start line with Plus and Minus, on
                    // the keypad or typed; neither opens the field.
                    KeyCode::Char('+') if typed => {
                        self.editor.next_transform_start(&panel.source());
                    }
                    KeyCode::Char('-') if typed => {
                        self.editor.previous_transform_start(&panel.source());
                    }
                    _ => panel.list_key(key),
                }
            }
            Page::Instruction { .. } => {
                panel.error = None;
                if cancel {
                    panel.draft();
                } else if key.code == KeyCode::Enter && plain {
                    panel.store_instruction();
                } else {
                    panel.edit_instruction(key);
                }
            }
            Page::Preview => {
                if cancel {
                    self.editor.cancel_transform();
                    panel.draft();
                } else if key.code == KeyCode::Enter && plain {
                    let starting_format = (!self.editor.is_editing())
                        .then(|| self.editor.executable().map(|image| image.format));
                    match self.editor.apply_transform() {
                        Ok(()) => {
                            if let Some(format) = starting_format {
                                self.edit_format = format;
                            }
                            if self.editor.is_editing() {
                                self.file_access = FileAccess::Write;
                            }
                            self.clear_hex_entry();
                            self.notice("Crypt applied to pending edits");
                            return action;
                        }
                        Err(error) => panel.file_failed(error),
                    }
                }
            }
            Page::File { operation, path } => {
                let operation = *operation;
                if cancel {
                    panel.page = if operation == FileOperation::Export {
                        Page::Preview
                    } else {
                        Page::Draft
                    };
                    panel.error = None;
                } else if key.code == KeyCode::Enter && plain {
                    if path.values().is_empty() {
                        panel.file_failed("Enter a path");
                    } else {
                        action = UiAction::CryptFile(operation, PathBuf::from(path.text()));
                    }
                } else if let Err(error) = edit_field(path, key, PATH_LIMIT) {
                    panel.file_failed(error);
                }
            }
            Page::Running if cancel => {
                self.editor.cancel_transform();
                panel.draft();
                panel.file_failed("Crypt preview canceled");
            }
            Page::Running => {}
        }
        self.dialog = Some(Dialog::Crypt(panel));
        action
    }

    /// Run a function key of the window. Return whether the window closed.
    fn transform_shortcut(&mut self, panel: &mut Panel, shortcut: Shortcut) -> bool {
        if !matches!(shortcut, Shortcut::Help) {
            panel.error = None;
        }
        match shortcut {
            Shortcut::Size => {
                panel.diagnostic = None;
                let current = TransformWidth::ALL
                    .iter()
                    .position(|width| *width == panel.settings.width)
                    .unwrap_or_default();
                panel.settings.width =
                    TransformWidth::ALL[(current + 1) % TransformWidth::ALL.len()];
            }
            Shortcut::Direction => {
                panel.diagnostic = None;
                panel.settings.direction = panel.settings.direction.reversed();
            }
            Shortcut::Clear => {
                panel.diagnostic = None;
                panel.set_source("");
                self.editor.reset_transform();
            }
            Shortcut::ClearRegisters => {
                panel.diagnostic = None;
                self.editor.clear_transform_registers();
            }
            Shortcut::GoError => panel.focus_error(),
            Shortcut::Exit if panel.action == TransformAction::Block => {
                self.start_transform_preview(panel);
            }
            Shortcut::Exit => {
                self.crypt = panel.retain_settings();
                return true;
            }
            Shortcut::Store => match TransformProgram::parse(&panel.source()) {
                Ok(_) => panel.file(FileOperation::Store),
                Err(error) => panel.program_failed(error),
            },
            Shortcut::Load => panel.file(FileOperation::Load),
            Shortcut::Trace => match TransformProgram::parse(&panel.source()) {
                Ok(program) => match self.editor.trace_transform(&program) {
                    Ok(()) => {}
                    // HIEW 8.63 reports the failing instruction in an alert and
                    // keeps the start on it; GoErr stays unavailable.
                    Err(Error::Transform(error)) => panel.alert = Some(error.reason()),
                    Err(error) => panel.file_failed(error),
                },
                Err(error) => panel.program_failed(error),
            },
            Shortcut::Export => panel.file(FileOperation::Export),
            Shortcut::Help => {
                panel.help = Some(Help::new(panel.help_topic()).with_bindings(panel.bindings()));
            }
        }
        false
    }

    pub(super) fn report_transform_load(&mut self, result: Result<TransformSource, SaveError>) {
        let Some(Dialog::Crypt(panel)) = &mut self.dialog else {
            return;
        };
        match result {
            Ok(settings) => {
                // HIEW 8.63 clears the registers and starts at line 1.
                self.editor.reset_transform();
                panel.diagnostic = None;
                panel.set_source(&settings.source);
                panel.settings = settings;
                panel.draft();
                panel.error = None;
                self.crypt = panel.retain_settings();
            }
            Err(error) => panel.file_failed(error),
        }
    }

    pub(super) fn report_transform_progress(&mut self, result: Result<bool, SaveError>) {
        let Some(Dialog::Crypt(panel)) = &mut self.dialog else {
            return;
        };
        match result {
            Ok(true) => panel.page = Page::Preview,
            Ok(false) => {}
            Err(error) => {
                self.editor.cancel_transform();
                panel.draft();
                match error {
                    SaveError::Document(Error::Transform(error)) => panel.program_failed(error),
                    SaveError::Canceled => panel.file_failed("Crypt preview canceled"),
                    error => panel.file_failed(error),
                }
            }
        }
    }
}

impl Ui<FileSource> {
    pub(super) fn load_transform_file(path: &Path) -> Result<TransformSource, SaveError> {
        file::read_transform_program(path)
    }

    pub(super) fn write_transform_file(&mut self, operation: FileOperation, path: &Path) {
        let Some(Dialog::Crypt(panel)) = &mut self.dialog else {
            return;
        };
        let source = self.editor.document().source();
        let result = match operation {
            FileOperation::Load => return,
            FileOperation::Store => panel
                .retain_settings()
                .store()
                .map_err(|error| SaveError::Document(error.into()))
                .and_then(|text| file::write_new_transform_file(source, path, text.as_bytes())),
            FileOperation::Export => self
                .editor
                .transform_output()
                .ok_or(SaveError::Unsupported("The Crypt preview is unavailable"))
                .and_then(|output| file::write_new_transform_file(source, path, output)),
        };
        match result {
            Ok(()) => {
                panel.page = if operation == FileOperation::Export {
                    Page::Preview
                } else {
                    Page::Draft
                };
                panel.error = Some(
                    if operation == FileOperation::Export {
                        "Crypt preview exported"
                    } else {
                        "Crypt program stored"
                    }
                    .into(),
                );
            }
            Err(error) => panel.file_failed(error),
        }
    }
}
