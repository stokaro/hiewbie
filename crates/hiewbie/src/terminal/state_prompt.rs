//! Ctrl+F10 asks for the state file name, as HIEW 8.63 does.

use std::path::{Path, PathBuf};

use ratatui::Frame;
use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use ratatui::layout::{Margin, Rect};
use ratatui::text::Line;

use super::field::TextField;
use super::modal_keys::{self, Binding};
use super::render::titled_file_prompt_surface;
use super::{escaped_native_name, is_control_char};
use crate::settings::cursor::CaretMode;

/// HIEW proposes `hiew.sav`. Hiewbie writes its own JSON state, so it proposes
/// another name instead of replacing a HIEW state file in the same folder.
pub(super) const DEFAULT_STATE_FILE: &str = "hiewbie.sav";

/// HIEW 8.63 lists the folder on F9 and offers no other key.
const KEYS: &[Binding<()>] =
    &[Binding::new(9, "Files", ()).documented("Choose the state file in a file list")];

pub(super) enum Action {
    Continue,
    Cancel,
    Save(PathBuf),
    Browse,
}

pub(super) struct StatePrompt {
    field: TextField,
    folder: Option<PathBuf>,
    error: Option<String>,
    /// HIEW draws the footer only after the first key.
    keys_shown: bool,
    browsing: bool,
}

impl StatePrompt {
    /// Prefills the last saved name, the configured state file or the default
    /// name. The first typed character replaces the prefill.
    pub(super) fn new(previous: Option<&str>, folder: Option<PathBuf>) -> Self {
        let field = previous
            .and_then(|name| TextField::prefilled_path(name).ok())
            .or_else(|| TextField::prefilled_path(DEFAULT_STATE_FILE).ok())
            .unwrap_or_else(TextField::path);
        Self {
            field,
            folder,
            error: None,
            keys_shown: false,
            browsing: false,
        }
    }

    pub(super) fn functions(&self) -> &'static [Binding<()>] {
        if self.keys_shown && !self.browsing {
            KEYS
        } else {
            &[]
        }
    }

    /// Puts the path chosen in the file list into the field, as HIEW does.
    pub(super) fn finish_browsing(&mut self, chosen: Option<&Path>) {
        self.browsing = false;
        let Some(path) = chosen else { return };
        match path
            .to_str()
            .ok_or("The selected path cannot be represented in the name field")
            .and_then(TextField::prefilled_path)
        {
            Ok(field) => {
                self.field = field;
                self.error = None;
            }
            Err(error) => self.error = Some(error.into()),
        }
    }

    pub(super) fn with_error(name: &str, folder: Option<PathBuf>, error: String) -> Self {
        let mut prompt = Self::new(Some(name), folder);
        prompt.error = Some(error);
        prompt
    }

    pub(super) fn name(&self) -> String {
        self.field.text()
    }

    pub(super) fn paste(&mut self, data: Result<&str, &'static str>) {
        self.error = self.field.paste(data).err().map(str::to_owned);
    }

    pub(super) fn caret_mode(&self) -> CaretMode {
        self.field.caret_mode()
    }

    pub(super) fn has_caret(&self) -> bool {
        self.field.active_caret().is_some()
    }

    pub(super) fn paste_limit(&self) -> Option<usize> {
        self.has_caret().then(|| self.field.limit())
    }

    fn target(&self) -> Result<PathBuf, String> {
        let text = self.field.text();
        if text.is_empty() {
            return Err("Enter a state file name".into());
        }
        let path = PathBuf::from(text);
        if path.is_absolute() {
            return Ok(path);
        }
        // A relative name is resolved in the folder shown under the field.
        self.folder
            .as_deref()
            .map(|folder| folder.join(&path))
            .ok_or_else(|| "The current folder is unavailable; enter a full path".into())
    }

    pub(super) fn key(&mut self, key: KeyEvent) -> Action {
        if is_control_char(key, 'c')
            || (key.code, key.modifiers) == (KeyCode::Esc, KeyModifiers::NONE)
        {
            return Action::Cancel;
        }
        self.keys_shown = true;
        if matches!(modal_keys::action(KEYS, key), Some(Ok(()))) {
            self.browsing = true;
            return Action::Browse;
        }
        if (key.code, key.modifiers) == (KeyCode::Enter, KeyModifiers::NONE) {
            match self.target() {
                Ok(path) => return Action::Save(path),
                Err(error) => self.error = Some(error),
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
        let footer = self.error.clone().unwrap_or_else(|| {
            self.folder
                .as_deref()
                .map_or_else(String::new, |folder: &Path| {
                    escaped_native_name(folder.as_os_str())
                })
        });
        let surface = titled_file_prompt_surface(
            frame,
            area,
            70,
            Line::raw(" Save state file name ").centered(),
            Line::raw(footer).centered(),
        );
        let body = surface.content.inner(Margin::new(1, 0));
        if !body.is_empty() {
            self.field.render(frame, body, true, true);
        }
        surface.close
    }
}
