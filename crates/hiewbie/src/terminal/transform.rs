use std::path::{Path, PathBuf};

use hiewbie::file::{self, FileSource, SaveError};
use hiewbie_core::{
    ByteSource, Error, FileOffset, TransformAction,
    formats::FileRange,
    transform::{
        MAX_TRANSFORM_SOURCE, TransformError, TransformProgram, TransformSource, TransformWidth,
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
    render::{FOCUSED_ROW, PANEL, dialog_surface},
    unsafe_terminal_character,
};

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
    Draft {
        focus: Focus,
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
    Preview,
    Done,
    Store,
    Load,
    Export,
}

const HELP: Binding<Shortcut> = Binding::help_key(Shortcut::Help);
const FILE_BINDINGS: &[Binding<Shortcut>] = &[HELP];
const PREVIEW_BINDINGS: &[Binding<Shortcut>] = &[
    HELP,
    Binding::new(9, "Export", Shortcut::Export)
        .documented("Choose a new file for the preview bytes"),
];
const PREVIEW: Binding<Shortcut> = Binding::new(7, "Prevw", Shortcut::Preview)
    .documented("Preview the output for the selected range");
const DONE: Binding<Shortcut> = Binding::new(7, "Done", Shortcut::Done)
    .documented("Keep the settings and return to the editor");
const DRAFT_BINDINGS: [[Binding<Shortcut>; 9]; 2] = [
    draft_bindings(PREVIEW, false),
    draft_bindings(PREVIEW, true),
];
const SETTINGS_BINDINGS: [[Binding<Shortcut>; 9]; 2] =
    [draft_bindings(DONE, false), draft_bindings(DONE, true)];

const fn draft_bindings(run: Binding<Shortcut>, has_error: bool) -> [Binding<Shortcut>; 9] {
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
        run,
        Binding::new(9, "Store", Shortcut::Store).documented("Choose a new file for the program"),
        Binding::new(10, "Load", Shortcut::Load).documented("Choose a Crypt program to load"),
    ]
}

struct ProgramDiagnostic {
    program: String,
    offset: String,
    length: String,
    line: usize,
    error: TransformError,
}

#[derive(Clone, Copy)]
enum Focus {
    Program,
    Offset,
    Length,
}

pub(super) struct Panel {
    action: TransformAction,
    settings: TransformSource,
    program: Field<char>,
    offset: Field<char>,
    length: Field<char>,
    default_length: bool,
    page: Page,
    error: Option<String>,
    diagnostic: Option<ProgramDiagnostic>,
    pub(super) help: Option<Help>,
}

impl Panel {
    fn new(action: TransformAction, settings: TransformSource, range: Option<FileRange>) -> Self {
        Self {
            action,
            program: Field::inserting(settings.source.chars().collect()),
            settings,
            offset: Field::new(
                range
                    .map(|range| format!("{:X}", range.offset.get()))
                    .unwrap_or_default()
                    .chars()
                    .collect(),
            ),
            length: Field::new(
                range
                    .map(|range| format!("{:X}", range.len))
                    .unwrap_or_default()
                    .chars()
                    .collect(),
            ),
            default_length: true,
            page: Page::Draft {
                focus: Focus::Program,
            },
            error: None,
            diagnostic: None,
            help: None,
        }
    }

    fn draft(&mut self) {
        self.page = Page::Draft {
            focus: Focus::Program,
        };
    }

    fn file(&mut self, operation: FileOperation) {
        self.page = Page::File {
            operation,
            path: Field::default(),
        };
        self.error = None;
    }

    fn retain_settings(&mut self) -> TransformSource {
        self.settings.source = self.program.text();
        self.settings.clone()
    }

