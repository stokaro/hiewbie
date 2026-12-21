//! Open the pre-save journal through the same file visits as the native loop.

use super::*;
use std::fs;

fn visit(path: &Path, read_only: bool, enabled: bool) -> (Ui<FileSource>, FileSession) {
    let mut app = ui_for_picked_file(FileSource::open(path).unwrap(), read_only);
    let mut files = FileSession::new(
        &app,
        Some(path),
        vec![path.with_file_name("next.bin")],
        read_only,
        FileStartup::default(),
    );
    files
        .configure_spill(
            &mut app,
            path.with_file_name("spill"),
            Default::default(),
            enabled,
        )
        .unwrap();
    app.update_pending();
    (app, files)
}

fn stage(path: &Path) {
    fs::write(path, b"ABCD").unwrap();
    let (mut app, _) = visit(path, false, true);
    assert!(!path.with_file_name("pending").exists());
    app.dispatch(Command::SetMode(ViewMode::Hex));
    key(&mut app, KeyCode::F(3));
    for digit in "5859".chars() {
        key(&mut app, KeyCode::Char(digit));
        app.update_pending();
        assert!(
            !app.message.contains("Draft not updated"),
            "{}",
            app.message
        );
    }
    assert!(app.editor.document().is_dirty());
    assert_eq!(fs::read(path).unwrap(), b"ABCD");
}

fn records(path: &Path) -> Vec<PathBuf> {
    fs::read_dir(path.with_file_name("pending"))
        .unwrap()
        .map(|f| f.unwrap().path())
        .collect()
}

fn review(app: &mut Ui<FileSource>, code: KeyCode) {
    let UiAction::ReviewPending(choice) = key(app, code) else {
        panic!("no review")
    };
    app.review_pending(choice);
    app.update_pending();
}

#[test]
fn pending_review_requires_a_visible_choice_and_keeps_bytes_unsaved() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("first.bin");
    stage(&path);
    let (mut app, _) = visit(&path, false, true);
    app.dispatch(Command::SetMode(ViewMode::Text));
    for code in ['n', 'y'] {
        assert_eq!(key(&mut app, KeyCode::Char(code)), UiAction::Continue);
    }
    assert!(screen(&mut app, 53, 10).contains("Resize to 54x10"));
    assert_eq!(key(&mut app, KeyCode::Char('n')), UiAction::Continue);
    assert_eq!(key(&mut app, KeyCode::Char('y')), UiAction::Continue);
    let prompt = screen(&mut app, 54, 10);
    for marker in [
        "Recover pending edits",
        "4 bytes",
        "N deletes the draft",
        "Esc also disables recovery",
    ] {
        assert!(prompt.contains(marker), "{prompt}");
    }
    for code in ['y', 'n'] {
        assert_eq!(control(&mut app, KeyCode::Char(code)), UiAction::Continue);
        let mut repeat = KeyEvent::new(KeyCode::Char(code), KeyModifiers::NONE);
        repeat.kind = KeyEventKind::Repeat;
        assert_eq!(app.key(repeat), UiAction::Continue);
    }
    app.paste("n");
    assert_eq!(key(&mut app, KeyCode::Enter), UiAction::Continue);
    assert_eq!(key(&mut app, KeyCode::F(9)), UiAction::Continue);
    assert!(!app.editor.is_editing());
    assert_eq!(records(&path).len(), 2);
    review(&mut app, KeyCode::Char('Y'));
    assert!(app.editor.is_editing());
    assert_eq!(app.editor.mode(), ViewMode::Hex);
    assert!(screen(&mut app, 80, 25).contains("58 59 43 44"));
    assert_eq!(fs::read(&path).unwrap(), b"ABCD");
    control(&mut app, KeyCode::Char('z'));
    app.update_pending();
    assert!(records(&path).is_empty());
    assert!(screen(&mut app, 80, 25).contains("41 42 43 44"));
    control(&mut app, KeyCode::Char('y'));
    app.update_pending();
    assert_eq!(records(&path).len(), 2);
    assert!(screen(&mut app, 80, 25).contains("58 59 43 44"));
    key(&mut app, KeyCode::Esc);
    app.update_pending();
    assert!(records(&path).is_empty());
    assert!(!app.editor.is_editing());
    assert_eq!(fs::read(&path).unwrap(), b"ABCD");
}

#[test]
fn a_new_visit_checks_its_own_draft_while_read_only_and_opt_out_ignore_it() {
    let dir = tempfile::tempdir().unwrap();
    let first = dir.path().join("first.bin");
    let next = dir.path().join("next.bin");
    fs::write(&first, b"1234").unwrap();
    stage(&next);
    for (read_only, enabled) in [(true, true), (false, false)] {
        let (app, _) = visit(&next, read_only, enabled);
        assert!(app.pending_journal.is_none());
        assert!(app.save_display.is_none());
    }
    let (mut app, mut files) = visit(&first, false, true);
    assert!(app.save_display.is_none());
    files.advance(&mut app, FileNavigation::NextArgument);
    app.update_pending();
    assert!(screen(&mut app, 80, 25).contains("Recover pending edits"));
    review(&mut app, KeyCode::Esc);
    assert!(app.pending_journal.is_none());
    files.advance(&mut app, FileNavigation::NextRecent);
    app.update_pending();
    assert_eq!(app.editor.document().source().path(), first);
    assert!(app.save_display.is_none());
    files.advance(&mut app, FileNavigation::NextRecent);
    app.update_pending();
    assert!(screen(&mut app, 80, 25).contains("Recover pending edits"));
    review(&mut app, KeyCode::Char('N'));
    assert!(records(&next).is_empty());
    assert!(!app.editor.is_editing());
    assert_eq!(fs::read(next).unwrap(), b"ABCD");
    assert_eq!(fs::read(first).unwrap(), b"1234");
}

#[test]
fn a_refused_journal_survives_an_ordinary_open_and_edit() {
    for different in [false, true] {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("first.bin");
        stage(&path);
        let manifest = records(&path)
            .into_iter()
            .find(|p| p.extension().is_some_and(|e| e == "pending"))
            .unwrap();
        let expected = if different {
            fs::write(&path, b"other").unwrap();
            "another file revision"
        } else {
            fs::write(&manifest, b"damage").unwrap();
            "Pending journal is damaged"
        };
        let before = fs::read(&manifest).unwrap();
        let (mut app, _) = visit(&path, false, true);
        assert!(app.message.contains(expected), "{}", app.message);
        assert!(app.pending_journal.is_none());
        assert!(app.save_display.is_none());
        app.dispatch(Command::SetMode(ViewMode::Hex));
        key(&mut app, KeyCode::F(3));
        type_text(&mut app, "FE");
        app.update_pending();
        assert!(app.editor.document().is_dirty());
        key(&mut app, KeyCode::Esc);
        app.update_pending();
        assert_eq!(fs::read(&manifest).unwrap(), before);
        assert_eq!(records(&path).len(), 2);
    }
}
