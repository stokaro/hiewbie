use std::time::Instant;

use hiewbie_core::{ByteSource, Command, DisplayBase, DisplayBaseRequest, Error};
use ratatui::Frame;
use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyModifiers, MouseEvent};
use ratatui::layout::{Margin, Rect};
use ratatui::style::Color;
use ratatui::widgets::Paragraph;

use super::field::{Field, check_paste, normalize_numeric_paste};
use super::help::{Help, HelpTopic};
use super::modal_keys::{self, Bar, Binding};
use super::mouse::{ListGesture, ListPointer};
use super::render::{FOCUSED_ROW, HEADER, base_surface, render_edit_field};
use super::{Dialog, PROMPT_LIMIT, Ui, UiAction, escaped_text, is_control_char};
use crate::settings::cursor::CaretMode;
use hiewbie_core::listing::{display_address, wide_display_address};

const PRESET_COUNT: usize = 8;
/// HIEW 8.63 puts a Calculator result into this field with eight digits.
const RESULT_DIGITS: usize = 8;

#[derive(Clone, Copy)]
enum BaseCommand {
    Help,
    Anchor,
}

const HELP: Binding<BaseCommand> = Binding::help_key(BaseCommand::Help);
const THIS: Binding<BaseCommand> = Binding::new(5, "This", BaseCommand::Anchor)
    .documented("Display the current byte at address zero");
const CONTROL_THIS: Binding<BaseCommand> = THIS.modified(KeyModifiers::CONTROL);

#[derive(Default)]
pub(super) struct BasePresets {
    saved: [DisplayBase; PRESET_COUNT],
    next: usize,
}

impl BasePresets {
    pub(super) fn open(&self) -> BaseDialog {
        BaseDialog {
            selected: self.next,
            draft: None,
            error: None,
            help: None,
            pointer: ListPointer::default(),
        }
    }
}

pub(super) struct BaseDialog {
    selected: usize,
    draft: Option<Field<char>>,
    error: Option<String>,
    pub(super) help: Option<Help>,
    pub(super) pointer: ListPointer,
}

impl BaseDialog {
    pub(super) fn caret_mode(&self) -> CaretMode {
        self.draft
            .as_ref()
            .map_or(CaretMode::Overwrite, Field::caret_mode)
    }

    pub(super) fn has_caret(&self) -> bool {
        self.help.is_none() && self.draft.is_some()
    }

    /// `last` is the last Calculator result, the value of `$`.
    pub(super) fn paste(&mut self, data: Result<&str, &'static str>, last: u64) {
        if self.help.is_some() {
            return;
        }
        let result = data.and_then(|text| {
            check_paste(text, PROMPT_LIMIT + 2)?;
            if !text.is_ascii() {
                return Err("Paste requires ASCII address input");
            }
            let normalized = normalize_numeric_paste(text);
            check_paste(&normalized, PROMPT_LIMIT)?;
            if !normalized.is_empty() {
                self.draft.get_or_insert_with(Field::default).put_address(
                    &normalized,
                    PROMPT_LIMIT,
                    last,
                    RESULT_DIGITS,
                )?;
            }
            Ok(())
        });
        self.error = result.err().map(str::to_owned);
    }

    fn bindings(&self) -> &'static [Binding<BaseCommand>] {
        if self.draft.is_some() {
            &[HELP, CONTROL_THIS]
        } else {
            &[HELP, THIS, CONTROL_THIS]
        }
    }

    pub(super) fn render_functions(
        &self,
        frame: &mut Frame<'_>,
        area: Rect,
        modifiers: KeyModifiers,
    ) {
        if let Some(error) = &self.error {
            frame.render_widget(Paragraph::new(error.as_str()).style(HEADER), area);
        } else {
            modal_keys::render_layer(frame, area, self.bindings(), Bar::Compact, modifiers);
        }
    }

    pub(super) fn render(
        &mut self,
        frame: &mut Frame<'_>,
        area: Rect,
        presets: &BasePresets,
        wide_address: bool,
    ) {
        let wide = wide_address
            || presets
                .saved
                .iter()
                .any(|base| wide_display_address(base.delta()));
        let surface = base_surface(frame, area, if wide { 27 } else { 18 });
        let body = surface.content.inner(Margin::new(1, 0));
        let visible = usize::from(body.height).min(PRESET_COUNT);
        let first = (self.selected + 1).saturating_sub(visible);
        self.pointer.frame(body, first, PRESET_COUNT, surface.close);
        let inactive = HEADER.fg(Color::Blue);
        for (row, preset) in presets.saved.iter().enumerate().skip(first).take(visible) {
            let field = Rect::new(body.x, body.y + (row - first) as u16, body.width, 1);
            if field.is_empty() {
                continue;
            }
            if row == self.selected
                && let Some(draft) = &self.draft
            {
                let width = usize::from(field.width);
                let caret = self.has_caret().then(|| draft.caret());
                // A full field keeps its first character: the caret stands on
                // the blank cell before the frame, as in HIEW 8.63.
                let after = caret == Some(width) && draft.values().len() == width;
                let shown = caret.filter(|_| !after);
                render_edit_field(frame, field, &draft.text(), shown, FOCUSED_ROW, true);
                if after {
                    frame.set_cursor_position((field.right(), field.y));
                }
            } else {
                let style = if row == self.selected {
                    FOCUSED_ROW
                } else {
                    inactive
                };
                frame.render_widget(
                    Paragraph::new(display_address(preset.delta(), '+', wide)).style(style),
                    field,
                );
            }
        }
    }
}

