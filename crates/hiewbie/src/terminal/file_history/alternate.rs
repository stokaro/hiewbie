use std::path::{Path, PathBuf};

use ratatui::Frame;
use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use ratatui::layout::{Margin, Rect};
use ratatui::text::Line;

use crate::settings::cursor::CaretMode;
use crate::terminal::field::TextField;
use crate::terminal::render::file_prompt_surface;
use crate::terminal::{clipboard, escaped_native_name, is_control_char};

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
        let prefill = original
            .to_str()
            .and_then(|path| TextField::prefilled_path(path).ok());
        Self {
            original,
            uses_native_fallback: prefill.is_none(),
            field: prefill.unwrap_or_else(TextField::path),
            error: None,
        }
    }

    pub(super) fn caret_mode(&self) -> CaretMode {
        self.field.caret_mode()
    }

    pub(super) fn paste(&mut self, data: Result<&str, &'static str>) {
        self.error = self.field.paste(data).err().map(str::to_owned);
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
        let footer = if let Some(error) = &self.error {
            error.clone()
        } else if self.uses_native_fallback && self.field.is_empty() {
            "Enter opens the selected native path".into()
        } else {
            self.original
                .parent()
                .map_or_else(String::new, |path| escaped_native_name(path.as_os_str()))
        };
        let surface = file_prompt_surface(frame, area, 70, Line::raw(footer).centered());
        let body = surface.content.inner(Margin::new(1, 0));
        if !body.is_empty() {
            self.field.render(frame, body, true, true);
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

#[cfg(test)]
#[test]
fn alternate_path_matches_the_short_history_field() {
    use ratatui::Terminal;
    use ratatui::backend::TestBackend;
    use ratatui::style::Color;

    let input = AlternateOpen::new(PathBuf::from("fixture").join("one.bin"));
    let mut terminal = Terminal::new(TestBackend::new(80, 25)).unwrap();
    terminal
        .draw(|frame| {
            input.render(frame, frame.area());
        })
        .unwrap();
    let buffer = terminal.backend().buffer();
    assert_eq!(buffer[(72, 10)].symbol(), "[");
    assert_eq!(buffer[(7, 11)].symbol(), "╔");
    assert_eq!(buffer[(72, 13)].symbol(), "╝");
    assert_eq!(buffer[(9, 12)].symbol(), "f");
    assert_eq!(buffer[(9, 12)].fg, Color::White);
    assert_eq!(buffer[(9, 12)].bg, Color::Cyan);
    assert_eq!(buffer[(25, 12)].symbol(), "░");
    let footer: String = (8..72).map(|x| buffer[(x, 13)].symbol()).collect();
    assert!(footer.contains("fixture"));
}
