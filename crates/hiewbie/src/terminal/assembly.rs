use hiewbie_core::assembly::{AssemblyError, MAX_SOURCE_BYTES};
use hiewbie_core::formats::VirtualAddress;
use hiewbie_core::instructions::DecodeMode;
use hiewbie_core::{
    AssemblyPadding, AssemblyPatch, AssemblySpan, ByteSource, Editor, Error, MAX_EDIT_BYTES,
};
use ratatui::Frame;
use ratatui::layout::{Margin, Rect};
use ratatui::style::Color;
use ratatui::text::Line;
use ratatui::widgets::Paragraph;

use super::field::{Field, History, HistoryMenu, check_paste};
use super::modal_keys::{self, Binding};
use super::render::{
    ACTIVE_SEARCH_FIELD, ERROR_PANEL, FOCUSED_ROW, HEADER, PANEL, dialog_surface,
    dialog_surface_with_bottom_title, render_question, row, two_title_dialog,
};
use super::symbol_info::wrap;
use super::{
    Dialog, Help, HelpTopic, KeyCode, KeyEvent, KeyModifiers, Ui, escaped_text, is_control_char,
};
use crate::settings::cursor::CaretMode;

pub(super) struct AssemblyInput {
    source: AssemblyField,
    mode: DecodeMode,
    address: VirtualAddress,
    length: usize,
    stage: Stage,
    error: Option<String>,
    pub(super) help: Option<Help>,
}

enum Stage {
    Input,
    Choice(Choices),
    Review(Box<Review>),
    /// The instruction is longer than the old one.
    Overwrite(Box<AssemblyPatch>),
}

pub(super) struct Choices {
    pub(super) bytes: Vec<Vec<u8>>,
    pub(super) selected: usize,
}

impl Choices {
    pub(super) fn navigate(&mut self, code: KeyCode) {
        let last = self.bytes.len() - 1;
        self.selected = match code {
            KeyCode::Up => self.selected.saturating_sub(1),
            KeyCode::Down => (self.selected + 1).min(last),
            KeyCode::Home => 0,
            KeyCode::End => last,
            _ => self.selected,
        };
    }
}

struct Review {
    candidate: usize,
    bytes: Vec<u8>,
    span: usize,
    padding: AssemblyPadding,
    patch: Result<AssemblyPatch, Error>,
    first_byte: usize,
}

#[derive(Clone, Copy)]
pub(super) enum Function {
    Help,
    Select,
}

const INPUT_KEYS: &[Binding<Function>] = &[
    Binding::help_key(Function::Help),
    Binding::new(4, "Select", Function::Select).documented("Toggle the encoding-choice list"),
];

impl AssemblyInput {
    pub(super) fn at<S: ByteSource>(editor: &mut Editor<S>) -> Result<Self, Error> {
        let (mode, instruction) = editor.assembly_site()?;
        let length = instruction.length;
        let address = instruction.address;
        Ok(Self {
            source: AssemblyField::prefilled(&instruction.text),
            mode,
            address,
            length,
            stage: Stage::Input,
            error: None,
            help: None,
        })
    }

    pub(super) fn caret_mode(&self) -> CaretMode {
        self.source.caret_mode()
    }

    pub(super) fn has_caret(&self) -> bool {
        self.error.is_none()
            && self.help.is_none()
            && !self.source.browsing_history()
            && matches!(self.stage, Stage::Input)
    }

    pub(super) fn paste_limit(&self) -> Option<usize> {
        self.has_caret().then_some(MAX_SOURCE_BYTES)
    }

    pub(super) fn paste(&mut self, data: Result<&str, &'static str>) {
        if self.has_caret() {
            self.error = self.source.paste(data).err().map(str::to_owned);
        }
    }

