//! HIEW 8.63's one-line file name window. Ctrl+F10 asks for the state file
//! with it, and Ctrl+A for the file that a decoder needs.

use std::path::{Path, PathBuf};

use ratatui::Frame;
use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use ratatui::layout::{Margin, Rect};
use ratatui::text::Line;

use hiewbie_core::instructions::ContributedName;

use super::analysis::AnalysisDialog;
use super::field::TextField;
use super::modal_keys::{self, Binding};
use super::render::{render_compact_alert, titled_file_prompt_surface};
use super::symbol_info::wrap;
use super::{escaped_native_name, escaped_text, is_control_char};
use crate::settings::cursor::CaretMode;

/// HIEW proposes `hiew.sav`. Hiewbie writes its own JSON state, so it proposes
/// another name instead of replacing a HIEW state file in the same folder.
pub(super) const DEFAULT_STATE_FILE: &str = "hiewbie.sav";

/// The widest line of a reason.
const ALERT_WIDTH: usize = 60;

/// HIEW 8.63 lists the folder on F9 and offers no other key.
const KEYS: &[Binding<()>] =
    &[Binding::new(9, "Files", ()).documented("Choose the file in a file list")];

pub(super) enum Action {
    Continue,
    Cancel,
    Accept(PathBuf),
    Browse,
}

/// What the file is for.
pub(super) enum Purpose {
    State,
    /// The file that `decoder` decodes with. The window opened over the
    /// decoder chooser.
    Decoder {
        decoder: ContributedName,
        /// What the plugin calls the file.
        label: String,
        origin: Box<AnalysisDialog>,
    },
    /// The other file of a comparison.
    Compare,
}

pub(super) struct FilePrompt {
    pub(super) purpose: Purpose,
    field: TextField,
    folder: Option<PathBuf>,
    error: Option<String>,
    /// HIEW draws the footer only after the first key.
    keys_shown: bool,
    browsing: bool,
    /// Why the file is refused. Any key closes the window with it.
    alert: Option<String>,
}

impl FilePrompt {
    /// Prefills the last saved name, the configured state file or the default
    /// name. The first typed character replaces the prefill.
    pub(super) fn new(previous: Option<&str>, folder: Option<PathBuf>) -> Self {
        let field = previous
            .and_then(|name| TextField::prefilled_path(name).ok())
            .or_else(|| TextField::prefilled_path(DEFAULT_STATE_FILE).ok())
            .unwrap_or_else(TextField::path);
        Self {
            purpose: Purpose::State,
            field,
            folder,
            error: None,
            keys_shown: false,
            browsing: false,
            alert: None,
        }
    }

    /// Asks for the file of a decoder and proposes the one entered last.
    pub(super) fn for_decoder(
        purpose: Purpose,
        previous: Option<&str>,
        folder: Option<PathBuf>,
    ) -> Self {
        let field = previous
            .and_then(|name| TextField::prefilled_path(name).ok())
            .unwrap_or_else(TextField::path);
        Self {
            purpose,
            field,
            keys_shown: true,
            ..Self::new(None, folder)
        }
    }

    /// Asks for the file to compare with the open one.
    pub(super) fn for_compare(previous: Option<&str>, folder: Option<PathBuf>) -> Self {
        Self::for_decoder(Purpose::Compare, previous, folder)
    }

    /// The file is not what the window asks for.
    pub(super) fn refuse(&mut self, reason: &str) {
        self.alert = Some(wrap(&escaped_text(reason), ALERT_WIDTH).join("\n"));
        self.field.keep_prefill();
    }

    pub(super) fn functions(&self) -> &'static [Binding<()>] {
        if self.keys_shown && !self.browsing && self.alert.is_none() {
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
        self.alert.is_none() && self.field.active_caret().is_some()
    }

    pub(super) fn paste_limit(&self) -> Option<usize> {
        self.has_caret().then(|| self.field.limit())
    }

    fn target(&self) -> Result<PathBuf, String> {
        let text = self.field.text();
        if text.is_empty() {
            return Err("Enter a file name".into());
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
        if self.alert.take().is_some() {
            return Action::Continue;
        }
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
                Ok(path) => return Action::Accept(path),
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
        let title = match &self.purpose {
            Purpose::State => " Save state file name ".to_owned(),
            Purpose::Decoder { label, .. } => format!(" {} ", escaped_text(label)),
            Purpose::Compare => " Compare with the file ".to_owned(),
        };
        let surface = titled_file_prompt_surface(
            frame,
            area,
            70,
            Line::raw(title).centered(),
            Line::raw(footer).centered(),
        );
        let body = surface.content.inner(Margin::new(1, 0));
        if !body.is_empty() {
            self.field.render(frame, body, true, true);
        }
        if let Some(alert) = &self.alert {
            render_compact_alert(frame, area, alert);
        }
        surface.close
    }
}
