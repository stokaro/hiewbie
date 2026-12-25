//! Native names must survive argument parsing, Files and History (#658).
use super::*;
use crate::terminal::{FileSession, ui_for_picked_file};
use hiewbie_core::{Command, FileNavigation, FileOffset, ViewMode};

fn press(picker: &mut FilePicker, code: KeyCode) -> Action {
    picker.key(KeyEvent::new(code, KeyModifiers::NONE))
}

fn choose(picker: &mut FilePicker, name: &OsStr) -> Action {
    let index = picker
        .order
        .iter()
        .position(|&i| picker.entries[i].name == name)
        .expect("fixture present in Files");
    press(picker, KeyCode::Home);
    for _ in 0..index {
        press(picker, KeyCode::Down);
    }
    assert_eq!(picker.selected_name(), Some(name));
    press(picker, KeyCode::Enter)
}

fn check_visit(ui: &mut Ui<FileSource>, path: &Path, expected: &[u8], offset: u64) {
    let source = ui.editor.document().source();
    assert_eq!(source.path(), path);
    assert!(source.device_capabilities().is_none());
    assert_eq!(ui.editor.document().len(), expected.len() as u64);
    assert_eq!(ui.editor.cursor().get(), offset);
    let mut bytes = vec![0; expected.len()];
    let read = ui
        .editor
        .document_mut()
        .read_at(FileOffset::new(0), &mut bytes)
        .unwrap();
    assert_eq!(read, expected.len());
    assert_eq!(bytes, expected);
    assert!(!ui.editor.document().is_dirty());
}

fn open_selection(
    picker: &mut FilePicker,
    ui: &mut Ui<FileSource>,
    files: &mut FileSession,
    path: &Path,
) {
    let Action::Open(chosen) = choose(picker, path.file_name().unwrap()) else {
        panic!("no file selected")
    };
    assert_eq!(chosen, path);
    let answer = picker
        .open(Some(ui), &chosen, |_, _, _| panic!("unexpected restore"))
        .unwrap();
    let Some(BrowseOutcome::Open {
        source,
        restored: false,
    }) = answer
    else {
        panic!("ordinary file did not open: {:?}", picker.error)
    };
    files.open_source(ui, *source).unwrap();
}

fn visit_pair(path: &Path, first: &[u8], other: &Path, second: &[u8]) {
    let crate::Invocation::Run(options) = crate::parse_args([
        OsString::from("--read-only"),
        OsString::from("--mode"),
        OsString::from("hex"),
        OsString::from("--offset"),
        OsString::from("2"),
        path.as_os_str().to_owned(),
    ])
    .unwrap() else {
        panic!("ordinary file expected")
    };
    assert!(options.device_access.is_none());
    assert_eq!(options.path, path);
    let mut ui = ui_for_picked_file(FileSource::open(&options.path).unwrap(), options.read_only);
    options.startup.apply_interactive(&mut ui.editor).unwrap();
    let mut files = FileSession::new(
        &ui,
        Some(path),
        Vec::new(),
        options.read_only,
        options.startup,
    );
    check_visit(&mut ui, path, first, 2);
    ui.dispatch(Command::Goto(FileOffset::new(3)));

    let mut picker = FilePicker::new(path.parent().unwrap().to_owned(), Some(path));
    picker.reload();
    if !picker.show_hidden {
        press(&mut picker, KeyCode::F(2));
    }
    open_selection(&mut picker, &mut ui, &mut files, other);
    check_visit(&mut ui, other, second, 0);
    ui.dispatch(Command::SetMode(ViewMode::Hex));
    ui.dispatch(Command::Goto(FileOffset::new(1)));

    files.advance(&mut ui, FileNavigation::NextRecent);
    check_visit(&mut ui, path, first, 3);
    assert_eq!(ui.editor.mode(), ViewMode::Hex);
    files.advance(&mut ui, FileNavigation::NextRecent);
    check_visit(&mut ui, other, second, 1);
    open_selection(&mut picker, &mut ui, &mut files, path);
    check_visit(&mut ui, path, first, 3);
    assert!(ui.editor.is_read_only());
}

