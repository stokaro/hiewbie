//! Open the pre-save journal through the same file visits as the native loop.

use super::*;
use std::fs;

pub(super) fn visit(path: &Path, read_only: bool, enabled: bool) -> (Ui<FileSource>, FileSession) {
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
            file_history::Records {
                drafts: enabled,
                originals: false,
            },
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

pub(super) fn records(path: &Path) -> Vec<PathBuf> {
    fs::read_dir(path.with_file_name("pending"))
        .unwrap()
        .map(|f| f.unwrap().path())
        .collect()
}

pub(super) fn review(app: &mut Ui<FileSource>, code: KeyCode) {
    let UiAction::SettleReview(choice) = key(app, code) else {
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
    assert!(screen(&mut app, 53, 13).contains("Resize to 54x13"));
    assert_eq!(key(&mut app, KeyCode::Char('n')), UiAction::Continue);
    assert_eq!(key(&mut app, KeyCode::Char('y')), UiAction::Continue);
    let prompt = screen(&mut app, 54, 13);
    for marker in [
        "An earlier edit of this file was not saved.",
        "It changed 2 bytes:",
        "00000000 was 41 42 43 44             ABCD",
        "now 58 59 43 44             XYCD",
        "No      start over; the earlier edit is erased",
        "no crash recovery in this visit",
        "(Y)es, (N)o or (C)ancel ?",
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
fn a_hidden_recovery_prompt_forgets_the_previous_visible_frame() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("draft.bin");
    stage(&path);
    let (mut app, _) = visit(&path, false, true);
    for (width, height) in [(1, 1), (80, 4), (22, 25), (53, 13), (54, 12)] {
        assert!(screen(&mut app, 80, 25).contains("the earlier edit is erased"));
        let hidden = screen(&mut app, width, height);
        assert!(!hidden.contains("the earlier edit is erased"));
        for choice in ['n', 'y'] {
            assert_eq!(key(&mut app, KeyCode::Char(choice)), UiAction::Continue);
        }
        assert_eq!(records(&path).len(), 2);
        assert_eq!(fs::read(&path).unwrap(), b"ABCD");
    }
    app.held_modifiers = KeyModifiers::CONTROL | KeyModifiers::ALT;
    screen(&mut app, 80, 25);
    app.held_modifiers = KeyModifiers::NONE;
    assert_eq!(key(&mut app, KeyCode::Char('n')), UiAction::Continue);
    assert!(screen(&mut app, 54, 13).contains("the earlier edit is erased"));
    review(&mut app, KeyCode::Char('n'));
    assert!(records(&path).is_empty());
}

#[test]
fn another_visit_cannot_replace_the_draft_or_complete_a_partial_digit() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("first.bin");
    let original = b"ABCDEFGHIJKLMNOPQRSTUVWXYZ012345".repeat(4);
    fs::write(&path, &original).unwrap();
    let (mut writer, _) = visit(&path, false, true);
    writer.dispatch(Command::SetMode(ViewMode::Hex));
    screen(&mut writer, 160, 35);
    writer.dispatch(Command::Goto(FileOffset::new(31)));
    key(&mut writer, KeyCode::F(3));
    key(&mut writer, KeyCode::Char('5'));
    writer.update_pending();
    assert!(!path.with_file_name("pending").exists());
    key(&mut writer, KeyCode::Char('2'));
    writer.update_pending();
    let mut expected = original.clone();
    expected[31] = b'R';
    assert_eq!(bytes(&mut writer), expected);
    key(&mut writer, KeyCode::Char('5'));
    writer.update_pending();
    for (width, stride) in [(160, 32), (141, 16), (160, 32)] {
        screen(&mut writer, width, 35);
        assert_eq!(writer.bytes_per_row, stride);
        assert_eq!(writer.editor.cursor().get(), 32);
        assert_eq!(writer.pending_nibble, Some(5));
    }

    let (mut other, _) = visit(&path, false, true);
    assert!(
        other
            .message
            .contains("Another editor owns the pending journal")
    );
    assert!(other.pending_journal.is_none());
    other.dispatch(Command::SetMode(ViewMode::Hex));
    key(&mut other, KeyCode::F(3));
    type_text(&mut other, "FF");
    other.update_pending();
    key(&mut other, KeyCode::Esc);
    other.update_pending();
    drop(other);
    drop(writer);

    let (mut next, _) = visit(&path, false, true);
    next.hex_rows.wide = false;
    assert!(screen(&mut next, 160, 35).contains("An earlier edit of this file was not saved"));
    review(&mut next, KeyCode::Char('y'));
    assert_eq!(next.pending_nibble, None);
    assert_eq!(bytes(&mut next), expected);
    assert_eq!(fs::read(path).unwrap(), original);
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
    assert!(screen(&mut app, 80, 25).contains("An earlier edit of this file was not saved"));
    review(&mut app, KeyCode::Esc);
    assert!(app.pending_journal.is_none());
    files.advance(&mut app, FileNavigation::NextRecent);
    app.update_pending();
    assert_eq!(app.editor.document().source().path(), first);
    assert!(app.save_display.is_none());
    files.advance(&mut app, FileNavigation::NextRecent);
    app.update_pending();
    assert!(screen(&mut app, 80, 25).contains("An earlier edit of this file was not saved"));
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

fn read_only(path: &Path, on: bool) -> fs::Permissions {
    let mut permissions = fs::metadata(path).unwrap().permissions();
    #[cfg(windows)]
    permissions.set_readonly(on);
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        permissions.set_mode(if on { 0o444 } else { 0o644 });
    }
    permissions
}

/// An edit under one of several names says that it changes all of them. An edit
/// that needs a new file is refused with the reason.
#[test]
fn an_edit_of_a_file_with_several_names_says_so() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("source.bin");
    fs::write(&path, b"ABCD").unwrap();
    fs::hard_link(&path, directory.path().join("other.bin")).unwrap();
    let source = FileSource::open(&path).unwrap();
    let written = source.replacement_restriction().unwrap().is_none();
    let (mut app, _files) = visit(&path, false, false);
    app.report_open_file_constraints(EarlierSave::None);
    let notice = if written {
        assert!(!app.message.contains("several names"), "{}", app.message);
        "The file has several names. F9 changes it under all of them."
    } else {
        // A stacked file system, as in a container, does not take the write.
        "The file has several names. Alt-S saves a copy. F9 cannot replace it."
    };
    app.dispatch(Command::SetMode(ViewMode::Hex));
    key(&mut app, KeyCode::F(3));
    assert_eq!(app.message, notice);
    app.apply_structural_edit(Command::DeleteBytes(1)).unwrap();
    let error = SaveJob::begin(app.editor.document(), false).err().unwrap();
    app.save_failed(error);
    assert!(app.message.contains("several names"), "{}", app.message);
    assert!(app.message.contains("Alt-S"), "{}", app.message);
    assert!(app.editor.document().is_dirty());
}

/// A refused F9 repeats the short reason, which fits 80 columns, and keeps the
/// edit. Windows refuses a file that another program keeps from writers.
#[test]
fn a_file_that_f9_cannot_replace_says_so_in_one_line() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("source.bin");
    fs::write(&path, b"ABCD").unwrap();
    let refused = |notice: &str, release: &mut dyn FnMut()| {
        let (mut app, _files) = visit(&path, false, false);
        app.report_open_file_constraints(EarlierSave::None);
        assert_eq!(app.message, notice);
        app.dispatch(Command::SetMode(ViewMode::Hex));
        key(&mut app, KeyCode::F(3));
        assert_eq!(app.message, notice);
        key(&mut app, KeyCode::Char('5'));
        key(&mut app, KeyCode::Char('8'));
        let error = SaveJob::begin(app.editor.document(), false).err().unwrap();
        app.save_failed(error);
        assert_eq!(app.message, notice);
        assert!(notice.len() < 80);
        assert!(app.editor.document().is_dirty());
        assert_eq!(fs::read(&path).unwrap(), b"ABCD");
        release();
        app
    };

    fs::set_permissions(&path, read_only(&path, true)).unwrap();
    refused(
        "Read-only file. Alt-S saves a copy. F9 cannot replace this entry.",
        &mut || fs::set_permissions(&path, read_only(&path, false)).unwrap(),
    );

    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        const SHARE_READ_AND_DELETE: u32 = 1 | 4;
        let mut holder = Some(
            fs::File::options()
                .read(true)
                .share_mode(SHARE_READ_AND_DELETE)
                .open(&path)
                .unwrap(),
        );
        let mut app = refused(IN_USE, &mut || drop(holder.take()));
        let start = Instant::now();
        assert!(!app.follow_file_in_use(start));
        assert!(!app.follow_file_in_use(start + Duration::from_millis(900)));
        assert_eq!(app.message, IN_USE);
        assert!(app.follow_file_in_use(start + Duration::from_secs(1)));
        assert_eq!(app.message, "The file is free again. F9 saves the edit.");
        assert!(!app.follow_file_in_use(start + Duration::from_secs(9)));
        assert!(SaveJob::begin(app.editor.document(), false).is_ok());
    }
}

