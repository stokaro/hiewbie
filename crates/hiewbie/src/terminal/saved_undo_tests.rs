//! F3 on saved edits, through the same file visits as the native loop.

use super::*;
use crate::terminal::file_history::Records;
use hiewbie::file::{SaveCommit, save_document};
use std::fs;

const RECORDS: Records = Records {
    drafts: false,
    originals: true,
};

fn visit(path: &Path, read_only: bool, records: Records) -> Ui<FileSource> {
    let mut app = ui_for_picked_file(FileSource::open(path).unwrap(), read_only);
    let mut files = FileSession::new(
        &app,
        Some(path),
        Vec::new(),
        read_only,
        FileStartup::default(),
    );
    files
        .configure_spill(
            &mut app,
            path.with_file_name("spill"),
            Default::default(),
            records,
        )
        .unwrap();
    app.dispatch(Command::SetMode(ViewMode::Hex));
    app
}

fn press(app: &mut Ui<FileSource>, keys: &str) {
    for digit in keys.chars() {
        key(app, KeyCode::Char(digit));
    }
}

/// F9 as the session does it.
fn save(app: &mut Ui<FileSource>) {
    app.record_originals();
    let saved = save_document(app.editor.document_mut()).unwrap();
    app.finish_save(Ok(SaveCommit::Replacement(saved)));
}

fn records(path: &Path) -> usize {
    fs::read_dir(path.with_file_name("undo")).map_or(0, Iterator::count)
}

#[test]
fn f3_takes_back_the_edits_of_an_earlier_visit() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("file.bin");
    fs::write(&path, b"ABCD").unwrap();
    let mut app = visit(&path, false, RECORDS);
    key(&mut app, KeyCode::F(3));
    press(&mut app, "5859");
    save(&mut app);
    assert_eq!(app.message, "Saved; edit transaction completed");
    assert_eq!(fs::read(&path).unwrap(), b"XYCD");
    assert_eq!(records(&path), 1);

    let mut app = visit(&path, false, RECORDS);
    key(&mut app, KeyCode::F(3));
    assert!(!app.editor.document().is_dirty());
    key(&mut app, KeyCode::F(3));
    key(&mut app, KeyCode::F(3));
    assert!(screen(&mut app, 80, 25).contains("41 42 43 44"));
    assert!(app.editor.document().is_dirty());
    // The two bytes behind them were never saved with another value.
    key(&mut app, KeyCode::F(3));
    assert!(screen(&mut app, 80, 25).contains("41 42 43 44"));
    save(&mut app);
    assert_eq!(fs::read(&path).unwrap(), b"ABCD");
    // This save was an edit too, so F3 leads to `XY` again.
    assert_eq!(records(&path), 1);
    let mut app = visit(&path, false, RECORDS);
    key(&mut app, KeyCode::F(3));
    key(&mut app, KeyCode::F(3));
    assert!(screen(&mut app, 80, 25).contains("58 42 43 44"));
}

/// F1, `/` and the name of the command.
fn command(app: &mut Ui<FileSource>, name: &str) {
    key(app, KeyCode::F(1));
    key(app, KeyCode::Char('/'));
    type_text(app, name);
    key(app, KeyCode::Enter);
}

#[test]
fn the_first_value_and_the_end_of_the_history_are_commands() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("file.bin");
    fs::write(&path, [0x74, 0x10]).unwrap();
    let mut app = visit(&path, false, RECORDS);
    screen(&mut app, 80, 25);
    for value in ["75", "EB"] {
        key(&mut app, KeyCode::Home);
        key(&mut app, KeyCode::F(3));
        press(&mut app, value);
        save(&mut app);
    }
    key(&mut app, KeyCode::Home);
    key(&mut app, KeyCode::F(3));
    command(&mut app, "first value");
    assert!(screen(&mut app, 80, 25).contains("74 10"));
    assert_eq!(fs::read(&path).unwrap(), [0xeb, 0x10]);
    save(&mut app);
    assert_eq!(fs::read(&path).unwrap(), [0x74, 0x10]);

    // A byte without a saved edit has no other first value.
    key(&mut app, KeyCode::F(3));
    key(&mut app, KeyCode::End);
    command(&mut app, "first value");
    assert!(!app.editor.document().is_dirty());
    key(&mut app, KeyCode::Esc);
    key(&mut app, KeyCode::Esc);

    // The values are gone for good, so only Y answers.
    let mut app = visit(&path, false, RECORDS);
    screen(&mut app, 80, 25);
    command(&mut app, "forget the saved edits");
    let question = screen(&mut app, 80, 25);
    assert!(
        question.contains("Forget the saved edits of this file"),
        "{question}"
    );
    key(&mut app, KeyCode::Enter);
    key(&mut app, KeyCode::Char('n'));
    assert_eq!(records(&path), 1);
    command(&mut app, "forget the saved edits");
    key(&mut app, KeyCode::Char('y'));
    assert_eq!(records(&path), 0);
    key(&mut app, KeyCode::F(3));
    key(&mut app, KeyCode::F(3));
    assert!(!app.editor.document().is_dirty());
}

#[test]
fn saved_undo_needs_the_setting_and_a_writable_file() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("file.bin");
    fs::write(&path, b"ABCD").unwrap();
    let off = Records {
        drafts: false,
        originals: false,
    };
    let mut app = visit(&path, false, off);
    key(&mut app, KeyCode::F(3));
    press(&mut app, "58");
    save(&mut app);
    assert_eq!(records(&path), 0);
    key(&mut app, KeyCode::Home);
    key(&mut app, KeyCode::F(3));
    key(&mut app, KeyCode::F(3));
    assert!(!app.editor.document().is_dirty());

    let app = visit(&path, true, RECORDS);
    assert!(app.editor.document().saved_edits().is_none());
}

#[test]
fn a_failed_save_does_not_change_what_the_next_one_keeps() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("file.bin");
    fs::write(&path, b"ABCD").unwrap();
    let mut app = visit(&path, false, RECORDS);
    key(&mut app, KeyCode::F(3));
    press(&mut app, "58");
    app.record_originals();
    app.finish_save(Err(SaveError::Io(std::io::Error::other("injected"))));
    control(&mut app, KeyCode::Char('z'));
    assert!(!app.editor.document().is_dirty());
    save(&mut app);
    assert!(app.editor.document().saved_edits().unwrap().is_empty());
    assert_eq!(records(&path), 0);
}

#[test]
fn damaged_originals_are_reported_and_the_file_opens() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("file.bin");
    fs::write(&path, b"ABCD").unwrap();
    let mut app = visit(&path, false, RECORDS);
    key(&mut app, KeyCode::F(3));
    press(&mut app, "58");
    save(&mut app);
    let record = fs::read_dir(path.with_file_name("undo")).unwrap().next();
    fs::write(record.unwrap().unwrap().path(), b"damaged").unwrap();
    let mut app = visit(&path, false, RECORDS);
    assert_eq!(
        app.message,
        "The stored bytes from before the saved edits are damaged. F3 stops at the saved file"
    );
    key(&mut app, KeyCode::F(3));
    press(&mut app, "59");
    save(&mut app);
    assert_eq!(fs::read(&path).unwrap(), b"YBCD");
    // The next save starts a new record.
    let mut app = visit(&path, false, RECORDS);
    key(&mut app, KeyCode::F(3));
    key(&mut app, KeyCode::F(3));
    assert!(screen(&mut app, 80, 25).contains("58 42 43 44"));
}
