use hiewbie::file::{DeviceOpenMode, FileSource};
use hiewbie_core::device::{DeviceAccess, DeviceKind};
use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyEventKind};
use ratatui::text::{Line, Span};
use ratatui::{Frame, layout::Position, widgets::Paragraph};

use super::{Action, BODY, HEADER};
use crate::settings::cursor::CaretMode;
use crate::terminal::{
    clipboard, escaped_text,
    field::TextField,
    help::{Help, HelpTopic},
    is_control_char,
    modal_keys::{self, Binding},
    render::dialog_surface_layout,
};

#[derive(Clone, Copy)]
pub(super) enum PromptCommand {
    ShowHelp,
    CheckWrite,
}

const SHOW_HELP: Binding<PromptCommand> = Binding::help_key(PromptCommand::ShowHelp);
const CHECK_WRITE: Binding<PromptCommand> = Binding::new(3, "Write", PromptCommand::CheckWrite)
    .documented("Check write access before review");
const WRITE_UNAVAILABLE: Binding<PromptCommand> =
    CHECK_WRITE.disabled_if(true, "This session is read-only");

pub(super) struct Prompt {
    path: TextField,
    reviewed: Option<FileSource>,
    error: Option<String>,
    pub(super) help: Option<Help>,
}

impl Prompt {
    pub(super) fn new() -> Self {
        Self {
            path: TextField::path(),
            reviewed: None,
            error: None,
            help: None,
        }
    }

    pub(super) fn caret_mode(&self) -> CaretMode {
        self.path.caret_mode()
    }

    pub(super) fn has_caret(&self) -> bool {
        self.help.is_none() && self.reviewed.is_none()
    }