/// F9 saves the edit of a running program in the same session once the program
/// has ended, and the message line says so without a key.
#[cfg(windows)]
#[test]
fn an_edit_of_a_running_program_is_saved_after_its_end() {
    use hiewbie::file::save_document;
    use std::process::{Command as Program, Stdio};
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("ping.exe");
    let system = std::path::PathBuf::from(std::env::var_os("SystemRoot").unwrap());
    fs::copy(system.join("System32/PING.EXE"), &path).unwrap();
    // One byte behind the image, so that the program still starts.
    let mut image = fs::read(&path).unwrap();
    image.push(b'A');
    fs::write(&path, &image).unwrap();
    // The second run shows that a file of another revision is refused.
    for (changed, digits) in [(false, "42"), (true, "43")] {
        let mut child = Program::new(&path)
            .args(["-n", "600", "127.0.0.1"])
            .stdout(Stdio::null())
            .spawn()
            .unwrap();
        let (mut app, _files) = visit(&path, false, false);
        app.report_open_file_constraints(EarlierSave::None);
        assert_eq!(app.message, IN_USE);
        app.dispatch(Command::SetMode(ViewMode::Hex));
        control(&mut app, KeyCode::End);
        key(&mut app, KeyCode::F(3));
        type_text(&mut app, digits);
        let error = SaveJob::begin(app.editor.document(), false).err().unwrap();
        app.save_failed(error);
        let start = Instant::now();
        assert!(!app.follow_file_in_use(start));
        assert!(!app.follow_file_in_use(start + Duration::from_secs(1)));
        assert_eq!(app.message, IN_USE);
        child.kill().unwrap();
        child.wait().unwrap();
        if changed {
            fs::write(&path, b"another file").unwrap();
        }
        // The system can hold the image for a moment after the program ended.
        let later = (2..120).any(|second| {
            std::thread::sleep(Duration::from_millis(50));
            app.follow_file_in_use(start + Duration::from_secs(second))
        });
        assert!(later, "{}", app.message);
        assert!(app.editor.document().is_dirty());
        if changed {
            assert!(!app.message.contains("free again"), "{}", app.message);
            assert!(save_document(app.editor.document_mut()).is_err());
            assert_eq!(fs::read(&path).unwrap(), b"another file");
        } else {
            assert_eq!(app.message, "The file is free again. F9 saves the edit.");
            save_document(app.editor.document_mut()).unwrap();
            *image.last_mut().unwrap() = b'B';
            assert_eq!(fs::read(&path).unwrap(), image);
        }
    }
}
