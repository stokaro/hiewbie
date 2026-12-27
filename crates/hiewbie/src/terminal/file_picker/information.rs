//! The File information window of the open file, and of a row in Files.

use hiewbie::archive::{Modified, system_time};
use hiewbie::file::FileSource;
use hiewbie_core::ByteSource;
use ratatui::Frame;
use ratatui::crossterm::event::KeyEvent;
use ratatui::layout::Rect;

use crate::terminal::key_hints::LicenseReturn;
use crate::terminal::symbol_info::SymbolInfo;
use crate::terminal::{Ui, escaped_native_name, escaped_text};

type Rows = Vec<(&'static str, String)>;

pub(in crate::terminal) struct FileInformation {
    /// The dialog that opened this one, unless a command did.
    origin: Option<LicenseReturn>,
    window: SymbolInfo,
}

impl FileInformation {
    /// `summary` says what the file is, unless the user did not wait for it.
    pub(in crate::terminal) fn new(
        ui: &Ui<FileSource>,
        origin: Option<LicenseReturn>,
        summary: Option<Rows>,
    ) -> Self {
        let document = ui.editor.document();
        let source = document.source();
        let access = match (ui.editor.is_read_only(), ui.editor.is_editing()) {
            (true, _) => "Read-only",
            (false, true) => "Editing",
            (false, false) => "View",
        };
        let mut rows = file_rows(source);
        rows.extend([
            ("Access", access.into()),
            ("Position", format!("{:X}h", ui.editor.cursor().get())),
        ]);
        if document.len() != source.len() {
            rows.push(("Editor size", format!("{} bytes", document.len())));
        }
        rows.extend(summary.unwrap_or_default());
        Self {
            origin,
            window: window(rows),
        }
    }

    /// Movement keys scroll a long window. Another key returns to the dialog before it.
    pub(in crate::terminal) fn key(
        mut self: Box<Self>,
        key: KeyEvent,
    ) -> Option<crate::terminal::Dialog> {
        if let Some(window) = self.window.key(key) {
            self.window = window;
            Some(crate::terminal::Dialog::FileInformation(self))
        } else {
            self.origin.and_then(LicenseReturn::restore)
        }
    }

    pub(in crate::terminal) fn render(&self, frame: &mut Frame<'_>, area: Rect) -> Rect {
        self.window.render_closable(frame, area)
    }
}

pub(super) fn window(rows: Rows) -> SymbolInfo {
    SymbolInfo::new(" File information ", rows).with_page_hint()
}

/// What the file system or the archive says about a file.
pub(super) fn file_rows(source: &FileSource) -> Rows {
    let mut rows = vec![("File", escaped_native_name(source.path().as_os_str()))];
    if source.is_member() {
        rows.push(("File size", format!("{} bytes", source.len())));
        let (label, modified) = match source.member_modified() {
            Some(time @ Modified::Clock(_)) => ("Modified", system_time(time)),
            Some(time @ Modified::Utc(_)) => ("Modified UTC", system_time(time)),
            None => ("Modified", None),
        };
        let modified = modified.map_or_else(|| "Unavailable".into(), super::timestamp::utc_time);
        rows.push((label, modified));
        rows.push(("Archive", "Member, saved only as a new file".into()));
        return rows;
    }
    match source.display_metadata() {
        Ok((file, entry)) => {
            rows.push(("File size", format!("{} bytes", file.len())));
            let attributes = super::attributes::cells(&entry).iter().collect();
            rows.push((super::attributes::HEADING, attributes));
            let modified = super::timestamp::utc_modified(&file);
            rows.push((
                "Modified UTC",
                modified.unwrap_or_else(|| "Unavailable".into()),
            ));
        }
        Err(error) => rows.push((
            "Metadata",
            format!("Unavailable. {}", escaped_text(&error.to_string())),
        )),
    }
    rows
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::time::{Duration, UNIX_EPOCH};

    use hiewbie_core::{Command, FileOffset};
    use ratatui::Terminal;
    use ratatui::backend::TestBackend;
    use ratatui::crossterm::event::{KeyCode, KeyModifiers};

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
        ui.open_file_information(None);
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
    fn file_information_reads_pending_bytes_without_writing_or_leaving_edit() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("draft.bin");
        fs::write(&path, b"XPDF-1.4\n").unwrap();
        let mut ui = ui_for_picked_file(FileSource::open(&path).unwrap(), false);
        ui.editor
            .dispatch(Command::SetMode(hiewbie_core::ViewMode::Hex))
            .unwrap();
        ui.editor.dispatch(Command::BeginEdit).unwrap();
        ui.editor.dispatch(Command::WriteByte(b'%')).unwrap();
        let cursor = ui.editor.cursor();
        let rows = crate::terminal::file_summary::rows(
            ui.editor.document_mut(),
            &std::sync::atomic::AtomicBool::new(false),
        );
        ui.open_file_information(Some(rows));
        for (width, height) in [(80, 25), (100, 35)] {
            let mut terminal = Terminal::new(TestBackend::new(width, height)).unwrap();
            terminal.draw(|frame| ui.render(frame)).unwrap();
            let shown: String = terminal
                .backend()
                .buffer()
                .content
                .iter()
                .map(|cell| cell.symbol())
                .collect();
            assert!(shown.contains("PDF document, version 1.4"));
        }
        ui.key(KeyEvent::new(KeyCode::Esc, KeyModifiers::NONE));
        assert!(ui.dialog.is_none());
        assert_eq!(ui.editor.cursor(), cursor);
        assert!(ui.editor.is_editing());
        assert!(ui.editor.document().is_dirty());
        let mut draft = [0; 9];
        assert_eq!(
            ui.editor
                .document_mut()
                .read_at(FileOffset::new(0), &mut draft)
                .unwrap(),
            9
        );
        assert_eq!(&draft, b"%PDF-1.4\n");
        assert_eq!(fs::read(path).unwrap(), b"XPDF-1.4\n");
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
        ui.open_file_information(None);
        let output = screen(&mut ui);
        assert!(output.contains("Metadata  Unavailable. "));
        assert!(!output.contains("File size"));
        assert_eq!(ui.editor.document().source().len(), 5);
        assert_eq!(fs::read(&path).unwrap(), b"a different file");
    }
}