    fn bindings(&self) -> &'static [Binding<Shortcut>] {
        match self.page {
            Page::Draft { .. } => {
                let available = usize::from(self.current_diagnostic().is_some());
                if self.action == TransformAction::Settings {
                    &SETTINGS_BINDINGS[available]
                } else {
                    &DRAFT_BINDINGS[available]
                }
            }
            Page::Preview => PREVIEW_BINDINGS,
            Page::File { .. } => FILE_BINDINGS,
            Page::Running => &[],
        }
    }

    fn help_topic(&self) -> HelpTopic {
        match self.page {
            Page::Preview => HelpTopic::CryptPreview,
            Page::File { .. } => HelpTopic::CryptPath,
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
        let modifiers = held_modifiers
            .intersection(KeyModifiers::SHIFT | KeyModifiers::CONTROL | KeyModifiers::ALT);
        modal_keys::render_layer(frame, area, self.bindings(), Bar::Compact, modifiers);
    }

    pub(super) fn paste_limit(&self) -> Option<usize> {
        if self.help.is_some() {
            return None;
        }
        match self.page {
            Page::Draft {
                focus: Focus::Program,
            } => Some(MAX_TRANSFORM_SOURCE),
            Page::Draft { .. } => Some(24),
            Page::File { .. } => Some(PATH_LIMIT),
            _ => None,
        }
    }

    pub(super) fn paste(&mut self, data: Result<&str, &'static str>) {
        if self.paste_limit().is_none() {
            return;
        }
        self.error = data
            .and_then(|data| match &mut self.page {
                Page::Draft {
                    focus: Focus::Program,
                } => {
                    let data = data.replace("\r\n", "\n");
                    if data
                        .chars()
                        .any(|ch| unsafe_terminal_character(ch) && !matches!(ch, '\n' | '\t'))
                    {
                        return Err("Crypt program input contains a control character");
                    }
                    self.program.put_text(&data, MAX_TRANSFORM_SOURCE)
                }
                Page::Draft { focus } => {
                    super::field::check_paste(data, 24)?;
                    if !data.is_ascii() {
                        return Err("Paste requires ASCII offset or length input");
                    }
                    if matches!(focus, Focus::Offset) {
                        self.offset.put_text(data, 24)
                    } else {
                        self.length.put_text(data, 24)?;
                        if !data.is_empty() {
                            self.default_length = false;
                        }
                        Ok(())
                    }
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

    fn field(&mut self, focus: Focus) -> &mut Field<char> {
        match focus {
            Focus::Program => &mut self.program,
            Focus::Offset => &mut self.offset,
            Focus::Length => {
                self.default_length = false;
                &mut self.length
            }
        }
    }

    fn range(&self, document_len: u64) -> Result<FileRange, Error> {
        let offset =
            hiewbie_core::parse_goto(&self.offset.text(), FileOffset::new(0), document_len)?;
        let length = hiewbie_core::parse_virtual_address(&self.length.text())?;
        Ok(FileRange {
            offset,
            len: length.get(),
        })
    }

    fn current_diagnostic(&self) -> Option<&ProgramDiagnostic> {
        self.diagnostic.as_ref().filter(|diagnostic| {
            diagnostic
                .program
                .chars()
                .eq(self.program.values().iter().copied())
                && diagnostic
                    .offset
                    .chars()
                    .eq(self.offset.values().iter().copied())
                && diagnostic
                    .length
                    .chars()
                    .eq(self.length.values().iter().copied())
        })
    }

    fn discard_stale_diagnostic(&mut self) {
        if self.current_diagnostic().is_none() {
            self.diagnostic = None;
        }
    }

    fn program_failed(&mut self, error: TransformError) {
        self.file_failed(&error);
        let program = self.program.text();
        self.diagnostic = error.source_line(&program).map(|line| ProgramDiagnostic {
            program,
            offset: self.offset.text(),
            length: self.length.text(),
            line,
            error,
        });
    }

    fn focus_error(&mut self) {
        let Some(diagnostic) = self.current_diagnostic() else {
            return;
        };
        let position = if diagnostic.line == 0 {
            0
        } else {
            self.program
                .values()
                .iter()
                .enumerate()
                .filter(|(_, ch)| **ch == '\n')
                .nth(diagnostic.line - 1)
                .map_or(0, |(index, _)| index + 1)
        };
        let message = diagnostic.error.to_string();
        self.program.move_caret(position);
        self.draft();
        self.file_failed(message);
    }

    fn file_failed(&mut self, error: impl ToString) {
        self.error = Some(super::escaped_text(&error.to_string()));
    }

    fn title(&self) -> &'static str {
        match &self.page {
            Page::File { operation, .. } => operation.title(),
            Page::Preview => " Crypt preview ",
            Page::Running => " Crypt progress ",
            Page::Draft { .. } => match self.action {
                TransformAction::Block => " CryBlk ",
                TransformAction::Value => " Crypt ",
                TransformAction::Settings => " CrySet ",
            },
        }
    }

    pub(super) fn render(
        &self,
        frame: &mut Frame<'_>,
        area: Rect,
        progress: Option<(usize, usize)>,
        output: Option<&[u8]>,
        read_only: bool,
    ) {
        let body = dialog_surface(frame, area, 76, 17, self.title(), PANEL);
        let mut lines = match &self.page {
            Page::Draft { focus } => self.draft_lines(*focus),
            Page::Running => {
                let (done, total) = progress.unwrap_or_default();
                vec![
                    Line::raw(format!("Processed {done} / {total} bytes")),
                    Line::raw("Esc cancels"),
                ]
            }
            Page::Preview => {
                let bytes = output.unwrap_or_default();
                let mut lines = vec![Line::raw(format!(
                    "{} bytes at file offset 0x{}",
                    bytes.len(),
                    self.offset.text()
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
                lines.push(Line::raw(if read_only {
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

    fn draft_lines(&self, focus: Focus) -> Vec<Line<'_>> {
        let focused =
            |active, line: String| Line::styled(line, if active { FOCUSED_ROW } else { PANEL });
        let mut lines = vec![Line::raw(format!(
            "{} / {}",
            self.settings.width.label(),
            self.settings.direction.label()
        ))];
        if self.action != TransformAction::Settings {
            lines.push(focused(
                matches!(focus, Focus::Offset),
                format!("Offset (hex)  {}", self.offset.text()),
            ));
            lines.push(focused(
                matches!(focus, Focus::Length),
                format!("Length (hex)  {}", self.length.text()),
            ));
        }
        let current = self.program.values()[..self.program.caret()]
            .iter()
            .filter(|ch| **ch == '\n')
            .count();
        let scroll = current.saturating_sub(3);
        for (index, line) in self
            .program
            .text()
            .split('\n')
            .enumerate()
            .skip(scroll)
            .take(4)
        {
            lines.push(focused(
                matches!(focus, Focus::Program) && index == current,
                format!(
                    "{:>3}  {}",
                    index + 1,
                    super::escaped_text(&line.replace('\t', " "))
                ),
            ));
        }
        lines
    }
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

fn edit_program(field: &mut Field<char>, key: KeyEvent) -> Result<(), &'static str> {
    if key.modifiers == KeyModifiers::NONE {
        let chars = field.values();
        let caret = field.caret();
        let start = chars[..caret]
            .iter()
            .rposition(|ch| *ch == '\n')
            .map_or(0, |index| index + 1);
        let end = chars[caret..]
            .iter()
            .position(|ch| *ch == '\n')
            .map_or(chars.len(), |index| caret + index);
        let column = caret - start;
        let destination = match key.code {
            KeyCode::Enter => return field.type_char('\n', MAX_TRANSFORM_SOURCE),
            KeyCode::Home => Some(start),
            KeyCode::End => Some(end),
            KeyCode::Up if start > 0 => {
                let previous_end = start - 1;
                let previous = chars[..previous_end]
                    .iter()
                    .rposition(|ch| *ch == '\n')
                    .map_or(0, |index| index + 1);
                Some((previous + column).min(previous_end))
            }
            KeyCode::Down if end < chars.len() => {
                let next = end + 1;
                let next_end = chars[next..]
                    .iter()
                    .position(|ch| *ch == '\n')
                    .map_or(chars.len(), |index| next + index);
                Some((next + column).min(next_end))
            }
            _ => None,
        };
        if let Some(destination) = destination {
            field.move_caret(destination);
            return Ok(());
        }
    }
    edit_field(field, key, MAX_TRANSFORM_SOURCE)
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
            Ok(range) => {
                let mut panel = Panel::new(action, self.crypt.clone(), range);
                if action == TransformAction::Value && !panel.settings.source.trim().is_empty() {
                    self.start_transform_preview(&mut panel);
                }
                self.dialog = Some(Dialog::Crypt(Box::new(panel)));
            }
            Err(error) => self.notice(error.to_string()),
        }
    }

    fn start_transform_preview(&mut self, panel: &mut Panel) {
        self.crypt = panel.retain_settings();
        panel.diagnostic = None;
        let result = panel.range(self.editor.document().len()).and_then(|range| {
            let program = TransformProgram::parse(&panel.settings.source)?;
            self.editor.start_transform(
                panel.action,
                range,
                program,
                panel.settings.width,
                panel.settings.direction,
            )
        });
        match result {
            Ok(()) => panel.page = Page::Running,
            Err(Error::Transform(error)) => panel.program_failed(error),
            Err(error) => panel.file_failed(error),
        }
    }

    pub(super) fn transform_key(&mut self, mut panel: Box<Panel>, key: KeyEvent) -> UiAction {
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
            if let Ok(shortcut) = binding {
                self.transform_shortcut(&mut panel, shortcut);
                if matches!(shortcut, Shortcut::Done) {
                    return UiAction::Continue;
                }
            }
            self.dialog = Some(Dialog::Crypt(panel));
            return UiAction::Continue;
        }
        let cancel = key.code == KeyCode::Esc || is_control_char(key, 'c');
        let plain = key.modifiers == KeyModifiers::NONE;
        let mut action = UiAction::Continue;
        match &mut panel.page {
            Page::Draft { focus } => {
                let focus = *focus;
                if cancel {
                    self.crypt = panel.retain_settings();
                    return action;
                }
                panel.error = None;
                match key.code {
                    KeyCode::Tab if plain && panel.action != TransformAction::Settings => {
                        let focus = match focus {
                            Focus::Program => Focus::Offset,
                            Focus::Offset => Focus::Length,
                            Focus::Length => Focus::Program,
                        };
                        panel.page = Page::Draft { focus };
                    }
                    _ => {
                        let result = match focus {
                            Focus::Program => edit_program(&mut panel.program, key),
                            _ => edit_field(panel.field(focus), key, 24),
                        };
                        if let Err(error) = result {
                            panel.file_failed(error);
                        }
                        panel.discard_stale_diagnostic();
                    }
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
                        Page::Draft {
                            focus: Focus::Program,
                        }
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

    fn transform_shortcut(&mut self, panel: &mut Panel, shortcut: Shortcut) {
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
                if panel.action == TransformAction::Value && panel.default_length {
                    panel.length.set(
                        format!("{:X}", panel.settings.width.bytes())
                            .chars()
                            .collect(),
                    );
                }
            }
            Shortcut::Direction => {
                panel.diagnostic = None;
                panel.settings.direction = panel.settings.direction.reversed();
            }
            Shortcut::Clear => {
                panel.diagnostic = None;
                panel.program.set(Vec::new());
                self.editor.reset_transform();
            }
            Shortcut::ClearRegisters => {
                panel.diagnostic = None;
                self.editor.clear_transform_registers();
            }
            Shortcut::GoError => panel.focus_error(),
            Shortcut::Preview => self.start_transform_preview(panel),
            Shortcut::Done => self.crypt = panel.retain_settings(),
            Shortcut::Store => match TransformProgram::parse(&panel.program.text()) {
                Ok(_) => panel.file(FileOperation::Store),
                Err(error) => panel.program_failed(error),
            },
            Shortcut::Load => panel.file(FileOperation::Load),
            Shortcut::Export => panel.file(FileOperation::Export),
            Shortcut::Help => {
                panel.help = Some(Help::new(panel.help_topic()).with_bindings(panel.bindings()));
            }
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

    pub(super) fn report_transform_load(&mut self, result: Result<TransformSource, SaveError>) {
        let Some(Dialog::Crypt(panel)) = &mut self.dialog else {
            return;
        };
        match result {
            Ok(settings) => {
                panel.diagnostic = None;
                panel.program.set(settings.source.chars().collect());
                panel.settings = settings;
                if panel.action == TransformAction::Value && panel.default_length {
                    panel.length.set(
                        format!("{:X}", panel.settings.width.bytes())
                            .chars()
                            .collect(),
                    );
                }
                panel.draft();
                panel.error = None;
                self.crypt = panel.retain_settings();
            }
            Err(error) => panel.file_failed(error),
        }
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
                    Page::Draft {
                        focus: Focus::Program,
                    }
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
