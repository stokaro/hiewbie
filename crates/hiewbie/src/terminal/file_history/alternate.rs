use std::path::{Path, PathBuf};

use ratatui::Frame;
use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use ratatui::layout::{Margin, Rect};
use ratatui::widgets::Paragraph;

use crate::terminal::field::TextField;
use crate::terminal::render::{PANEL, dialog_surface_layout, row};
use crate::terminal::{clipboard, escaped_text, is_control_char};

pub(super) enum Action {
    Continue,
    Cancel,
    Open(PathBuf),
}

pub(super) struct AlternateOpen {
    original: PathBuf,
    field: TextField,
    uses_native_fallback: bool,
    error: Option<String>,
}

impl AlternateOpen {
    pub(super) fn new(original: PathBuf) -> Self {
        let mut field = TextField::path();
        let uses_native_fallback = original
            .to_str()
            .is_none_or(|path| field.paste(Ok(path)).is_err());
        Self {
            original,
            field,
            uses_native_fallback,
            error: None,
        }
    }

    pub(super) fn paste(&mut self, data: Result<&str, &'static str>) {
        self.error = self.field.paste(data).err().map(str::to_owned);
    }

    pub(super) fn reject(&mut self, error: String) {
        self.error = Some(escaped_text(&error));
    }

    fn target(&self) -> Result<PathBuf, &'static str> {
        let text = self.field.text();
        if text.is_empty() {
            return if self.uses_native_fallback {
                Ok(self.original.clone())
            } else {
                Err("Enter a file path")
            };
        }
        let path = PathBuf::from(text);
        if path.is_absolute() {
            return Ok(path);
        }
        Ok(self
            .original
            .parent()
            .unwrap_or_else(|| Path::new(""))
            .join(path))
    }

    pub(super) fn key(&mut self, key: KeyEvent) -> Action {
        if let Some(result) = clipboard::request(key, Some(self.field.limit()), clipboard::read) {
            self.paste(result.as_deref().map_err(|&error| error));
            return Action::Continue;
        }
        if is_control_char(key, 'c')
            || (key.code, key.modifiers) == (KeyCode::Esc, KeyModifiers::NONE)
        {
            return Action::Cancel;
        }
        if (key.code, key.modifiers) == (KeyCode::Enter, KeyModifiers::NONE) {
            match self.target() {
                Ok(path) => return Action::Open(path),
                Err(error) => self.error = Some(error.into()),
            }
        } else {
            match self.field.edit(key) {
                Ok(true) => self.error = None,
                Ok(false) => {}
                Err(error) => self.error = Some(error.into()),
            }
        }
        Action::Continue
    }

    pub(super) fn render(&self, frame: &mut Frame<'_>, area: Rect) -> Rect {
        let surface = dialog_surface_layout(frame, area, 70, 7, " Open path ", PANEL);
        let body = surface.content.inner(Margin::new(1, 0));
        if body.height > 0 {
            self.field.render(frame, row(body, 0), true, false);
        }
        if body.height > 1 {
            let notice = self
                .error
                .as_deref()
                .unwrap_or(if self.uses_native_fallback {
                    "Leave the field empty to open the selected native path"
                } else {
                    "Enter opens  Esc cancels"
                });
            frame.render_widget(Paragraph::new(notice).style(PANEL), row(body, 1));
        }
        surface.close
    }
}

#[cfg(all(test, unix))]
#[test]
fn alternate_open_preserves_a_native_name_that_cannot_fit_a_text_field() {
    use std::ffi::OsString;
    use std::os::unix::ffi::OsStringExt;

    let original = PathBuf::from("/").join(OsString::from_vec(b"native-\xff.bin".to_vec()));
    let mut input = AlternateOpen::new(original.clone());
    assert!(input.uses_native_fallback);
    assert!(input.field.is_empty());
    assert!(
        matches!(input.key(KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE)), Action::Open(path) if path == original)
    );
    input.paste(Ok("safe.bin\n"));
    assert!(input.field.is_empty());
    assert!(input.error.is_some());
}
