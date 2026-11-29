use hiewbie_core::{ByteSource, Command, IntegerEditor, IntegerTarget, formats::Endian};
use ratatui::Frame;
use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use ratatui::layout::Rect;
use ratatui::text::Line;
use ratatui::widgets::Paragraph;

use super::help::{Help, HelpTopic};
use super::render::{ACTIVE_SEARCH_FIELD, FOCUSED_ROW, PANEL, dialog_surface, row};
use super::{Dialog, Ui, UiAction, is_control_char};

pub(super) const CHOICES: [(IntegerEditor, &str); 5] = [
    (IntegerEditor::ByteBits, "Byte bits"),
    (IntegerEditor::WordBits, "Word bits"),
    (IntegerEditor::DwordBits, "Dword bits"),
    (IntegerEditor::DwordValue, "Dword value"),
    (IntegerEditor::QwordValue, "Qword value"),
];

enum Draft {
    Bits { initial: u64, value: u64 },
    Value { text: String, replace: bool },
}

pub(super) struct IntegerPanel {
    kind: IntegerEditor,
    target: IntegerTarget,
    draft: Draft,
    cursor: usize,
    error: Option<String>,
    pub help: Option<Help>,
}

impl IntegerPanel {
    pub(super) fn new(kind: IntegerEditor, target: IntegerTarget, value: u64) -> Self {
        let draft = if kind.is_bits() {
            Draft::Bits {
                initial: value,
                value,
            }
        } else {
            Draft::Value {
                text: format!("{value:0width$X}", width = target.width.bytes() * 2),
                replace: true,
            }
        };
        Self {
            kind,
            target,
            draft,
            cursor: 0,
            error: None,
            help: None,
        }
    }

    pub(super) const fn is_bits(&self) -> bool {
        self.kind.is_bits()
    }

    fn edit(&mut self, key: KeyEvent) {
        let bits = self.target.width.bits();
        let cursor = &mut self.cursor;
        match &mut self.draft {
            Draft::Bits { initial, value } if key.modifiers.is_empty() => {
                let mask = 1_u64 << (bits - 1 - *cursor);
                match key.code {
                    KeyCode::Left => *cursor = cursor.saturating_sub(1),
                    KeyCode::Right => *cursor = (*cursor + 1).min(bits - 1),
                    KeyCode::Home => *cursor = 0,
                    KeyCode::End => *cursor = bits - 1,
                    KeyCode::F(2) => *value ^= mask,
                    KeyCode::F(3) => *value = (*value & !mask) | (*initial & mask),
                    KeyCode::Backspace if *cursor > 0 => {
                        let previous = mask << 1;
                        *cursor -= 1;
                        *value = (*value & !previous) | (*initial & previous);
                    }
                    KeyCode::Char(bit @ ('0' | '1')) => {
                        *value = (*value & !mask) | if bit == '1' { mask } else { 0 };
                        *cursor = (*cursor + 1).min(bits - 1);
                    }
                    _ => return,
                }
            }
            Draft::Value { text, replace } => {
                if is_control_char(key, 'u') {
                    text.clear();
                    *cursor = 0;
                } else if key.modifiers.is_empty() {
                    match key.code {
                        KeyCode::Left => *cursor = cursor.saturating_sub(1),
                        KeyCode::Right => *cursor = (*cursor + 1).min(text.len()),
                        KeyCode::Home => *cursor = 0,
                        KeyCode::End => *cursor = text.len(),
                        KeyCode::Backspace | KeyCode::Delete if *replace => text.clear(),
                        KeyCode::Backspace if *cursor > 0 => {
                            *cursor -= 1;
                            text.remove(*cursor);
                        }
                        KeyCode::Delete if *cursor < text.len() => {
                            text.remove(*cursor);
                        }
                        _ => return,
                    }
                } else {
                    return;
                }
                *replace = false;
            }
            _ => return,
        }
        self.error = None;
    }

    fn insert_character(&mut self, key: KeyEvent) -> bool {
        let Draft::Value { text, replace } = &mut self.draft else {
            return false;
        };
        let KeyCode::Char(character) = key.code else {
            return false;
        };
        if !matches!(key.modifiers, KeyModifiers::NONE | KeyModifiers::SHIFT)
            || !(character.is_ascii_graphic() || character == ' ')
        {
            return false;
        }
        if *replace {
            text.clear();
            self.cursor = 0;
            *replace = false;
        }
        if text.len() < 32 {
            text.insert(self.cursor, character);
            self.cursor += 1;
            self.error = None;
        }
        true
    }

