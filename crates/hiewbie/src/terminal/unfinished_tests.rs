//! The question about an earlier edit, with the files that real saves leave.

use super::pending_tests::{records, visit};
use super::*;
use hiewbie::file::{SaveJob, SaveStart, recovery_pending};
use std::fs;

const ALPHABET: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZ";

fn file(directory: &tempfile::TempDir, bytes: &[u8]) -> PathBuf {
    let path = directory.path().join("first.bin");
    fs::write(&path, bytes).unwrap();
    path
}

/// The hidden files beside `path`.
fn leftovers(path: &Path) -> Vec<PathBuf> {
    fs::read_dir(path.parent().unwrap())
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .filter(|path| {
            let name = path.file_name().unwrap().to_string_lossy();
            name.starts_with(".hiewbie-")
        })
        .collect()
}

fn staged(
    path: &Path,
    edit: impl FnOnce(&mut Document<FileSource>),
) -> (Document<FileSource>, SaveJob) {
    let mut document = Document::new(FileSource::open(path).unwrap());
    edit(&mut document);
    let SaveStart::Staging(mut job) = SaveJob::begin(&document, false).unwrap() else {
        panic!("expected a staged save");
    };
    while !job.is_staged() {
        job.step(&mut document).unwrap();
    }
    (document, job)
}

/// A save that a crash stops after staging. A job removes its files when it
/// is dropped, so other names keep them.
fn interrupted(path: &Path, edit: impl FnOnce(&mut Document<FileSource>)) {
    let (document, job) = staged(path, edit);
    let kept: Vec<_> = leftovers(path)
        .into_iter()
        .enumerate()
        .map(|(index, name)| {
            let kept = path.with_file_name(format!("kept-{index}"));
            fs::hard_link(&name, &kept).unwrap();
            (kept, name)
        })
        .collect();
    drop((job, document));
    for (kept, name) in kept {
        let _ = fs::remove_file(&name);
        fs::rename(kept, name).unwrap();
    }
    assert!(recovery_pending(path).unwrap());
}

fn overwrite(offset: u64, bytes: &'static [u8]) -> impl FnOnce(&mut Document<FileSource>) {
    move |document| document.overwrite(FileOffset::new(offset), bytes).unwrap()
}

/// Open the file in Hex and press F3.
fn ask(path: &Path) -> (Ui<FileSource>, FileSession) {
    let (mut app, files) = visit(path, false, true);
    app.open_reviews(&files);
    assert!(app.save_display.is_none());
    assert!(app.message.contains(unfinished::NOTICE), "{}", app.message);
    app.dispatch(Command::SetMode(ViewMode::Hex));
    screen(&mut app, 80, 25);
    assert_eq!(key(&mut app, KeyCode::F(3)), UiAction::Continue);
    app.open_reviews(&files);
    assert!(!app.editor.is_editing());
    (app, files)
}

fn answer(app: &mut Ui<FileSource>, files: &FileSession, code: KeyCode) {
    let UiAction::SettleReview(choice) = key(app, code) else {
        panic!("no answer: {}", screen(app, 80, 25));
    };
    app.settle_review(choice, files);
    app.open_reviews(files);
    app.record_pending();
}

fn contains(view: &str, markers: &[&str]) {
    for marker in markers {
        assert!(view.contains(marker), "{marker}\n{view}");
    }
}

#[test]
fn f3_shows_the_earlier_edit_and_yes_goes_on_with_it() {
    let directory = tempfile::tempdir().unwrap();
    let path = file(&directory, ALPHABET);
    interrupted(&path, overwrite(2, b"xy"));
    let (mut app, files) = ask(&path);
    let view = screen(&mut app, 80, 25);
    contains(
        &view,
        &[
            "An earlier edit of this file was not saved.",
            "It changed 2 bytes:",
            "00000000  was  41 42 43 44-45 46 47 48  ABCDEFGH",
            "now  41 42 78 79-45 46 47 48  ABxyEFGH",
            "Yes     go on with these changes; F9 saves them",
            "No      start over; the earlier edit is erased",
            "Cancel  do not edit; the earlier edit is kept",
            "(Y)es, (N)o or (C)ancel ?",
        ],
    );
    for code in [KeyCode::Enter, KeyCode::F(3), KeyCode::F(9), KeyCode::Tab] {
        assert_eq!(key(&mut app, code), UiAction::Continue);
        assert!(app.save_display.is_some());
    }
    answer(&mut app, &files, KeyCode::Char('y'));
    assert!(app.editor.is_editing());
    assert_eq!(app.editor.mode(), ViewMode::Hex);
    assert_eq!(app.editor.cursor(), FileOffset::new(2));
    assert_eq!(bytes(&mut app), b"ABxyEFGHIJKLMNOPQRSTUVWXYZ");
    assert!(app.message.contains("F9 saves"), "{}", app.message);
    assert_eq!(fs::read(&path).unwrap(), ALPHABET);
    // The draft took over from the files of the save.
    assert!(leftovers(&path).is_empty());
    assert_eq!(records(&path).len(), 2);
    key(&mut app, KeyCode::Esc);
    app.record_pending();
    assert!(!app.editor.is_editing());
    assert!(records(&path).is_empty());
    key(&mut app, KeyCode::F(3));
    assert!(app.editor.is_editing());
}