#[test]
fn empty_root_mask_and_last_match_removed_keep_the_open_file_and_usable_keys() {
    fn mask(picker: &mut FilePicker, pattern: &str) {
        press(picker, KeyCode::F(10));
        press(picker, KeyCode::PageUp);
        for ch in pattern.chars() {
            press(picker, KeyCode::Char(ch));
        }
        press(picker, KeyCode::Enter);
    }

    let fixture = tempfile::tempdir().unwrap();
    let open = fixture.path().join("open.txt");
    let other = fixture.path().join("gone.bin");
    fs::write(&open, b"still open").unwrap();
    fs::write(&other, b"only match").unwrap();
    let mut ui = ui_for_picked_file(FileSource::open(&open).unwrap(), true);
    ui.dispatch(Command::Goto(FileOffset::new(4)));

    // A non-root listing always contains "..". Give the normal page loader
    // a root with only our temporary entries, without enumerating a drive.
    let mut picker = FilePicker::new(fixture.path().into(), Some(&open));
    let refresh = |picker: &mut FilePicker| {
        let files = fs::read_dir(fixture.path()).unwrap().peekable();
        let root = Place::Directory(std::path::MAIN_SEPARATOR_STR.into());
        picker.load_page(root, Remaining::Directory(Box::new(files)), None, false);
    };
    refresh(&mut picker);
    for pattern in ["*.missing", "*.bin"] {
        mask(&mut picker, pattern);
        if pattern == "*.bin" {
            assert_eq!(picker.selected_name(), other.file_name());
            fs::remove_file(&other).unwrap();
            refresh(&mut picker);
        }
        assert!(picker.order.is_empty());
        for key in [
            KeyCode::F(2),
            KeyCode::F(3),
            KeyCode::F(8),
            KeyCode::Char('g'),
            KeyCode::End,
            KeyCode::PageDown,
            KeyCode::Down,
            KeyCode::Enter,
        ] {
            assert!(matches!(press(&mut picker, key), Action::Continue));
            assert_eq!(picker.selected_name(), None);
            assert_eq!((picker.selected, picker.first), (0, 0));
        }
        mask(&mut picker, "");
        assert_eq!(picker.filter, "*");
        assert!(picker.selected_name().is_some());
        assert!(
            matches!(choose(&mut picker, open.file_name().unwrap()), Action::Open(path)
            if path.file_name() == open.file_name())
        );
        check_visit(&mut ui, &open, b"still open", 4);
    }
    assert!(matches!(press(&mut picker, KeyCode::Esc), Action::Close));
    assert!(ui.editor.is_read_only());
}

fn exercise_directory(root: &Path) {
    let directory = root.join("資料-🦀");
    fs::create_dir(&directory).unwrap();
    let hidden = directory.join(".隠し");
    fs::create_dir(&hidden).unwrap();
    let dot = directory.join(".記録");
    let left = directory.join("同-😀.bin");
    let right = directory.join("同-😁.bin");
    // A replacement-only display would render both supplementary
    // characters as the same placeholder. Selection must use the OS name.
    let lossy = |path: &Path| {
        path.file_name()
            .unwrap()
            .to_str()
            .unwrap()
            .chars()
            .map(|c| if c.is_ascii() { c } else { '?' })
            .collect::<String>()
    };
    assert_eq!(lossy(&left), lossy(&right));
    fs::write(&dot, b"dot-file").unwrap();
    fs::write(&left, b"left").unwrap();
    fs::write(&right, b"right").unwrap();

    let mut picker = FilePicker::new(directory.clone(), None);
    picker.reload();
    for path in [&dot, &hidden] {
        let visible = picker
            .order
            .iter()
            .any(|&i| picker.entries[i].name == path.file_name().unwrap());
        // WSL and local Windows file systems can assign different
        // attributes to a name that begins with a period.
        #[cfg(windows)]
        let hidden = {
            use std::os::windows::fs::MetadataExt;
            path.metadata().unwrap().file_attributes() & 0x02 != 0
        };
        #[cfg(not(windows))]
        let hidden = true;
        assert_eq!(visible, !hidden);
    }
    press(&mut picker, KeyCode::F(2));
    assert!(picker.show_hidden);
    assert!(matches!(
        choose(&mut picker, hidden.file_name().unwrap()),
        Action::Continue
    ));
    assert_eq!(picker.directory, hidden);
    assert!(matches!(
        choose(&mut picker, OsStr::new("..")),
        Action::Continue
    ));
    assert_eq!(picker.directory, directory);

    visit_pair(&left, b"left", &right, b"right");
    visit_pair(&right, b"right", &dot, b"dot-file");
    visit_pair(&dot, b"dot-file", &left, b"left");

    // These hosts accept non-UTF-8 directory entries. macOS rejects
    // both names at creation. Its Unicode cases use real files above.
    #[cfg(any(target_os = "linux", target_os = "freebsd"))]
    {
        use std::os::unix::ffi::OsStrExt;
        let a = directory.join(OsStr::from_bytes(b"same-\xfe.bin"));
        let b = directory.join(OsStr::from_bytes(b"same-\xff.bin"));
        assert_eq!(a.to_string_lossy(), b.to_string_lossy());
        fs::write(&a, b"first").unwrap();
        fs::write(&b, b"second").unwrap();
        visit_pair(&a, b"first", &b, b"second");
        visit_pair(&b, b"second", &a, b"first");
    }
}

