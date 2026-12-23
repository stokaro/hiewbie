use hiewbie_core::{ByteSource, Command, IntegerEditor, IntegerTarget};
use ratatui::Frame;
use ratatui::crossterm::event::{KeyCode, KeyEvent};
use ratatui::layout::Rect;
use ratatui::style::Color;
use ratatui::text::Line;
use ratatui::widgets::Paragraph;

use super::field::{History, TextField};
use super::help::{Help, HelpTopic};
use super::modal_keys::{self, Binding};
use super::render::{ACTIVE_SEARCH_FIELD, FOCUSED_ROW, PANEL, dialog_surface, row};
use super::{Dialog, Ui, UiAction, is_control_char};
use crate::settings::cursor::CaretMode;

pub(super) const CHOICES: [(IntegerEditor, &str); 5] = [
    (IntegerEditor::ByteBits, "Byte bits"),
    (IntegerEditor::WordBits, "Word bits"),
    (IntegerEditor::DwordBits, "Dword bits"),
    (IntegerEditor::DwordValue, "Dword value"),
    (IntegerEditor::QwordValue, "Qword value"),
];

enum Draft {
    Bits { initial: u64, value: u64 },
    Value(TextField),
}

pub(super) struct IntegerPanel {
    kind: IntegerEditor,
    target: IntegerTarget,
    draft: Draft,
    cursor: usize,
    error: Option<String>,
    pub help: Option<Help>,
}

#[derive(Clone, Copy)]
pub(super) enum Function {
    Help,
    Toggle,
    Restore,
    Update,
}

const HELP: Binding<Function> = Binding::help_key(Function::Help);
const BITS_KEYS: &[Binding<Function>] = &[
    HELP,
    Binding::new(2, "Not", Function::Toggle).documented("Invert the selected bit and advance"),
    Binding::new(3, "Undo", Function::Restore).documented("Restore the selected bit and advance"),
    Binding::new(9, "Update", Function::Update).documented("Apply the bits to the pending edit"),
];