impl<S: ByteSource> Ui<S> {
    pub(super) fn base_mouse(&mut self, event: MouseEvent, now: Instant) -> Option<UiAction> {
        let Some(Dialog::Base(dialog)) = &mut self.dialog else {
            return None;
        };
        let code = match dialog.pointer.gesture(event, now)? {
            ListGesture::Close => KeyCode::Esc,
            _ if dialog.draft.is_some() => return None,
            ListGesture::Select(row) => {
                dialog.selected = row;
                return Some(UiAction::Continue);
            }
            ListGesture::Activate(row) => {
                dialog.selected = row;
                KeyCode::Enter
            }
            ListGesture::Scroll(true) => KeyCode::Down,
            ListGesture::Scroll(false) => KeyCode::Up,
        };
        Some(self.key(KeyEvent::new(code, KeyModifiers::NONE)))
    }

    pub(super) fn base_key(&mut self, mut dialog: BaseDialog, key: KeyEvent) -> UiAction {
        let Some(key) = Help::route_key(&mut dialog.help, key) else {
            self.dialog = Some(Dialog::Base(dialog));
            return UiAction::Continue;
        };
        let bindings = dialog.bindings();
        let command = modal_keys::action(bindings, key).and_then(Result::ok);
        if key.code == KeyCode::Esc || is_control_char(key, 'c') {
            if dialog.draft.take().is_none() {
                return UiAction::Continue;
            }
            dialog.error = None;
        } else if matches!(command, Some(BaseCommand::Help)) {
            dialog.help = Some(Help::new(HelpTopic::DisplayBase).with_bindings(bindings));
        } else if matches!(command, Some(BaseCommand::Anchor)) || is_control_char(key, 'x') {
            return self.apply_base(dialog, Ok(DisplayBaseRequest::CurrentAt(0)), true);
        } else if (key.code, key.modifiers) == (KeyCode::Enter, KeyModifiers::NONE) {
            let request = match &dialog.draft {
                Some(draft) => DisplayBaseRequest::parse(&draft.text()),
                None => Ok(self.base_presets.saved[dialog.selected].absolute_request()),
            };
            let edited = dialog.draft.is_some();
            return self.apply_base(dialog, request, edited);
        } else if let (KeyCode::Char(character), KeyModifiers::NONE | KeyModifiers::SHIFT) =
            (key.code, key.modifiers)
            && !character.is_control()
            && character.is_ascii()
        {
            dialog.error = dialog
                .draft
                .get_or_insert_with(Field::default)
                .put_address(
                    character.encode_utf8(&mut [0; 4]),
                    PROMPT_LIMIT,
                    self.calculator.last_result(),
                    RESULT_DIGITS,
                )
                .err()
                .map(str::to_owned);
        } else if let Some(draft) = &mut dialog.draft {
            if draft.edits(key) {
                dialog.error = None;
            }
        } else if key.modifiers.is_empty() {
            dialog.selected = match key.code {
                KeyCode::Up => dialog.selected.saturating_sub(1),
                KeyCode::Down => (dialog.selected + 1).min(PRESET_COUNT - 1),
                KeyCode::Home => 0,
                KeyCode::End => PRESET_COUNT - 1,
                _ => dialog.selected,
            };
        }
        self.dialog = Some(Dialog::Base(dialog));
        UiAction::Continue
    }

    fn apply_base(
        &mut self,
        mut dialog: BaseDialog,
        request: Result<DisplayBaseRequest, Error>,
        store: bool,
    ) -> UiAction {
        match request.and_then(|value| self.dispatch_checked(Command::SetDisplayBase(value))) {
            Ok(action) => {
                self.base_presets.next = dialog.selected;
                if store {
                    self.base_presets.saved[dialog.selected] = self.editor.display_base();
                    self.base_presets.next = (dialog.selected + 1) % PRESET_COUNT;
                }
                action
            }
            Err(error) => {
                let message = match error {
                    Error::InvalidGoto(reason) | Error::GotoOutside(reason) => reason.to_owned(),
                    error => error.to_string(),
                };
                dialog.error = Some(escaped_text(&message));
                self.dialog = Some(Dialog::Base(dialog));
                UiAction::Continue
            }
        }
    }
}