#[test]
fn cancel_keeps_the_earlier_edit_and_no_erases_it() {
    let directory = tempfile::tempdir().unwrap();
    let path = file(&directory, ALPHABET);
    interrupted(&path, overwrite(2, b"xy"));
    let (mut app, files) = ask(&path);
    let before = leftovers(&path);
    for code in [KeyCode::Esc, KeyCode::Char('c')] {
        screen(&mut app, 80, 25);
        answer(&mut app, &files, code);
        assert!(!app.editor.is_editing());
        assert!(app.editor.is_read_only());
        assert_eq!(leftovers(&path), before);
        key(&mut app, KeyCode::F(3));
        app.open_reviews(&files);
        assert!(app.save_display.is_some());
    }
    screen(&mut app, 80, 25);
    answer(&mut app, &files, KeyCode::Char('n'));
    assert!(app.save_display.is_none());
    assert!(leftovers(&path).is_empty());
    assert!(app.editor.is_editing());
    assert_eq!(bytes(&mut app), ALPHABET);
    type_text(&mut app, "5A");
    app.record_pending();
    assert_eq!(records(&path).len(), 2);
    assert_eq!(fs::read(&path).unwrap(), ALPHABET);
}

#[test]
fn help_names_the_files_of_the_earlier_edit() {
    let directory = tempfile::tempdir().unwrap();
    let path = file(&directory, ALPHABET);
    interrupted(&path, overwrite(2, b"xy"));
    let (mut app, files) = ask(&path);
    screen(&mut app, 80, 50);
    key(&mut app, KeyCode::F(1));
    let view = screen(&mut app, 80, 50);
    assert!(!view.contains('►'), "a clipped path\n{view}");
    // Long names continue on the next line.
    let joined: String = view
        .lines()
        .filter_map(|line| line.split('║').nth(1))
        .map(str::trim)
        .collect();
    for name in leftovers(&path) {
        contains(&joined, &[&name.file_name().unwrap().to_string_lossy()]);
    }
    let folder = fs::canonicalize(path.parent().unwrap()).unwrap();
    contains(
        &joined,
        &[&unfinished::explorer_path(&folder.to_string_lossy())],
    );
    assert!(!joined.contains(r"\\?\"), "{joined}");
    contains(&view, &["Folder", "Files", "The answer No erases them."]);
    if cfg!(unix) {
        contains(&view, &["start with a dot", "Terminal: ls -la"]);
    }
    // Help takes its own keys, and the question needs a new frame.
    assert_eq!(key(&mut app, KeyCode::Char('n')), UiAction::Continue);
    assert_eq!(key(&mut app, KeyCode::Esc), UiAction::Continue);
    assert_eq!(key(&mut app, KeyCode::Char('n')), UiAction::Continue);
    assert_eq!(leftovers(&path).len(), 2);
    contains(&screen(&mut app, 80, 25), &["It changed 2 bytes:"]);
    answer(&mut app, &files, KeyCode::Esc);
}

#[test]
fn a_change_of_the_length_is_shown_and_restored() {
    let directory = tempfile::tempdir().unwrap();
    let path = file(&directory, ALPHABET);
    interrupted(&path, |document| {
        document.insert_fill(FileOffset::new(3), 2, b'!').unwrap();
        document.delete(FileOffset::new(20), 1).unwrap();
    });
    let (mut app, files) = ask(&path);
    contains(
        &screen(&mut app, 80, 30),
        &[
            "It changed 3 bytes, length 1A → 1Bh:",
            "now  41 42 43 21-21 44 45 46  ABC!!DEF",
            "2 bytes inserted at 00000003",
            "1 byte deleted at 00000012",
        ],
    );
    answer(&mut app, &files, KeyCode::Char('y'));
    assert_eq!(bytes(&mut app), b"ABC!!DEFGHIJKLMNOPQRTUVWXYZ");
    key(&mut app, KeyCode::Esc);
    assert_eq!(bytes(&mut app), ALPHABET);
}

#[test]
fn a_change_by_another_program_leaves_only_no_and_cancel() {
    let directory = tempfile::tempdir().unwrap();
    let path = file(&directory, ALPHABET);
    interrupted(&path, overwrite(2, b"xy"));
    fs::write(&path, b"another file").unwrap();
    let (mut app, files) = ask(&path);
    let view = screen(&mut app, 80, 25);
    contains(
        &view,
        &[
            "The file changed after it, so it does not fit.",
            " (N)o or (C)ancel ? ",
        ],
    );
    assert!(!view.contains("(Y)es"), "{view}");
    assert_eq!(key(&mut app, KeyCode::Char('y')), UiAction::Continue);
    answer(&mut app, &files, KeyCode::Char('n'));
    assert!(app.editor.is_editing());
    assert!(leftovers(&path).is_empty());
    assert_eq!(bytes(&mut app), b"another file");
}

#[test]
fn an_unreadable_record_is_put_aside_and_never_deleted() {
    let directory = tempfile::tempdir().unwrap();
    let path = file(&directory, ALPHABET);
    interrupted(&path, overwrite(2, b"xy"));
    let record = leftovers(&path)
        .into_iter()
        .find(|name| name.extension().is_some_and(|ext| ext == "json"))
        .unwrap();
    fs::write(&record, b"damaged").unwrap();
    let (mut app, files) = ask(&path);
    contains(
        &screen(&mut app, 80, 25),
        &["Its files cannot be read:", "put its files aside"],
    );
    answer(&mut app, &files, KeyCode::Char('n'));
    assert!(app.editor.is_editing());
    assert!(!recovery_pending(&path).unwrap());
    let aside = leftovers(&path)
        .into_iter()
        .find(|name| name.to_string_lossy().contains(".hiewbie-unreadable-"))
        .unwrap();
    assert_eq!(fs::read(aside).unwrap(), b"damaged");
}

#[test]
fn a_partly_written_file_gets_its_old_bytes_back_first() {
    const LAST: u64 = 0x0250_0000;
    for resume in [true, false] {
        let directory = tempfile::tempdir().unwrap();
        let path = file(&directory, b"");
        let sparse = fs::File::options().write(true).open(&path).unwrap();
        sparse.set_len(40 * 1024 * 1024).unwrap();
        drop(sparse);
        interrupted(&path, |document| {
            document.overwrite(FileOffset::new(0), b"OLD").unwrap();
            document.overwrite(FileOffset::new(LAST), b"END").unwrap();
        });
        let in_place = |file: &PathBuf| fs::read(file).unwrap().starts_with(b"HIEWIP01");
        if !leftovers(&path).iter().any(in_place) {
            // Such as overlayfs: every save there is a replacement.
            eprintln!("this file system has no saves in place");
            return;
        }
        let mut target = fs::File::options().write(true).open(&path).unwrap();
        std::io::Write::write_all(&mut target, b"OLD").unwrap();
        drop(target);
        let (mut app, files) = ask(&path);
        contains(
            &screen(&mut app, 80, 25),
            &[
                "The last save stopped while it wrote the file.",
                "It changed 6 bytes:",
                "00000000  was  00 00 00 00-00 00 00 00",
                "now  4F 4C 44 00-00 00 00 00  OLD",
                "02500000  was  00 00 00 00",
                "put the old bytes back",
            ],
        );
        answer(
            &mut app,
            &files,
            KeyCode::Char(if resume { 'y' } else { 'n' }),
        );
        assert!(app.editor.is_editing(), "{}", app.message);
        assert!(leftovers(&path).is_empty());
        let mut start = [1; 4];
        let mut end = [1; 4];
        let document = app.editor.document_mut();
        document.read_at(FileOffset::new(0), &mut start).unwrap();
        document.read_at(FileOffset::new(LAST), &mut end).unwrap();
        let expected = if resume {
            [*b"OLD\0", *b"END\0"]
        } else {
            [[0; 4]; 2]
        };
        assert_eq!([start, end], expected);
        let mut source = FileSource::open(&path).unwrap();
        source.read_at(FileOffset::new(0), &mut start).unwrap();
        assert_eq!(start, [0; 4]);
    }
}

#[test]
fn a_draft_of_the_same_edit_asks_no_second_question() {
    for code in ['y', 'n'] {
        let directory = tempfile::tempdir().unwrap();
        let path = file(&directory, ALPHABET);
        let (mut app, _) = visit(&path, false, true);
        app.dispatch(Command::SetMode(ViewMode::Hex));
        key(&mut app, KeyCode::F(3));
        type_text(&mut app, "7879");
        app.record_pending();
        assert_eq!(records(&path).len(), 2);
        drop(app);
        interrupted(&path, overwrite(0, b"xy"));
        let (mut app, files) = ask(&path);
        screen(&mut app, 80, 25);
        answer(&mut app, &files, KeyCode::Char(code));
        assert!(app.save_display.is_none());
        assert!(app.editor.is_editing());
        assert_eq!(records(&path).len(), if code == 'y' { 2 } else { 0 });
        assert!(app.pending_journal.is_some());
    }
}

#[test]
fn another_draft_is_a_question_of_its_own() {
    let directory = tempfile::tempdir().unwrap();
    let path = file(&directory, ALPHABET);
    let (mut app, _) = visit(&path, false, true);
    app.dispatch(Command::SetMode(ViewMode::Hex));
    key(&mut app, KeyCode::F(3));
    type_text(&mut app, "31");
    app.record_pending();
    drop(app);
    interrupted(&path, overwrite(0, b"xy"));
    let (mut app, files) = ask(&path);
    screen(&mut app, 80, 25);
    answer(&mut app, &files, KeyCode::Char('n'));
    contains(
        &screen(&mut app, 80, 25),
        &[
            "It changed 1 byte:",
            "now  31 42 43 44-45 46 47 48  1BCDEFGH",
        ],
    );
    answer(&mut app, &files, KeyCode::Char('y'));
    assert_eq!(bytes(&mut app)[..2], *b"1B");
}

/// F9 stops when another program touches the file. The question comes at
/// once, and the same changes can be opened for the file as it is now.
#[cfg(unix)]
#[test]
fn a_refused_save_offers_its_changes_again() {
    use std::os::unix::fs::MetadataExt;

    let directory = tempfile::tempdir().unwrap();
    let path = file(&directory, ALPHABET);
    let (mut app, files) = visit(&path, false, true);
    app.dispatch(Command::SetMode(ViewMode::Hex));
    key(&mut app, KeyCode::F(3));
    type_text(&mut app, "7879");
    app.record_pending();
    let (document, job) = staged(&path, overwrite(0, b"xy"));
    let time = |path: &Path| {
        let metadata = fs::metadata(path).unwrap();
        (metadata.ctime(), metadata.ctime_nsec())
    };
    let before = time(&path);
    while time(&path) == before {
        std::thread::sleep(Duration::from_millis(5));
        let link = path.with_file_name("link");
        fs::hard_link(&path, &link).unwrap();
        fs::remove_file(link).unwrap();
    }
    let error = job.commit(&document).err().unwrap();
    drop(document);
    app.finish_save(Err(error));
    app.open_reviews(&files);
    assert!(!app.editor.is_editing());
    contains(
        &screen(&mut app, 80, 25),
        &[
            "F9 did not save the file:",
            "It changed 2 bytes:",
            "now  78 79 43 44-45 46 47 48  xyCDEFGH",
        ],
    );
    answer(&mut app, &files, KeyCode::Char('y'));
    assert!(app.editor.is_editing(), "{}", app.message);
    assert_eq!(bytes(&mut app)[..3], *b"xyC");
    assert!(leftovers(&path).is_empty());
    let mut document = std::mem::replace(
        app.editor.document_mut(),
        Document::new(FileSource::open(&path).unwrap()),
    );
    let SaveStart::Staging(mut job) = SaveJob::begin(&document, false).unwrap() else {
        panic!("expected a staged save");
    };
    while !job.is_staged() {
        job.step(&mut document).unwrap();
    }
    job.commit(&document).unwrap();
    assert_eq!(fs::read(&path).unwrap()[..3], *b"xyC");
}

#[test]
fn many_changes_scroll_and_a_wide_screen_shows_whole_rows() {
    let directory = tempfile::tempdir().unwrap();
    let path = file(&directory, &[0x41; 0x400]);
    interrupted(&path, |document| {
        for row in 0..0x40 {
            document
                .overwrite(FileOffset::new(row * 0x10 + 9), b"z")
                .unwrap();
        }
    });
    let (mut app, files) = ask(&path);
    let view = screen(&mut app, 80, 25);
    contains(
        &view,
        &["It changed 64 bytes:", "1-4 of 64", "00000008  was"],
    );
    key(&mut app, KeyCode::Down);
    contains(&screen(&mut app, 80, 25), &["2-5 of 64", "00000018  was"]);
    key(&mut app, KeyCode::End);
    contains(&screen(&mut app, 80, 25), &["61-64 of 64", "000003F8  was"]);
    key(&mut app, KeyCode::PageUp);
    contains(&screen(&mut app, 80, 25), &["57-60 of 64"]);
    key(&mut app, KeyCode::Home);
    let view = screen(&mut app, 120, 40);
    contains(
        &view,
        &[
            "00000000  was  41 41 41 41-41 41 41 41-41 41 41 41-41 41 41 41  AAAAAAAAAAAAAAAA",
            "now  41 41 41 41-41 41 41 41-41 7A 41 41-41 41 41 41  AAAAAAAAAzAAAAAA",
        ],
    );
    answer(&mut app, &files, KeyCode::Esc);
}

#[test]
fn a_read_only_visit_only_says_that_there_is_an_earlier_edit() {
    let directory = tempfile::tempdir().unwrap();
    let path = file(&directory, ALPHABET);
    interrupted(&path, overwrite(2, b"xy"));
    let (mut app, files) = visit(&path, true, true);
    assert!(
        app.message.contains(unfinished::READ_ONLY_NOTICE),
        "{}",
        app.message
    );
    app.dispatch(Command::SetMode(ViewMode::Hex));
    key(&mut app, KeyCode::F(3));
    app.open_reviews(&files);
    assert!(app.save_display.is_none());
    assert_eq!(leftovers(&path).len(), 2);
}

#[test]
fn other_commands_that_change_bytes_ask_as_well() {
    let directory = tempfile::tempdir().unwrap();
    let path = file(&directory, ALPHABET);
    interrupted(&path, overwrite(2, b"xy"));
    let (mut app, files) = visit(&path, false, true);
    app.dispatch(Command::SetMode(ViewMode::Hex));
    app.dispatch(Command::OpenBlockImport);
    app.open_reviews(&files);
    assert!(app.save_display.is_some());
    screen(&mut app, 80, 25);
    answer(&mut app, &files, KeyCode::Esc);
    alt(&mut app, KeyCode::F(2));
    app.open_reviews(&files);
    screen(&mut app, 80, 25);
    answer(&mut app, &files, KeyCode::Char('n'));
    // The command itself has to be repeated.
    assert!(!app.editor.is_editing());
    assert!(!app.editor.is_read_only());
    assert!(leftovers(&path).is_empty());
    assert!(app.message.contains("is erased"), "{}", app.message);
}

#[test]
fn help_writes_a_folder_as_a_shell_argument() {
    let home = Some(Path::new("/Users/me"));
    for (path, expected) in [
        ("/Users/me", "~"),
        ("/Users/me/Downloads", "~/Downloads"),
        ("/Users/me/My Files", "~/'My Files'"),
        ("/data/it's", r"'/data/it'\''s'"),
        ("/data/x", "/data/x"),
    ] {
        assert_eq!(unfinished::shell_path(Path::new(path), home), expected);
    }
}

#[test]
fn a_windows_folder_is_shown_as_the_explorer_takes_it() {
    for (path, expected) in [
        (r"\\?\C:\Users\me", r"C:\Users\me"),
        (r"\\?\UNC\server\share\a", r"\\server\share\a"),
        (r"\\server\share", r"\\server\share"),
        (r"D:\files", r"D:\files"),
        (r"\\?\Volume{1}\a", r"\\?\Volume{1}\a"),
        ("/tmp/a", "/tmp/a"),
    ] {
        assert_eq!(unfinished::explorer_path(path), expected);
    }
}