    pub(super) fn functions(&self) -> &'static [Binding<Function>] {
        if self.has_caret() { INPUT_KEYS } else { &[] }
    }

    fn input_key(&mut self, key: KeyEvent) {
        if key.code == KeyCode::Delete
            && key.modifiers.is_empty()
            && self.source.text.replaces_on_input()
        {
            self.source.clear();
        } else if let Err(error) = self.source.edit(key) {
            self.reject(Error::Assembly(error));
        }
    }

    fn reject(&mut self, error: Error) {
        self.error = Some(match error {
            Error::Assembly(AssemblyError::UnknownMnemonic(_)) => "Illegal instruction".into(),
            Error::Assembly(AssemblyError::UnresolvedSymbol(_)) => "Name not found".into(),
            other => escaped_text(&other.to_string()),
        });
    }
}

pub(super) struct AssemblyField {
    text: Field<char>,
    history: Option<HistoryMenu>,
}

impl AssemblyField {
    pub(super) fn new(text: &str) -> Self {
        Self {
            text: Field::new(text.chars().collect()),
            history: None,
        }
    }

    pub(super) fn text(&self) -> String {
        self.text.text()
    }

    pub(super) fn clear(&mut self) {
        self.text.set(Vec::new());
    }

    pub(super) fn prefilled(text: &str) -> Self {
        let mut field = Self::new(text);
        field.text.replace_on_next_input();
        field
    }

    pub(super) fn caret_mode(&self) -> CaretMode {
        self.text.caret_mode()
    }

    pub(super) fn browsing_history(&self) -> bool {
        self.history.is_some()
    }

    pub(super) fn history_key(&mut self, key: KeyEvent, history: &History<String>) -> bool {
        if self.browsing_history() {
            if let Some(source) = history.pick(&mut self.history, key) {
                self.text.set(source.chars().collect());
            }
        } else if key.code == KeyCode::PageDown && key.modifiers.is_empty() {
            self.history = history.menu();
        } else {
            return false;
        }
        true
    }

    pub(super) fn edit(&mut self, key: KeyEvent) -> Result<(), AssemblyError> {
        if !self.text.edits(key)
            && let KeyCode::Char(character) = key.code
            && matches!(key.modifiers, KeyModifiers::NONE | KeyModifiers::SHIFT)
            && character.is_ascii()
            && !character.is_ascii_control()
        {
            self.text
                .type_char(character, MAX_SOURCE_BYTES)
                .map_err(|_| AssemblyError::SourceLimit)?;
        }
        Ok(())
    }