#[test]
fn native_paths_survive_startup_files_and_history() {
    let root = tempfile::tempdir().unwrap();
    exercise_directory(&root.path().canonicalize().unwrap());

    // A Windows process must open the files through the actual provider.
    // An ordinary Linux run or a parsed UNC path cannot establish this.
    #[cfg(windows)]
    if let Some(directory) = std::env::var_os("HIEWBIE_TEST_WSL_ROOT") {
        use std::path::{Component, Prefix};
        let path = Path::new(&directory);
        let Some(Component::Prefix(prefix)) = path.components().next() else {
            panic!("expected a WSL share")
        };
        let Prefix::UNC(server, distro) = prefix.kind() else {
            panic!("expected a WSL share")
        };
        assert!((server == "wsl.localhost" || server == "wsl$") && !distro.is_empty());
        let share = tempfile::tempdir_in(path).unwrap();
        exercise_directory(share.path());
        eprintln!("Windows editor passed startup, Files and History on a WSL share");
    }
}

#[test]
fn reserved_looking_name_is_only_used_as_a_literal_directory_entry() {
    let root = tempfile::tempdir().unwrap();
    let directory = root.path().canonicalize().unwrap().join("資料-🦀");
    fs::create_dir(&directory).unwrap();
    // Only the verbatim namespace permits a literal AUX basename on Windows.
    // Never pass a DOS device alias to the ordinary opener.
    #[cfg(windows)]
    assert!(
        matches!(directory.components().next(), Some(std::path::Component::Prefix(prefix))
        if matches!(prefix.kind(), std::path::Prefix::VerbatimDisk(_)))
    );
    let literal = directory.join("aux.c");
    let other = directory.join("file.c");
    fs::write(&other, b"other").unwrap();
    let mut file = fs::File::create_new(&literal).unwrap();
    assert!(file.metadata().unwrap().is_file());
    file.write_all(b"literal").unwrap();
    drop(file);
    let found = fs::read_dir(&directory)
        .unwrap()
        .map(Result::unwrap)
        .find(|entry| entry.file_name() == "aux.c")
        .unwrap();
    assert!(found.file_type().unwrap().is_file());
    assert_eq!(found.path(), literal);
    visit_pair(&literal, b"literal", &other, b"other");
}

#[test]
fn losing_a_selected_directory_keeps_the_current_file_and_pending_digit() {
    let root = tempfile::tempdir().unwrap();
    let active = root.path().join("現在.bin");
    fs::write(&active, b"active").unwrap();
    let mut app = ui_for_picked_file(FileSource::open(&active).unwrap(), false);
    app.dispatch(Command::SetMode(ViewMode::Hex));
    for code in [
        KeyCode::F(3),
        KeyCode::Char('A'),
        KeyCode::Char('5'),
        KeyCode::Char('B'),
    ] {
        app.key(KeyEvent::new(code, KeyModifiers::NONE));
    }
    let unavailable = root.path().join("消失");
    fs::create_dir(&unavailable).unwrap();
    let target = unavailable.join("訪問.bin");
    fs::write(&target, b"gone").unwrap();
    let mut picker = FilePicker::new(unavailable.clone(), None);
    picker.reload();
    let Action::Open(path) = choose(&mut picker, target.file_name().unwrap()) else {
        panic!()
    };
    fs::remove_file(&target).unwrap();
    fs::remove_dir(&unavailable).unwrap();
    assert!(
        picker
            .open(Some(&mut app), &path, |_, _, _| panic!())
            .unwrap()
            .is_none()
    );
    assert!(picker.error.is_some());
    assert_eq!(app.editor.document().source().path(), active);
    assert_eq!(app.pending_nibble, Some(0xb));
    assert!(app.editor.is_editing());
    assert!(app.editor.document().is_dirty());
    assert_eq!(app.editor.cursor(), FileOffset::new(1));
    let mut pending = [0; 6];
    app.editor
        .document_mut()
        .read_at(FileOffset::new(0), &mut pending)
        .unwrap();
    assert_eq!(&pending, b"\xa5ctive");
    app.dispatch(Command::DiscardEdit);
    assert!(!app.editor.document().is_dirty());
    assert_eq!(fs::read(active).unwrap(), b"active");
}
