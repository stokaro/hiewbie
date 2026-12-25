use hiewbie::archive::{Modified, system_time};
use hiewbie::file::FileSource;
use hiewbie_core::ByteSource;
use ratatui::Frame;
use ratatui::crossterm::event::{KeyCode, KeyEvent};
use ratatui::layout::{Margin, Rect};
use ratatui::text::Line;
use ratatui::widgets::Paragraph;

use crate::terminal::key_hints::LicenseReturn;
use crate::terminal::render::{PANEL, dialog_surface_layout};
use crate::terminal::{Ui, escaped_native_name, escaped_text, is_control_char};

pub(in crate::terminal) struct FileInformation {
    /// The dialog that opened this one, unless a command did.
    pub(in crate::terminal) origin: Option<LicenseReturn>,
    lines: Vec<Line<'static>>,
    scroll: u16,
}

impl FileInformation {
    pub(in crate::terminal) fn new(ui: &Ui<FileSource>, origin: Option<LicenseReturn>) -> Self {
        let document = ui.editor.document();
        let source = document.source();
        let access = match (ui.editor.is_read_only(), ui.editor.is_editing()) {
            (true, _) => "Read-only",
            (false, true) => "Editing",
            (false, false) => "View",
        };
        let mut lines = vec![
            Line::raw(escaped_native_name(source.path().as_os_str())),
            Line::raw(format!("Access        {access}")),
            Line::raw(format!("Position      {:X}h", ui.editor.cursor().get())),
        ];
        if source.is_member() {
            lines.push(Line::raw(format!("File size     {} bytes", source.len())));
            let (label, modified) = match source.member_modified() {
                Some(time @ Modified::Clock(_)) => ("Modified     ", system_time(time)),
                Some(time @ Modified::Utc(_)) => ("Modified UTC ", system_time(time)),
                None => ("Modified     ", None),
            };
            let modified =
                modified.map_or_else(|| "Unavailable".into(), super::timestamp::utc_time);
            lines.push(Line::raw(format!("{label} {modified}")));
            lines.push(Line::raw("Archive member, saved only as a new file"));
            return Self {
                origin,
                lines,
                scroll: 0,
            };
        }
        match source.display_metadata() {
            Ok((file, entry)) => {
                let size = file.len();
                lines.push(Line::raw(format!("File size     {size} bytes")));
                let attributes = super::attributes::cells(&entry).iter().collect::<String>();
                lines.push(Line::raw(format!(
                    "{:<14}{attributes}",
                    super::attributes::HEADING
                )));
                let modified =
                    super::timestamp::utc_modified(&file).unwrap_or_else(|| "Unavailable".into());
                lines.push(Line::raw(format!("Modified UTC  {modified}")));
            }
            Err(error) => {
                lines.push(Line::raw("File metadata unavailable"));
                lines.push(Line::raw(escaped_text(&error.to_string())));
            }
        }
        if document.len() != source.len() {
            lines.push(Line::raw(format!("Editor size   {} bytes", document.len())));
        }
        Self {
            origin,
            lines,
            scroll: 0,
        }
    }

    pub(in crate::terminal) fn close_or_scroll(&mut self, key: KeyEvent) -> bool {
        if is_control_char(key, 'c') {
            return true;
        }
        if !key.modifiers.is_empty() {
            return false;
        }
        match key.code {
            KeyCode::Enter | KeyCode::Esc => return true,
            KeyCode::Up => self.scroll = self.scroll.saturating_sub(1),
            KeyCode::Down => {
                self.scroll = (self.scroll + 1).min(self.lines.len().saturating_sub(1) as u16)
            }
            _ => {}
        }
        false
    }

    pub(in crate::terminal) fn render(&self, frame: &mut Frame<'_>, area: Rect) -> Rect {
        let surface = dialog_surface_layout(
            frame,
            area,
            72,
            self.lines.len() as u16 + 4,
            " File information ",
            PANEL,
        );
        let body = surface.content.inner(Margin::new(1, 0));
        let scroll = self
            .scroll
            .min((self.lines.len() as u16).saturating_sub(body.height));
        frame.render_widget(
            Paragraph::new(self.lines.clone())
                .scroll((scroll, 0))
                .style(PANEL),
            body,
        );
        surface.close
    }
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::time::{Duration, UNIX_EPOCH};