impl IntegerPanel {
    pub(super) fn new(kind: IntegerEditor, target: IntegerTarget, value: u64) -> Self {
        let draft = if kind.is_bits() {
            Draft::Bits {
                initial: value,
                value,
            }
        } else {
            Draft::Value(TextField::fixed_integer(&format!(
                "{value:0width$X}",
                width = target.width.bytes() * 2
            )))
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

    #[cfg(test)]
    pub(super) fn target(&self) -> IntegerTarget {
        self.target
    }

    /// HIEW 8.63 leaves every slot blank under its value fields.
    pub(super) fn functions(&self) -> &'static [Binding<Function>] {
        if self.has_caret() && self.is_bits() {
            BITS_KEYS
        } else {
            &[]
        }
    }

    fn edit(&mut self, key: KeyEvent, function: Option<Function>) {
        let bits = self.target.width.bits();
        let cursor = &mut self.cursor;
        match &mut self.draft {
            Draft::Bits { initial, value } if key.modifiers.is_empty() => {
                let mask = 1_u64 << (bits - 1 - *cursor);
                match (key.code, function) {
                    (KeyCode::Left, _) => *cursor = cursor.saturating_sub(1),
                    (KeyCode::Right, _) => *cursor = (*cursor + 1).min(bits - 1),
                    (KeyCode::Home, _) => *cursor = 0,
                    (KeyCode::End, _) => *cursor = bits - 1,
                    (_, Some(Function::Toggle)) => {
                        *value ^= mask;
                        *cursor = (*cursor + 1).min(bits - 1);
                    }
                    (_, Some(Function::Restore)) => {
                        *value = (*value & !mask) | (*initial & mask);
                        *cursor = (*cursor + 1).min(bits - 1);
                    }
                    (KeyCode::Backspace, _) if *cursor > 0 => {
                        let previous = mask << 1;
                        *cursor -= 1;
                        *value = (*value & !previous) | (*initial & previous);
                    }
                    (KeyCode::Char(bit @ ('0' | '1')), _) => {
                        *value = (*value & !mask) | if bit == '1' { mask } else { 0 };
                        *cursor = (*cursor + 1).min(bits - 1);
                    }
                    _ => return,
                }
            }
            Draft::Value(field) => {
                if let KeyCode::Char(ch) = key.code
                    && !ch.is_ascii_hexdigit()
                    && !matches!(ch, '-' | '+' | 't' | 'T' | 'x' | 'X')
                    && !is_control_char(key, 'u')
                    && !super::field::toggles_insert(key)
                {
                    return;
                }
                match field.edit(key) {
                    Ok(true) => self.error = None,
                    Ok(false) => {}
                    Err(error) => self.error = Some(error.into()),
                }
                return;
            }
            _ => return,
        }
        self.error = None;
    }

    pub(super) fn caret_mode(&self) -> CaretMode {
        match &self.draft {
            Draft::Value(field) => field.caret_mode(),
            _ => CaretMode::Edit,
        }
    }

    pub(super) fn has_caret(&self) -> bool {
        self.help.is_none()
            && !matches!(&self.draft, Draft::Value(field) if field.browsing_history())
    }

    pub(super) fn paste_limit(&self) -> Option<usize> {
        match &self.draft {
            Draft::Value(field) if self.has_caret() => Some(field.limit()),
            _ => None,
        }
    }

    pub(super) fn paste(&mut self, data: Result<&str, &'static str>) {
        if self.has_caret()
            && let Draft::Value(field) = &mut self.draft
        {
            self.error = field.paste(data).err().map(str::to_owned);
        }
    }

    fn history_index(&self) -> Option<usize> {
        match self.kind {
            IntegerEditor::DwordValue => Some(0),
            IntegerEditor::QwordValue => Some(1),
            _ => None,
        }
    }

    /// HIEW 8.63's untitled one-line panels: the bits in groups of eight
    /// with the value in hex after `▌`, or a shaded field of 11 or 22 cells.
    pub(super) fn render(
        &self,
        frame: &mut Frame<'_>,
        area: Rect,
        histories: &[History<String>; 2],
    ) -> Rect {
        let bits = self.target.width.bits();
        let width = match &self.draft {
            Draft::Bits { .. } => 54,
            Draft::Value(_) if bits == 32 => 19,
            Draft::Value(_) => 30,
        };
        let surface =
            super::render::narrow_dialog_surface(frame, area, width, 5, Line::default(), PANEL);
        let body = surface.content;
        if body.height == 0 || body.width < 3 {
            return surface.close;
        }
        let mut field = row(body, 0);
        match &self.draft {
            Draft::Bits { value, .. } => {
                // All widths share a right edge twelve cells past center.
                let groups = self.target.width.bytes();
                let digits = format!("{value:0bits$b}");
                let mut text = String::with_capacity(bits + groups - 1);
                for i in 0..groups {
                    if i != 0 {
                        text.push(' ');
                    }
                    text.push_str(&digits[i * 8..i * 8 + 8]);
                }
                let end = (body.width / 2 + 12).min(body.width);
                field.width = end.min(text.len() as u16);
                field.x += end - field.width;
                super::render::render_edit_field(
                    frame,
                    field,
                    &text,
                    Some(self.cursor + self.cursor / 8),
                    PANEL,
                    false,
                );
                let hex = format!(" ▌ {value:0digits$X}", digits = groups * 2);
                frame.render_widget(
                    Paragraph::new(hex).style(PANEL),
                    Rect::new(field.right(), field.y, body.right() - field.right(), 1),
                );
            }
            Draft::Value(input) => {
                // One blank cell on each side of the shaded field.
                let field = field.inner(ratatui::layout::Margin::new(1, 0));
                super::render::render_edit_field(
                    frame,
                    field,
                    &input.text(),
                    input.active_caret(),
                    ACTIVE_SEARCH_FIELD,
                    true,
                );
            }
        }
        if let Some(error) = &self.error {
            let notice = row(area, area.height.saturating_sub(2));
            frame.render_widget(ratatui::widgets::Clear, notice);
            frame.render_widget(
                Paragraph::new(error.as_str()).style(super::render::BASE.fg(Color::Yellow)),
                notice,
            );
        }
        if let Draft::Value(input) = &self.draft
            && let Some(index) = self.history_index()
        {
            input.render_history(frame, area, &histories[index]);
            if input.browsing_history() {
                return Rect::default();
            }
        }
        surface.close
    }
}

#[derive(Default)]
pub(super) struct IntegerChoice {
    selected: usize,
    pub(super) help: Option<Help>,
}

impl IntegerChoice {
    pub(super) fn functions(&self) -> &'static [Binding<()>] {
        if self.help.is_none() {
            modal_keys::HELP_KEYS
        } else {
            &[]
        }
    }