    pub(super) fn render(&self, frame: &mut Frame<'_>, area: Rect) {
        let label = CHOICES
            .iter()
            .find(|(kind, _)| *kind == self.kind)
            .map_or("", |(_, label)| label);
        let body = dialog_surface(frame, area, 54, 8, Line::from(format!(" {label} ")), PANEL);
        if body.height < 2 || body.width == 0 {
            return;
        }
        let order = match self.target.order {
            Endian::Little => "LE",
            Endian::Big => "BE",
        };
        let bits = self.target.width.bits();
        let detail = match &self.draft {
            Draft::Bits { value, .. } => {
                format!(
                    "{bits} bits {order}   {:0digits$X}h   Bit {}",
                    value,
                    bits - 1 - self.cursor,
                    digits = self.target.width.bytes() * 2
                )
            }
            Draft::Value { .. } => format!("{bits} bits {order}   Hex or decimal with t"),
        };
        frame.render_widget(Paragraph::new(detail).style(PANEL), row(body, 0));
        let field = row(body, 1);
        let first = self.cursor.saturating_sub(usize::from(field.width - 1));
        let text = match &self.draft {
            Draft::Bits { value, .. } => format!("{value:0bits$b}"),
            Draft::Value { text, .. } => text.clone(),
        };
        frame.render_widget(
            Paragraph::new(&text[first..]).style(ACTIVE_SEARCH_FIELD),
            field,
        );
        frame.set_cursor_position((field.x + (self.cursor - first) as u16, field.y));
        if let Some(error) = &self.error
            && body.height > 2
        {
            frame.render_widget(Paragraph::new(error.as_str()).style(PANEL), row(body, 2));
        }
    }
}

pub(super) fn render_choices(frame: &mut Frame<'_>, area: Rect, selected: usize) {
    let body = dialog_surface(frame, area, 29, 9, " Integer edit ", PANEL);
    for (index, (_, label)) in CHOICES.iter().take(body.height.into()).enumerate() {
        let style = if index == selected {
            FOCUSED_ROW
        } else {
            PANEL
        };
        frame.render_widget(
            Paragraph::new(format!(" {} {label}", index + 1)).style(style),
            row(body, index as u16),
        );
    }
}

impl<S: ByteSource> Ui<S> {
    pub(super) fn integer_key(&mut self, mut input: Box<IntegerPanel>, key: KeyEvent) -> UiAction {
        if let Some(help) = &mut input.help {
            if help.closes(key) {
                input.help = None;
            }
        } else if key.code == KeyCode::Esc || is_control_char(key, 'c') {
            return UiAction::Continue;
        } else if (key.code, key.modifiers) == (KeyCode::F(1), KeyModifiers::NONE) {
            input.help = Some(Help::new(if input.is_bits() {
                HelpTopic::BitsEdit
            } else {
                HelpTopic::IntegerValue
            }));
        } else if (key.modifiers.is_empty() && matches!(key.code, KeyCode::Enter | KeyCode::F(9)))
            || is_control_char(key, 's')
        {
            let version = self.editor.document().generation();
            let value = match &input.draft {
                Draft::Bits { value, .. } => Ok(*value),
                Draft::Value { text, .. } => input.target.width.parse(text),
            };
            let result = value.and_then(|value| {
                self.editor.dispatch(Command::WriteInteger {
                    target: input.target,
                    value,
                })
            });
            match result {
                Ok(_) => {
                    if self.editor.document().generation() != version {
                        self.pending_nibble = None;
                        self.hint("Integer edit applied; F9 saves; Esc discards");
                    }
                    return UiAction::Continue;
                }
                Err(error) => input.error = Some(error.to_string()),
            }
        } else if !input.insert_character(key) {
            input.edit(key);
        }
        self.dialog = Some(Dialog::Integer(input));
        UiAction::Continue
    }

    pub(super) fn integer_choice_key(&mut self, mut selected: usize, key: KeyEvent) -> UiAction {
        if key.code == KeyCode::Esc || is_control_char(key, 'c') {
            return UiAction::Continue;
        }
        if key.modifiers.is_empty() {
            match key.code {
                KeyCode::Up => selected = selected.saturating_sub(1),
                KeyCode::Down => selected = (selected + 1).min(CHOICES.len() - 1),
                KeyCode::Enter => {
                    return self.dispatch(Command::OpenIntegerEdit(CHOICES[selected].0));
                }
                KeyCode::Char(choice @ '1'..='5') => {
                    let index = usize::from(choice as u8 - b'1');
                    return self.dispatch(Command::OpenIntegerEdit(CHOICES[index].0));
                }
                _ => {}
            }
        }
        self.dialog = Some(Dialog::IntegerChoice(selected));
        UiAction::Continue
    }
}