    use hiewbie_core::{Command, FileOffset};
    use ratatui::Terminal;
    use ratatui::backend::TestBackend;
    use ratatui::crossterm::event::KeyModifiers;

    use super::*;
    use crate::terminal::{Dialog, UiAction, ui_for_picked_file};

    fn screen(ui: &mut Ui<FileSource>) -> String {
        let mut terminal = Terminal::new(TestBackend::new(80, 25)).unwrap();
        terminal.draw(|frame| ui.render(frame)).unwrap();
        terminal
            .backend()
            .buffer()
            .content
            .iter()
            .map(|cell| cell.symbol())
            .collect()
    }

    /// F1 → I opens the information panel on every terminal.
    fn open_license_fallback(ui: &mut Ui<FileSource>) {
        ui.key(KeyEvent::new(KeyCode::F(1), KeyModifiers::NONE));
        ui.key(KeyEvent::new(KeyCode::Char('i'), KeyModifiers::NONE));
        assert!(matches!(ui.dialog, Some(Dialog::License(_))));
    }

    #[test]
    fn file_information_reports_native_metadata_and_returns_to_license() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("metadata.bin");
        fs::write(&path, b"ABCD").unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            fs::set_permissions(&path, fs::Permissions::from_mode(0o640)).unwrap();
        }
        let time = UNIX_EPOCH + Duration::from_secs(1_776_428_431);
        fs::OpenOptions::new()
            .write(true)
            .open(&path)
            .unwrap()
            .set_modified(time)
            .unwrap();
        let mut ui = ui_for_picked_file(FileSource::open(&path).unwrap(), true);
        ui.dispatch(Command::Goto(FileOffset::new(2)));
        open_license_fallback(&mut ui);
        assert_eq!(
            ui.key(KeyEvent::new(KeyCode::F(2), KeyModifiers::NONE)),
            UiAction::FileInformation
        );
        ui.open_file_information();
        let output = screen(&mut ui);
        assert!(output.contains("File size     4 bytes"));
        assert!(output.contains("Access        Read-only"));
        assert!(output.contains("Position      2h"));
        assert!(output.contains("Modified UTC  2026-04-17 12:20:31"));
        #[cfg(unix)]
        assert!(output.contains("Mode          -rw-r-----"));
        #[cfg(windows)]
        assert!(output.contains("Attr          .a.."));
        // File information returns to Help, which opened the panel.
        ui.key(KeyEvent::new(KeyCode::Esc, KeyModifiers::NONE));
        assert!(matches!(ui.dialog, Some(Dialog::Help(_))));
        ui.key(KeyEvent::new(KeyCode::Esc, KeyModifiers::NONE));
        assert!(ui.dialog.is_none());
        assert_eq!(ui.editor.cursor(), FileOffset::new(2));
        assert_eq!(fs::read(&path).unwrap(), b"ABCD");
        assert_eq!(fs::metadata(&path).unwrap().modified().unwrap(), time);
    }

    #[test]
    fn file_information_never_uses_metadata_from_a_replacement() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("metadata.bin");
        fs::write(&path, b"first").unwrap();
        let mut ui = ui_for_picked_file(FileSource::open(&path).unwrap(), false);
        fs::rename(&path, directory.path().join("retained.bin")).unwrap();
        fs::write(&path, b"a different file").unwrap();
        open_license_fallback(&mut ui);
        ui.open_file_information();
        let output = screen(&mut ui);
        assert!(output.contains("File metadata unavailable"));
        assert!(!output.contains("File size"));
        assert_eq!(ui.editor.document().source().len(), 5);
        assert_eq!(fs::read(&path).unwrap(), b"a different file");
    }
}