    pub(super) fn functions(&self, read_only: bool) -> &'static [Binding<PromptCommand>] {
        if self.help.is_some() {
            &[]
        } else if self.reviewed.is_some() {
            &[SHOW_HELP]
        } else if read_only {
            &[SHOW_HELP, WRITE_UNAVAILABLE]
        } else {
            &[SHOW_HELP, CHECK_WRITE]
        }
    }

    pub(super) fn paste(&mut self, data: Result<&str, &'static str>) {
        if self.has_caret() {
            self.error = self.path.paste(data).err().map(str::to_owned);
        }
    }

    /// Return the next browser action and whether to retain this prompt.
    pub(super) fn key(
        &mut self,
        key: KeyEvent,
        read_only: bool,
        read_clipboard: impl FnOnce(usize) -> Result<String, &'static str>,
    ) -> (Action, bool) {
        let Some(key) = Help::route_key(&mut self.help, key) else {
            return (Action::Continue, true);
        };
        if key.code == KeyCode::Esc || is_control_char(key, 'c') {
            return (Action::Continue, false);
        }
        let bindings = self.functions(read_only);
        let write = match modal_keys::action(bindings, key) {
            Some(Ok(PromptCommand::ShowHelp)) => {
                let topic = if self.reviewed.is_some() {
                    HelpTopic::DeviceReview
                } else {
                    HelpTopic::DevicePath
                };
                self.help = Some(Help::new(topic).with_bindings(bindings));
                return (Action::Continue, true);
            }
            Some(Ok(PromptCommand::CheckWrite)) => true,
            Some(Err(message)) => {
                self.error = Some(message.into());
                return (Action::Continue, true);
            }
            None => false,
        };
        let enter = key.code == KeyCode::Enter && key.modifiers.is_empty();
        if self.reviewed.is_some() {
            if enter
                && key.kind == KeyEventKind::Press
                && let Some(source) = self.reviewed.take()
            {
                return (Action::UseDevice(source), false);
            }
            if key.code == KeyCode::Backspace && key.modifiers.is_empty() {
                self.reviewed = None;
            }
            return (Action::Continue, true);
        }
        if let Some(result) = clipboard::request(key, Some(self.path.limit()), read_clipboard) {
            self.paste(result.as_deref().map_err(|&error| error));
            return (Action::Continue, true);
        }
        if enter || write {
            if self.path.is_empty() {
                self.error = Some("Enter an explicit native device path".into());
            } else {
                let access = if write {
                    DeviceOpenMode::Write
                } else {
                    DeviceOpenMode::ReadOnly
                };
                match FileSource::open_device(self.path.text(), access) {
                    Ok(source) => {
                        self.reviewed = Some(source);
                        self.error = None;
                    }
                    Err(error) => self.error = Some(escaped_text(&error.to_string())),
                }
            }
        } else {
            match self.path.edit(key) {
                Ok(true) => self.error = None,
                Ok(false) => {}
                Err(error) => self.error = Some(error.into()),
            }
        }
        (Action::Continue, true)
    }

    pub(super) fn render(&self, frame: &mut Frame<'_>, read_only: bool) {
        let surface = dialog_surface_layout(
            frame,
            frame.area(),
            72,
            10,
            Line::raw(" Open Device "),
            HEADER,
        );
        if surface.content.is_empty() {
            return;
        }
        let path = self.path.text();
        let mut lines = vec![Line::raw(format!("Path  {path}"))];
        if let Some(device) = self
            .reviewed
            .as_ref()
            .and_then(FileSource::device_capabilities)
        {
            let kind = match device.kind {
                DeviceKind::Physical => "Physical device",
                DeviceKind::Logical => "Logical device",
            };
            let access = match device.access {
                DeviceAccess::ReadOnly => "read-only",
                DeviceAccess::ExclusiveWrite => "write enabled",
                DeviceAccess::AdvisoryWrite => "write enabled (advisory lock)",
            };
            let physical = device
                .geometry
                .physical_sector()
                .map_or_else(|| "unknown".into(), |size| size.to_string());
            lines.push(Line::raw(format!(
                "{kind}, {access}, {} bytes",
                device.geometry.length()
            )));
            lines.push(Line::raw(format!(
                "Sector  logical {}, physical {physical}, transfer {}",
                device.geometry.logical_sector(),
                device.geometry.transfer_alignment(),
            )));
            lines.push(Line::raw(
                "Enter opens | Backspace changes selection | Esc cancels",
            ));
        } else {
            lines.push(Line::raw(if read_only {
                "Enter checks read access | Esc cancels"
            } else {
                "Enter checks read access | F3 checks write access | Esc cancels"
            }));
        }
        if let Some(error) = &self.error {
            lines.push(Line::raw(error.as_str()));
        }
        frame.render_widget(
            Paragraph::new(lines)
                .wrap(ratatui::widgets::Wrap { trim: false })
                .style(BODY),
            surface.content,
        );
        if self.has_caret()
            && let Some(caret) = self.path.active_caret()
        {
            let prefix: String = path.chars().take(caret).collect();
            let x = 6_usize
                .saturating_add(Span::raw(prefix).width())
                .min(usize::from(surface.content.width.saturating_sub(1)))
                as u16;
            frame.set_cursor_position(Position::new(surface.content.x + x, surface.content.y));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ratatui::crossterm::event::KeyModifiers;

    #[test]
    fn device_review_help_requires_a_separate_enter_to_adopt_the_handle() {
        let file = tempfile::NamedTempFile::new().unwrap();
        std::fs::write(file.path(), b"fixture").unwrap();
        let mut prompt = Prompt::new();
        prompt.paste(Ok("draft-device"));
        let caret = prompt.path.active_caret();
        // Use a file handle as a stand-in for a reviewed device without opening one.
        prompt.reviewed = Some(FileSource::open(file.path()).unwrap());
        let key = |code| KeyEvent::new(code, KeyModifiers::NONE);
        let no_clipboard = |_| panic!("review attempted to read the clipboard");

        prompt.key(key(KeyCode::F(1)), false, no_clipboard);
        assert!(prompt.help.is_some());
        prompt.paste(Ok("different"));
        assert!(matches!(
            prompt.key(key(KeyCode::Enter), false, no_clipboard),
            (Action::Continue, true)
        ));
        assert!(prompt.help.is_none() && prompt.reviewed.is_some());
        assert!(!prompt.has_caret());
        assert!(matches!(
            prompt.key(key(KeyCode::Backspace), false, no_clipboard),
            (Action::Continue, true)
        ));
        assert!(prompt.has_caret());
        assert_eq!(prompt.path.text(), "draft-device");
        assert_eq!(prompt.path.active_caret(), caret);

        prompt.reviewed = Some(FileSource::open(file.path()).unwrap());
        prompt.key(key(KeyCode::F(1)), false, no_clipboard);
        prompt.key(key(KeyCode::Esc), false, no_clipboard);
        let repeat =
            KeyEvent::new_with_kind(KeyCode::Enter, KeyModifiers::NONE, KeyEventKind::Repeat);
        assert!(matches!(
            prompt.key(repeat, false, no_clipboard),
            (Action::Continue, true)
        ));
        assert!(prompt.reviewed.is_some());
        assert!(matches!(
            prompt.key(key(KeyCode::Enter), false, no_clipboard),
            (Action::UseDevice(_), false)
        ));
        assert_eq!(std::fs::read(file.path()).unwrap(), b"fixture");
    }

    #[test]
    fn clipboard_is_bounded_path_data_without_submitting_the_device() {
        let mut prompt = Prompt::new();
        let paste = KeyEvent::new(KeyCode::Char('v'), KeyModifiers::CONTROL);
        let path = r"\\.\PhysicalDrive2";
        let (action, keep_open) = prompt.key(paste, false, |limit| {
            assert_eq!(limit, TextField::path().limit());
            Ok(path.into())
        });
        assert!(matches!(action, Action::Continue));
        assert!(keep_open && prompt.has_caret());
        assert_eq!(prompt.path.text(), path);

        let (action, keep_open) = prompt.key(paste, false, |_| Ok("\rY".into()));
        assert!(matches!(action, Action::Continue));
        assert!(keep_open && prompt.has_caret());
        assert_eq!(prompt.path.text(), path);
        assert!(prompt.error.is_some());
    }
}
