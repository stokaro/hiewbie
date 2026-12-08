use hiewbie_core::{ByteSource, Command, IntegerEditor, IntegerTarget, formats::Endian};
use ratatui::Frame;
use ratatui::crossterm::event::{KeyCode, KeyEvent};
use ratatui::layout::Rect;
use ratatui::text::Line;
use ratatui::widgets::Paragraph;

use super::field::{History, TextField};
use super::help::{Help, HelpTopic};
use super::modal_keys::{self, Binding};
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
const VALUE_KEYS: &[Binding<Function>] = &[
    HELP,
    Binding::new(9, "Update", Function::Update)
        .documented("Apply this value to the pending edit (also Enter or Ctrl-S)"),
];
const BITS_KEYS: &[Binding<Function>] = &[
    HELP,
    Binding::new(2, "Not", Function::Toggle).documented("Invert the selected bit"),
    Binding::new(3, "Undo", Function::Restore).documented("Restore the selected bit"),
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
            Draft::Value(TextField::integer(&format!(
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

    pub(super) fn functions(&self) -> &'static [Binding<Function>] {
        if !self.has_caret() {
            &[]
        } else if self.is_bits() {
            BITS_KEYS
        } else {
            VALUE_KEYS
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
                    (_, Some(Function::Toggle)) => *value ^= mask,
                    (_, Some(Function::Restore)) => *value = (*value & !mask) | (*initial & mask),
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

    pub(super) fn render(
        &self,
        frame: &mut Frame<'_>,
        area: Rect,
        histories: &[History<String>; 2],
    ) -> Rect {
        let label = CHOICES
            .iter()
            .find(|(kind, _)| *kind == self.kind)
            .map_or("", |(_, label)| label);
        let surface = super::render::dialog_surface_layout(
            frame,
            area,
            54,
            8,
            Line::from(format!(" {label} ")),
            PANEL,
        );
        let body = surface.content;
        if body.height < 2 || body.width == 0 {
            return surface.close;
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
            Draft::Value(_) => format!("{bits} bits {order}   Hex or decimal with t"),
        };
        frame.render_widget(Paragraph::new(detail).style(PANEL), row(body, 0));
        let field = row(body, 1);
        match &self.draft {
            Draft::Bits { value, .. } => {
                let first = self.cursor.saturating_sub(usize::from(field.width - 1));
                let text = format!("{value:0bits$b}");
                frame.render_widget(
                    Paragraph::new(&text[first..]).style(ACTIVE_SEARCH_FIELD),
                    field,
                );
                frame.set_cursor_position((field.x + (self.cursor - first) as u16, field.y));
            }
            Draft::Value(input) => {
                super::render::render_edit_field(
                    frame,
                    field,
                    &input.text(),
                    input.active_caret(),
                    ACTIVE_SEARCH_FIELD,
                    false,
                );
            }
        }
        if let Some(error) = &self.error
            && body.height > 2
        {
            frame.render_widget(Paragraph::new(error.as_str()).style(PANEL), row(body, 2));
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
    pub(super) fn integer_edit_unavailable(&self) -> Option<&'static str> {
        use hiewbie_core::Error;

        match self.editor.check_integer_edit() {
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
            let topic = if input.is_bits() {
                HelpTopic::BitsEdit
            } else {
                HelpTopic::IntegerValue
            };
            input.help = Some(
                Help::new(topic)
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
            let result = value.and_then(|value| {
                self.dispatch_checked(Command::WriteInteger {
                    target: input.target,
                    value,
                })
            });
            match result {
                Ok(_) => {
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