    pub(super) fn paste(&mut self, data: Result<&str, &'static str>) -> Result<(), &'static str> {
        let text = data?;
        check_paste(text, MAX_SOURCE_BYTES)?;
        if !text.is_ascii() {
            return Err("Paste requires ASCII assembly source");
        }
        self.text.put_text(text, MAX_SOURCE_BYTES)
    }

    pub(super) fn render(
        &self,
        frame: &mut Frame<'_>,
        field: Rect,
        area: Rect,
        history: &History<String>,
    ) {
        if field.width > 0 && field.height > 0 {
            // ASCII source makes a character index a terminal column.
            let width = usize::from(field.width);
            let caret = self.text.caret();
            let first = caret.saturating_sub(width - 1);
            let line: String = self.text.values()[first..]
                .iter()
                .copied()
                .chain(std::iter::repeat('░'))
                .take(width)
                .collect();
            frame.render_widget(
                Paragraph::new(line).style(ACTIVE_SEARCH_FIELD),
                row(field, 0),
            );
            if !self.browsing_history() {
                frame.set_cursor_position((field.x + (caret - first) as u16, field.y));
            }
        }
        if let Some(menu) = &self.history {
            history.render(menu, frame, area, String::clone);
        }
    }
}

impl<S: ByteSource> Ui<S> {
    pub(super) fn assembly_key(&mut self, mut input: Box<AssemblyInput>, key: KeyEvent) {
        let Some(key) = Help::route_key(&mut input.help, key) else {
            self.dialog = Some(Dialog::Assembly(input));
            return;
        };
        let cancel = key.code == KeyCode::Esc || is_control_char(key, 'c');
        let enter = key.code == KeyCode::Enter && key.modifiers.is_empty();
        let inspect = is_control_char(key, 'p');
        let function = modal_keys::action(input.functions(), key).and_then(Result::ok);
        let mut commit = None;
        // The preview and the question already named the bytes.
        let mut confirmed = false;
        if input.error.is_some() {
            if cancel || enter {
                input.error = None;
            }
        } else if !matches!(input.stage, Stage::Input)
            || !input.source.history_key(key, &self.assembly_history)
        {
            match &mut input.stage {
                Stage::Input if cancel => {
                    self.pointed_low_nibble = false;
                    return;
                }
                Stage::Input if matches!(function, Some(Function::Help)) => {
                    input.help = Some(
                        Help::new(HelpTopic::Assembly)
                            .with_function_rows(INPUT_KEYS.iter().filter_map(Binding::help)),
                    );
                }
                Stage::Input if matches!(function, Some(Function::Select)) => {
                    self.assembly_select = !self.assembly_select;
                }
                Stage::Input if enter && !self.assembly_select => {
                    commit = Some(self.editor.preview_assembly_patch(
                        &input.source.text(),
                        0,
                        AssemblySpan::CurrentInstruction,
                        AssemblyPadding::Preserve,
                    ));
                }
                Stage::Input if enter || inspect => {
                    match self.editor.assemble_patch_candidates(&input.source.text()) {
                        Ok(bytes) if self.assembly_select && bytes.len() > 1 => {
                            input.stage = Stage::Choice(Choices { bytes, selected: 0 });
                        }
                        Ok(mut bytes) if inspect => {
                            self.review_assembly(&mut input, 0, bytes.remove(0))
                        }
                        Ok(_) => {
                            commit = Some(self.editor.preview_assembly_patch(
                                &input.source.text(),
                                0,
                                AssemblySpan::CurrentInstruction,
                                AssemblyPadding::Preserve,
                            ))
                        }
                        Err(error) => input.reject(error),
                    }
                }
                Stage::Input => input.input_key(key),
                Stage::Choice(_) if cancel => {
                    input.stage = Stage::Input;
                    input.error = Some("Canceled".into());
                }
                Stage::Choice(choices) if enter => {
                    commit = Some(self.editor.preview_assembly_patch(
                        &input.source.text(),
                        choices.selected,
                        AssemblySpan::CurrentInstruction,
                        AssemblyPadding::Preserve,
                    ));
                }
                Stage::Choice(choices) if inspect => {
                    let candidate = choices.selected;
                    let bytes = choices.bytes[candidate].clone();
                    self.review_assembly(&mut input, candidate, bytes);
                }
                Stage::Choice(choices) if key.modifiers.is_empty() => {
                    choices.navigate(key.code);
                }
                Stage::Review(_) if cancel => input.stage = Stage::Input,
                Stage::Review(review) if enter && review.patch.is_ok() => {
                    let Stage::Review(review) = std::mem::replace(&mut input.stage, Stage::Input)
                    else {
                        unreachable!();
                    };
                    commit = Some(review.patch);
                    confirmed = true;
                }
                Stage::Overwrite(_) if cancel || is_plain_letter(key, 'n') => {
                    input.stage = Stage::Input;
                }
                Stage::Overwrite(_) if is_plain_letter(key, 'y') => {
                    let Stage::Overwrite(patch) = std::mem::replace(&mut input.stage, Stage::Input)
                    else {
                        unreachable!();
                    };
                    commit = Some(Ok(*patch));
                    confirmed = true;
                }
                Stage::Review(review)
                    if matches!(key.modifiers, KeyModifiers::NONE | KeyModifiers::SHIFT) =>
                {
                    let step = self.editor.instruction_alignment(input.mode);
                    let span = review.span;
                    let padding = review.padding;
                    match key.code {
                        KeyCode::Char('w' | 'W') => review.span = span.max(review.bytes.len()),
                        KeyCode::Char('+') => {
                            review.span = span.saturating_add(step).min(MAX_EDIT_BYTES)
                        }
                        KeyCode::Char('-') => {
                            review.span = span.saturating_sub(step).max(input.length)
                        }
                        KeyCode::Char('p' | 'P') => {
                            review.padding = if padding == AssemblyPadding::Nop {
                                AssemblyPadding::Preserve
                            } else {
                                AssemblyPadding::Nop
                            };
                        }
                        KeyCode::Left => review.first_byte = review.first_byte.saturating_sub(1),
                        KeyCode::Right => review.first_byte = (review.first_byte + 1).min(span - 1),
                        _ => {}
                    }
                    if span != review.span || padding != review.padding {
                        review.first_byte = review.first_byte.min(review.span - 1);
                        review.patch = self.editor.preview_assembly_patch(
                            &input.source.text(),
                            review.candidate,
                            AssemblySpan::Explicit(review.span),
                            review.padding,
                        );
                    }
                }
                Stage::Choice(_) | Stage::Review(_) | Stage::Overwrite(_) => {}
            }
        }
        if self.confirm_longer_instruction
            && !confirmed
            && let Some(Ok(patch)) =
                commit.take_if(|patch| patch.as_ref().is_ok_and(|patch| patch.following() > 0))
        {
            input.stage = Stage::Overwrite(Box::new(patch));
        }
        if let Some(patch) = commit {
            match patch.and_then(|patch| {
                self.editor.apply_assembly_patch(&patch)?;
                let next = patch.range().offset.get() + patch.replacement().len() as u64;
                Ok((next, patch.added()))
            }) {
                Ok((next_offset, added)) => {
                    match added {
                        0 => {}
                        1 => self.notice("The file grows by 1 byte"),
                        added => self.notice(format!("The file grows by {added} bytes")),
                    }
                    self.assembly_history.remember(input.source.text());
                    self.clear_hex_entry();
                    if next_offset < self.editor.document().len()
                        && let Ok(next) = AssemblyInput::at(&mut self.editor)
                    {
                        self.dialog = Some(Dialog::Assembly(Box::new(next)));
                    }
                    return;
                }
                Err(error) => input.reject(error),
            }
        }
        self.dialog = Some(Dialog::Assembly(input));
    }