    pub(super) fn render(&self, frame: &mut Frame<'_>, area: Rect) {
        let body = dialog_surface(frame, area, 29, 9, " Integer edit ", PANEL);
        for (index, (_, label)) in CHOICES.iter().take(body.height.into()).enumerate() {
            let style = if index == self.selected {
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
}

impl<S: ByteSource> Ui<S> {
    pub(super) fn integer_edit_unavailable(&self, kind: IntegerEditor) -> Option<&'static str> {
        use hiewbie_core::Error;

        match self.editor.check_integer_editor(kind) {
            Ok(()) => None,
            Err(Error::ReadOnly) => Some("the document is open read-only"),
            Err(Error::NotEditing) => Some("begin an edit transaction first"),
            Err(Error::InvalidInteger(reason)) => Some(reason),
            Err(_) => Some("integer editing is unavailable"),
        }
    }

    pub(super) fn integer_key(&mut self, mut input: Box<IntegerPanel>, key: KeyEvent) -> UiAction {
        let Some(key) = Help::route_key(&mut input.help, key) else {
            self.dialog = Some(Dialog::Integer(input));
            return UiAction::Continue;
        };
        let function = modal_keys::action(input.functions(), key).and_then(Result::ok);
        let history_index = input.history_index();
        if let Some(index) = history_index
            && let Draft::Value(field) = &mut input.draft
            && field.history_key(key, &self.integer_value_histories[index])
        {
            // Enter first recalls the argument, leaving the document untouched.
        } else if key.code == KeyCode::Esc || is_control_char(key, 'c') {
            return UiAction::Continue;
        } else if matches!(function, Some(Function::Help)) {
            // Only the bit editor has Help; HIEW's value fields have no keys.
            input.help = Some(
                Help::new(HelpTopic::BitsEdit)
                    .with_function_rows(input.functions().iter().filter_map(Binding::help)),
            );
        } else if matches!(function, Some(Function::Update))
            || (key.modifiers.is_empty() && key.code == KeyCode::Enter)
            || is_control_char(key, 's')
        {
            let value = match &input.draft {
                Draft::Bits { value, .. } => Ok(*value),
                Draft::Value(field) => input.target.width.parse(&field.text()),
            };
            let low = self.hex_caret_on_low_digit();
            let result = value.and_then(|value| {
                self.dispatch_checked(Command::WriteInteger {
                    target: input.target,
                    value,
                })
            });
            match result {
                Ok(_) => {
                    // Only accepting a panel advances the Hex caret. A direct
                    // write-integer command has an independent explicit target.
                    // A no-op overwrite cannot consume a separate insert draft.
                    if !(self.editor.is_inserting() && self.pending_nibble.is_some()) {
                        let end = input
                            .target
                            .offset
                            .get()
                            .saturating_add(input.target.width.bytes() as u64);
                        self.clear_hex_entry();
                        self.dispatch(if end == self.editor.document().len() {
                            Command::GotoHexEof
                        } else {
                            Command::Goto(hiewbie_core::FileOffset::new(end))
                        });
                        self.pointed_low_nibble = low && !self.editor.is_inserting();
                    }
                    if let Draft::Value(field) = &input.draft
                        && let Some(index) = history_index
                    {
                        field.remember(&mut self.integer_value_histories[index]);
                    }
                    return UiAction::Continue;
                }
                Err(error) => input.error = Some(error.to_string()),
            }
        } else {
            input.edit(key, function);
        }
        self.dialog = Some(Dialog::Integer(input));
        UiAction::Continue
    }

    pub(super) fn integer_choice_key(
        &mut self,
        mut choice: IntegerChoice,
        key: KeyEvent,
    ) -> UiAction {
        let Some(key) = Help::route_key(&mut choice.help, key) else {
            self.dialog = Some(Dialog::IntegerChoice(choice));
            return UiAction::Continue;
        };
        if key.code == KeyCode::Esc || is_control_char(key, 'c') {
            return UiAction::Continue;
        }
        if modal_keys::action(choice.functions(), key).is_some() {
            choice.help = Some(Help::new(HelpTopic::IntegerChoice));
        } else if key.modifiers.is_empty() {
            match key.code {
                KeyCode::Up => choice.selected = choice.selected.saturating_sub(1),
                KeyCode::Down => choice.selected = (choice.selected + 1).min(CHOICES.len() - 1),
                KeyCode::Enter => {
                    return self.dispatch(Command::OpenIntegerEdit(CHOICES[choice.selected].0));
                }
                KeyCode::Char(choice @ '1'..='5') => {
                    let index = usize::from(choice as u8 - b'1');
                    return self.dispatch(Command::OpenIntegerEdit(CHOICES[index].0));
                }
                _ => {}
            }
        }
        self.dialog = Some(Dialog::IntegerChoice(choice));
        UiAction::Continue
    }
}
