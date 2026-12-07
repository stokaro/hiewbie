use hiewbie::file::{DeviceOpenMode, FileSource};
use hiewbie_core::device::{DeviceAccess, DeviceKind};
use ratatui::crossterm::event::{KeyCode, KeyEvent};
use ratatui::text::{Line, Span};
use ratatui::{Frame, layout::Position, widgets::Paragraph};

use super::{Action, BODY, HEADER};
use crate::terminal::{
    clipboard, escaped_text, field::TextField, is_control_char, render::dialog_surface_layout,
};

pub(super) struct Prompt {
    path: TextField,
    reviewed: Option<FileSource>,
    error: Option<String>,
}

impl Prompt {
    pub(super) fn new() -> Self {
        Self {
            path: TextField::path(),
            reviewed: None,
            error: None,
        }
    }

    pub(super) fn has_caret(&self) -> bool {
        self.reviewed.is_none()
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
        if key.code == KeyCode::Esc || is_control_char(key, 'c') {
            return (Action::Continue, false);
        }
        let enter = key.code == KeyCode::Enter && key.modifiers.is_empty();
        if self.reviewed.is_some() {
            if enter && let Some(source) = self.reviewed.take() {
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
        let write = key.code == KeyCode::F(3) && key.modifiers.is_empty();
        if enter || write {
            if self.path.is_empty() {
                self.error = Some("Enter an explicit native device path".into());
            } else if write && read_only {
                self.error = Some("This session is read-only".into());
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