    fn review_assembly(&mut self, input: &mut AssemblyInput, candidate: usize, bytes: Vec<u8>) {
        let patch = self.editor.preview_assembly_patch(
            &input.source.text(),
            candidate,
            AssemblySpan::CurrentInstruction,
            AssemblyPadding::Preserve,
        );
        input.stage = Stage::Review(Box::new(Review {
            candidate,
            span: input.length.max(bytes.len()),
            bytes,
            padding: AssemblyPadding::Preserve,
            patch,
            first_byte: 0,
        }));
    }
}

fn is_plain_letter(key: KeyEvent, letter: char) -> bool {
    matches!(key.code, KeyCode::Char(character) if character.eq_ignore_ascii_case(&letter))
        && matches!(key.modifiers, KeyModifiers::NONE | KeyModifiers::SHIFT)
}

// Both F2 and F7 center the encoding list below the document title.
pub(super) fn assembly_area(area: Rect) -> Rect {
    Rect::new(
        area.x,
        area.y.saturating_add(1),
        area.width,
        area.height.saturating_sub(1),
    )
}

pub(super) fn render_assembly(
    frame: &mut Frame<'_>,
    area: Rect,
    input: &AssemblyInput,
    select: bool,
    history: &History<String>,
) -> Rect {
    let area = assembly_area(area);
    if let Some(error) = &input.error {
        // HIEW's window has 42 columns for its short messages.
        let lines = wrap(error, usize::from(area.width.saturating_sub(6)).max(1));
        let width = |line: &String| Line::from(line.as_str()).width();
        let longest = lines.iter().map(width).max().unwrap_or(0).max(42);
        let content = dialog_surface(
            frame,
            area,
            longest as u16 + 6,
            lines.len() as u16 + 4,
            "",
            ERROR_PANEL,
        );
        for (index, line) in (0..content.height).zip(&lines) {
            let pad = usize::from(content.width).saturating_sub(width(line)) / 2;
            frame.render_widget(
                Paragraph::new(format!("{:pad$}{line}", "")).style(ERROR_PANEL),
                row(content, index),
            );
        }
        return Rect::default();
    }
    match &input.stage {
        Stage::Input => render_input(frame, area, input, select, history),
        Stage::Choice(choices) => render_choices(frame, area, choices),
        Stage::Review(review) => render_review(frame, area, input, review),
        Stage::Overwrite(patch) => {
            let question = match patch.following() {
                1 => "Overwrite the next byte ?".to_owned(),
                count => format!("Overwrite the next {count} bytes ?"),
            };
            return render_question(frame, area, &[&question]);
        }
    }
    Rect::default()
}

fn render_input(
    frame: &mut Frame<'_>,
    area: Rect,
    input: &AssemblyInput,
    select: bool,
    history: &History<String>,
) {
    let label = if select {
        " CommandSelect: On  "
    } else {
        " CommandSelect: Off "
    };
    let content =
        dialog_surface_with_bottom_title(frame, area, 72, 5, Line::from(label).centered(), PANEL);
    input
        .source
        .render(frame, content.inner(Margin::new(1, 0)), area, history);
}

pub(super) fn render_choices(frame: &mut Frame<'_>, area: Rect, choices: &Choices) {
    let content = dialog_surface(
        frame,
        area,
        38,
        choices.bytes.len() as u16 + 4,
        Line::from(" Select command ").centered(),
        HEADER,
    )
    .inner(Margin::new(1, 0));
    let visible = usize::from(content.height);
    let first = choices.selected.saturating_sub(visible.saturating_sub(1));
    for (index, bytes) in choices.bytes.iter().enumerate().skip(first).take(visible) {
        let style = if index == choices.selected {
            FOCUSED_ROW
        } else {
            HEADER.fg(Color::Blue)
        };
        frame.render_widget(
            Paragraph::new(hex(bytes.iter(), "")).style(style),
            row(content, (index - first) as u16),
        );
    }
}

fn render_review(frame: &mut Frame<'_>, area: Rect, input: &AssemblyInput, review: &Review) {
    let content = two_title_dialog(
        frame,
        area,
        72,
        9,
        Line::from(" Patch preview ").centered(),
        Line::from(" 'W' = widen to fit, '+' '-' = span, 'P' = padding ").centered(),
    )
    .content;
    let first = review.first_byte;
    let count = usize::from(content.width.saturating_sub(8) / 3);
    let padding = if review.padding == AssemblyPadding::Nop {
        "NOP"
    } else {
        "preserve"
    };
    let line = format!(
        "{}  {:X}  {} byte(s)  {}",
        input.mode,
        input.address.get(),
        review.span,
        padding
    );
    let mut lines = vec![line];
    match &review.patch {
        Ok(patch) => {
            lines.push(format!("From +{:X}", first));
            lines.push(format!(
                "Before  {}",
                hex(patch.original().iter().skip(first).take(count), " ")
            ));
            let after = patch.result();
            lines.push(format!(
                "After   {}",
                hex(after.iter().skip(first).take(count), " ")
            ));
        }
        Err(error) => {
            lines.push(format!(
                "Code    {}",
                hex(review.bytes.iter().take(count), " ")
            ));
            lines.push(escaped_text(&error.to_string()));
        }
    }
    for (index, line) in lines
        .into_iter()
        .take(usize::from(content.height))
        .enumerate()
    {
        frame.render_widget(
            Paragraph::new(line).style(PANEL),
            row(content, index as u16),
        );
    }
}

fn hex<'a>(bytes: impl Iterator<Item = &'a u8>, separator: &str) -> String {
    bytes
        .map(|byte| format!("{byte:02X}"))
        .collect::<Vec<_>>()
        .join(separator)
}
