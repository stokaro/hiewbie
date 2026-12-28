use std::time::{Duration, UNIX_EPOCH};

use ratatui::backend::TestBackend;
use ratatui::crossterm::event::KeyModifiers;

use super::*;

fn press(picker: &mut FilePicker, code: KeyCode) -> Action {
    picker.key(KeyEvent::new(code, KeyModifiers::NONE))
}

fn names(picker: &FilePicker) -> Vec<&str> {
    picker
        .order
        .iter()
        .map(|&index| picker.entries[index].name.to_str().unwrap())
        .collect()
}

/// HIEW recalls the directory of a slot and selects its first row.
#[test]
fn four_stored_paths_return_to_native_directories_at_the_first_row() {
    let root = tempfile::tempdir().unwrap();
    let directory = root.path();
    let mut picker = FilePicker::new(directory.into(), None);
    picker.reload();
    let paths = ["first", "second", "third", "fourth"].map(|name| directory.join(name));
    let selected = "space 中.bin";
    for (slot, path) in paths.iter().enumerate() {
        fs::create_dir(path).unwrap();
        fs::write(path.join(selected), b"unchanged bytes").unwrap();
        picker.load_directory(path.clone(), Some(OsStr::new(selected)));
        picker.key(KeyEvent::new(
            KeyCode::F(1 + 2 * slot as u8),
            KeyModifiers::CONTROL,
        ));
    }
    for (slot, path) in paths.iter().enumerate().rev() {
        picker.load_directory(directory.into(), None);
        picker.key(KeyEvent::new(
            KeyCode::F(2 + 2 * slot as u8),
            KeyModifiers::CONTROL,
        ));
        assert_eq!(&picker.directory, path);
        assert_eq!(picker.selected_name(), Some(OsStr::new("..")));
        assert_eq!(fs::read(path.join(selected)).unwrap(), b"unchanged bytes");
    }

    fs::remove_dir_all(&paths[3]).unwrap();
    picker.key(KeyEvent::new(KeyCode::F(8), KeyModifiers::CONTROL));
    assert_eq!(picker.directory, paths[0]);
    assert_eq!(picker.selected_name(), Some(OsStr::new("..")));
    assert!(picker.error.as_ref().unwrap().contains("fourth"));
}

#[test]
fn filesystem_root_choice_is_modal_and_uses_the_host_namespace() {
    let root = tempfile::tempdir().unwrap();
    let file = root.path().join("stay.bin");
    fs::write(&file, b"unchanged").unwrap();
    let mut picker = FilePicker::new(root.path().into(), Some(&file));
    picker.reload();
    let alt_f1 = KeyEvent::new(KeyCode::F(1), KeyModifiers::ALT);
    let alt_f2 = KeyEvent::new(KeyCode::F(2), KeyModifiers::ALT);
    picker.key(alt_f1);
    let mut terminal = Terminal::new(TestBackend::new(80, 25)).unwrap();
    terminal.draw(|frame| picker.render(frame)).unwrap();
    let frame = terminal
        .backend()
        .buffer()
        .content
        .iter()
        .map(|cell| cell.symbol())
        .collect::<String>();
    if cfg!(windows) {
        let buffer = terminal.backend().buffer();
        assert_eq!(buffer[(6, 11)].symbol(), "╔");
        assert_eq!(buffer[(73, 11)].symbol(), "╗");
    } else {
        assert!(frame.contains("Select root"), "{frame}");
    }
    press(&mut picker, KeyCode::Esc);
    assert!(picker.roots.is_none());
    assert_eq!(picker.directory, root.path());
    assert_eq!(picker.selected_name(), file.file_name());

    picker.key(alt_f2);
    press(&mut picker, KeyCode::Enter);
    let expected_root = root
        .path()
        .ancestors()
        .filter(|path| path.is_absolute())
        .last()
        .unwrap();
    assert_eq!(picker.directory, expected_root);
    assert!(picker.roots.is_none());
    assert!(picker.error.is_none());
    assert_eq!(fs::read(&file).unwrap(), b"unchanged");
}

#[test]
fn directory_changes_and_filter_preserve_native_names_and_selection() {
    let root = tempfile::tempdir().unwrap();
    let path = root.path();
    fs::create_dir(path.join("alpha")).unwrap();
    fs::create_dir(path.join("zeta")).unwrap();
    fs::write(path.join("other.txt"), b"other bytes").unwrap();
    fs::write(path.join("alpha").join("inside.bin"), b"inside").unwrap();
    let file = path.join("space 中.bin");
    fs::write(&file, b"example").unwrap();

    let mut picker = FilePicker::new(path.into(), Some(&file));
    picker.reload();
    assert_eq!(
        names(&picker),
        ["..", "alpha", "zeta", "other.txt", "space 中.bin"]
    );
    assert_eq!(picker.selected_name(), file.file_name());

    press(&mut picker, KeyCode::F(10));
    press(&mut picker, KeyCode::PageUp);
    for character in "*.BIN".chars() {
        press(&mut picker, KeyCode::Char(character));
    }
    press(&mut picker, KeyCode::Enter);
    assert_eq!(names(&picker), ["..", "alpha", "zeta", "space 中.bin"]);
    assert_eq!(picker.selected_name(), file.file_name());

    press(&mut picker, KeyCode::Home);
    press(&mut picker, KeyCode::Down);
    press(&mut picker, KeyCode::Enter);
    assert_eq!(picker.directory, path.join("alpha"));
    assert_eq!(names(&picker), ["..", "inside.bin"]);
    assert_eq!(picker.selected_name(), Some(OsStr::new("..")));
    press(&mut picker, KeyCode::Enter);
    assert_eq!(picker.selected_name(), Some(OsStr::new("alpha")));

    press(&mut picker, KeyCode::F(8));
    assert_eq!(names(&picker), ["..", "zeta", "alpha", "space 中.bin"]);
    assert!(matches!(press(&mut picker, KeyCode::Esc), Action::Close));
    picker.reload();
    assert_eq!(picker.selected_name(), Some(OsStr::new("alpha")));
    press(&mut picker, KeyCode::End);
    assert!(matches!(press(&mut picker, KeyCode::Enter), Action::Open(picked) if picked == file));
    assert_eq!(fs::read(&file).unwrap(), b"example");
}

#[test]
fn filename_masks_match_the_registered_set_and_exclusion_operators() {
    let root = tempfile::tempdir().unwrap();
    let directory = root.path();
    fs::create_dir(directory.join("keep-directory")).unwrap();
    let fixtures = [
        "!mask-keep.txt",
        "mask-0.txt",
        "mask-a.txt",
        "mask-ab.txt",
        "mask-b.txt",
        "mask-c.txt",
        "mask-d.txt",
        "mask-note.bin",
        "mask-{!ab}.txt",
        "mask-{a-c}.txt",
        "mask-{ab}.txt",
        "mask-{ab.txt",
        "mask-{c-a}.txt",
        "mask-{}.txt",
    ];
    let timestamps = fixtures.map(|name| {
        let path = directory.join(name);
        fs::write(&path, name).unwrap();
        fs::metadata(path).unwrap().modified().unwrap()
    });
    let mut picker = FilePicker::new(directory.into(), None);
    picker.reload();

    for (mask, expected) in [
        (
            "mask-?.txt",
            &[
                "mask-0.txt",
                "mask-a.txt",
                "mask-b.txt",
                "mask-c.txt",
                "mask-d.txt",
            ] as &[&str],
        ),
        ("mask-{AB}.txt", &["mask-a.txt", "mask-b.txt"]),
        (
            "mask-{A-C}.txt",
            &["mask-a.txt", "mask-b.txt", "mask-c.txt"],
        ),
        (
            "mask-{!ab}.txt",
            &["mask-0.txt", "mask-c.txt", "mask-d.txt"],
        ),
        (
            "!mask-?.txt",
            &[
                "!mask-keep.txt",
                "mask-ab.txt",
                "mask-note.bin",
                "mask-{!ab}.txt",
                "mask-{a-c}.txt",
                "mask-{ab.txt",
                "mask-{ab}.txt",
                "mask-{c-a}.txt",
                "mask-{}.txt",
            ],
        ),
        ("mask-{ab.txt", &[]),
        ("mask-{c-a}.txt", &[]),
        ("mask-{}.txt", &[]),
        ("!mask-{ab.txt", &fixtures),
        ("!", &fixtures),
    ] {
        press(&mut picker, KeyCode::F(10));
        press(&mut picker, KeyCode::PageUp);
        for character in mask.chars() {
            press(&mut picker, KeyCode::Char(character));
        }
        press(&mut picker, KeyCode::Enter);
        let mut visible = names(&picker);
        assert_eq!(&visible[..2], ["..", "keep-directory"]);
        let files = &mut visible[2..];
        files.sort_unstable();
        let mut expected = expected.to_vec();
        expected.sort_unstable();
        assert_eq!(files, expected, "mask {mask:?}");
    }

    for (name, timestamp) in fixtures.into_iter().zip(timestamps) {
        let path = directory.join(name);
        assert_eq!(fs::read_to_string(&path).unwrap(), name);
        assert_eq!(fs::metadata(path).unwrap().modified().unwrap(), timestamp);
    }
}

#[test]
fn file_help_runs_the_same_reload_and_protects_unavailable_history() {
    let root = tempfile::tempdir().unwrap();
    let file = root.path().join("selected.bin");
    fs::write(&file, b"selected").unwrap();
    let mut picker = FilePicker::new(root.path().into(), Some(&file));
    picker.reload();

    press(&mut picker, KeyCode::F(1));
    for _ in 0..7 {
        press(&mut picker, KeyCode::Down);
    }
    assert!(matches!(
        press(&mut picker, KeyCode::Char(' ')),
        Action::Continue
    ));
    assert!(picker.help.is_some());

    let mut terminal = Terminal::new(TestBackend::new(80, 25)).unwrap();
    terminal.draw(|frame| picker.render(frame)).unwrap();
    assert!(terminal.backend().buffer().content.chunks(80).any(|row| {
        row.iter()
            .map(|cell| cell.symbol())
            .collect::<String>()
            .contains("Open a file before using History")
    }));

    fs::write(root.path().join("arrived.bin"), b"new").unwrap();
    assert!(!names(&picker).contains(&"arrived.bin"));
    // Alt-F4 ReRead follows F10 Filter and Alt-F1 to Alt-F3.
    for _ in 0..5 {
        press(&mut picker, KeyCode::Down);
    }
    press(&mut picker, KeyCode::Char(' '));
    assert!(picker.help.is_none());
    assert!(names(&picker).contains(&"arrived.bin"));
    assert_eq!(picker.selected_name(), file.file_name());
    assert_eq!(fs::read(file).unwrap(), b"selected");
}

#[test]
fn large_directory_continues_a_mask_past_the_first_batch() {
    let root = tempfile::tempdir().unwrap();
    let path = root.path();
    let fixture_names: Vec<_> = (0..MAX_ENTRIES + 3)
        .map(|index| format!("{index:05}.bin"))
        .collect();
    for name in &fixture_names {
        fs::write(path.join(name), b"example").unwrap();
    }

    let mut picker = FilePicker::new(path.into(), None);
    picker.reload();
    assert_eq!(picker.entries.len(), MAX_ENTRIES + 1);
    let first_names: std::collections::HashSet<_> = names(&picker).into_iter().collect();
    let remaining: Vec<_> = fixture_names
        .iter()
        .filter(|name| !first_names.contains(name.as_str()))
        .map(String::as_str)
        .collect();
    assert_eq!(remaining.len(), 3);

    press(&mut picker, KeyCode::F(12));
    let mut next_names = names(&picker);
    assert_eq!(next_names.remove(0), "..");
    assert_eq!(next_names, remaining);

    picker.key(KeyEvent::new(KeyCode::F(4), KeyModifiers::ALT));
    press(&mut picker, KeyCode::F(1));
    // F12 More follows F2 to F10.
    for _ in 0..9 {
        press(&mut picker, KeyCode::Down);
    }
    press(&mut picker, KeyCode::Char(' '));
    assert!(picker.help.is_none());
    assert_eq!(&names(&picker)[1..], remaining);

    picker.key(KeyEvent::new(KeyCode::F(4), KeyModifiers::ALT));
    press(&mut picker, KeyCode::F(10));
    press(&mut picker, KeyCode::PageUp);
    let target = remaining[0];
    for character in target.chars() {
        press(&mut picker, KeyCode::Char(character));
    }
    press(&mut picker, KeyCode::Enter);
    assert_eq!(names(&picker), [".."]);
    let mut terminal = Terminal::new(TestBackend::new(80, 25)).unwrap();
    terminal.draw(|frame| picker.render(frame)).unwrap();
    let footer = |terminal: &Terminal<TestBackend>| {
        (0..80)
            .map(|x| terminal.backend().buffer()[(x, 21)].symbol())
            .collect::<String>()
    };
    assert!(footer(&terminal).contains("+ F12 More"));

    press(&mut picker, KeyCode::PageDown);
    assert_eq!(names(&picker), ["..", target]);
    assert_eq!(picker.selected_name(), Some(OsStr::new(target)));
    terminal.draw(|frame| picker.render(frame)).unwrap();
    assert!(footer(&terminal).contains(target));
    assert!(!footer(&terminal).contains("+ F12 More"));
    assert!(
        matches!(press(&mut picker, KeyCode::Enter), Action::Open(picked) if picked == path.join(target))
    );
    assert_eq!(fs::read(path.join(target)).unwrap(), b"example");
}

#[test]
fn file_picker_has_reference_frame_metadata_selection_and_filter_caret() {
    let root = tempfile::tempdir().unwrap();
    let path = root.path();
    let file = path.join("space name.asm");
    fs::write(&file, b"abc").unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(&file, fs::Permissions::from_mode(0o640)).unwrap();
    }
    let timestamp = UNIX_EPOCH + Duration::from_secs(1_776_428_430);
    fs::OpenOptions::new()
        .write(true)
        .open(&file)
        .unwrap()
        .set_modified(timestamp)
        .unwrap();
    let mut picker = FilePicker::new(path.into(), Some(&file));
    picker.reload();

    let mut terminal = Terminal::new(TestBackend::new(80, 25)).unwrap();
    terminal.draw(|frame| picker.render(frame)).unwrap();
    let buffer = terminal.backend().buffer();
    let row = |y| (0..80).map(|x| buffer[(x, y)].symbol()).collect::<String>();
    #[cfg(windows)]
    let (left, right, heading, mode) = (13, 66, "Attr", ".a..");
    #[cfg(unix)]
    let (left, right, heading, mode) = (10, 69, "Mode      ", "-rw-r-----");
    assert_eq!(buffer[(left, 3)].symbol(), "╔");
    assert_eq!(buffer[(right, 21)].symbol(), "╝");
    assert_eq!(buffer[(39, 21)].symbol(), "*");
    assert_eq!(buffer[(right, 2)].symbol(), "[");
    assert_eq!(buffer[(15, 5)].bg, Color::Black);
    assert_eq!(buffer[(15, 4)].bg, Color::Cyan);
    assert!(row(4).contains(&format!("│>UP---DIR<│{heading}│---Date---│--Time--")));
    let (date, time) = timestamp::columns(fs::metadata(&file).unwrap().modified().ok(), false);
    assert!(row(5).contains(&format!("space name.asm│         3│{mode}│{date}│{time}")));

    press(&mut picker, KeyCode::F(10));
    terminal.draw(|frame| picker.render(frame)).unwrap();
    assert_eq!(terminal.get_cursor_position().unwrap(), (21, 12).into());
    assert_eq!(terminal.backend().buffer()[(18, 11)].symbol(), "╔");
    assert_eq!(terminal.backend().buffer()[(20, 12)].symbol(), "*");
    assert_eq!(terminal.backend().buffer()[(21, 12)].symbol(), "░");
    press(&mut picker, KeyCode::F(1));
    terminal.draw(|frame| picker.render(frame)).unwrap();
    assert!(
        (5..75)
            .map(|x| terminal.backend().buffer()[(x, 5)].symbol())
            .collect::<String>()
            .contains("[GetStringPattern]")
    );
    press(&mut picker, KeyCode::Esc);
    terminal.draw(|frame| picker.render(frame)).unwrap();
    assert_eq!(terminal.get_cursor_position().unwrap(), (21, 12).into());
    press(&mut picker, KeyCode::Backspace);
    press(&mut picker, KeyCode::Char('z'));
    press(&mut picker, KeyCode::Esc);
    assert!(picker.filter_input.is_none());
    assert_eq!(picker.filter, "*");
    assert_eq!(picker.selected_name(), file.file_name());

    let mut narrow = Terminal::new(TestBackend::new(18, 4)).unwrap();
    narrow.draw(|frame| picker.render(frame)).unwrap();
}

#[test]
fn device_picker_help_keeps_the_draft_and_runs_the_active_write_check() {
    let root = tempfile::tempdir().unwrap();
    let file = root.path().join("stay.bin");
    fs::write(&file, b"unchanged bytes").unwrap();
    let mut picker = FilePicker::new(root.path().into(), Some(&file));
    picker.reload();
    let open = KeyEvent::new(KeyCode::F(3), KeyModifiers::ALT);
    let help = KeyEvent::new(KeyCode::Char('g'), KeyModifiers::CONTROL);
    let mut terminal = Terminal::new(TestBackend::new(100, 30)).unwrap();

    // Alt+F3 lists the devices; F3 there opens the typed path.
    picker.key(open);
    assert!(picker.devices.is_some());
    picker.error = None;
    picker.devices = Some(devices::List::new(Vec::new()));
    press(&mut picker, KeyCode::F(3));
    picker.device.as_mut().unwrap().paste(Ok("draft-device"));
    press(&mut picker, KeyCode::Left);
    terminal.draw(|frame| picker.render(frame)).unwrap();
    let before = terminal.backend().buffer().clone();
    let caret = terminal.get_cursor_position().unwrap();

    for shortcut in [KeyEvent::new(KeyCode::F(1), KeyModifiers::NONE), help] {
        picker.key(shortcut);
        assert!(!picker.device.as_ref().unwrap().has_caret());
        picker.device.as_mut().unwrap().paste(Ok("different"));
        assert!(matches!(
            press(&mut picker, KeyCode::F(3)),
            Action::Continue
        ));
        assert!(picker.device.is_some());
        press(&mut picker, KeyCode::Esc);
        assert!(picker.device.as_ref().unwrap().has_caret());
        terminal.draw(|frame| picker.render(frame)).unwrap();
        assert_eq!(terminal.backend().buffer(), &before);
        assert_eq!(terminal.get_cursor_position().unwrap(), caret);
    }
    press(&mut picker, KeyCode::Esc);
    assert!(picker.device.is_none() && picker.devices.is_some());
    press(&mut picker, KeyCode::Esc);
    assert!(picker.devices.is_none());
    assert_eq!(picker.selected_name(), file.file_name());

    for read_only in [false, true] {
        picker.read_only = read_only;
        picker.devices = Some(devices::List::new(Vec::new()));
        press(&mut picker, KeyCode::F(3));
        press(&mut picker, KeyCode::F(3));
        terminal.draw(|frame| picker.render(frame)).unwrap();
        let direct = terminal.backend().buffer().clone();
        press(&mut picker, KeyCode::Esc);
        press(&mut picker, KeyCode::F(3));
        picker.key(help);
        assert!(!picker.device.as_ref().unwrap().has_caret());
        assert!(matches!(
            press(&mut picker, KeyCode::Char(' ')),
            Action::Continue
        ));
        if read_only {
            assert!(!picker.device.as_ref().unwrap().has_caret());
            press(&mut picker, KeyCode::Esc);
        } else {
            assert!(picker.device.as_ref().unwrap().has_caret());
            terminal.draw(|frame| picker.render(frame)).unwrap();
            assert_eq!(terminal.backend().buffer(), &direct);
        }
        press(&mut picker, KeyCode::Esc);
        press(&mut picker, KeyCode::Esc);
        assert!(picker.devices.is_none());
        assert_eq!(picker.selected_name(), file.file_name());
    }
    assert_eq!(fs::read(file).unwrap(), b"unchanged bytes");
}

#[test]
fn failed_directory_lookup_keeps_the_current_listing() {
    let root = tempfile::tempdir().unwrap();
    let path = root.path();
    let directory = path.join("vanished");
    fs::create_dir(&directory).unwrap();
    let mut picker = FilePicker::new(path.into(), Some(&directory));
    picker.reload();
    fs::remove_dir(&directory).unwrap();
    assert!(matches!(
        press(&mut picker, KeyCode::Enter),
        Action::Continue
    ));
    assert!(picker.error.as_deref().unwrap().contains("vanished"));
    assert_eq!(picker.directory, path);
    assert_eq!(picker.selected_name(), Some(OsStr::new("vanished")));
    press(&mut picker, KeyCode::Esc);
    assert!(picker.error.is_none());
}

#[test]
fn wildcard_filter_matches_full_names_and_can_retry_a_star() {
    for (pattern, name, expect) in [
        ("*", "", true),
        ("a*b?d", "ababcD", true),
        ("*aaba", "aaaaba", true),
        ("*.BIN", "A.bin", true),
        ("a?c", "a中c", true),
        ("*.*", "file", false),
        ("*.", "file", false),
        ("*.txt", "last.TXT", true),
        ("a.*", "a.b.txt", true),
        ("?.txt", "ab.txt", false),
        ("a?.txt", "a.txt", false),
        ("*.txt;*.bin", "a.txt", false),
        ("*.txt,*.bin", "a.bin", false),
        ("*.txt *.bin", "a.txt", false),
        ("x*", "ax", false),
        ("*.bin", "thing.bin.tmp", false),
        ("?", "ab", false),
        ("a*b", "a", false),
    ] {
        assert_eq!(filter::matches(pattern, name), expect, "{pattern} {name}");
    }
}

#[test]
fn filename_mask_counts_source_characters_and_opens_the_native_name() {
    let root = tempfile::tempdir().unwrap();
    let directory = root.path();
    for name in ["İ.txt", "IX.txt", "中.txt"] {
        fs::write(directory.join(name), name.as_bytes()).unwrap();
    }
    fs::create_dir(directory.join("subdir")).unwrap();
    let dotted_i = directory.join("İ.txt");
    let before = fs::metadata(&dotted_i).unwrap().modified().unwrap();

    let mut picker = FilePicker::new(directory.into(), Some(&dotted_i));
    picker.reload();
    press(&mut picker, KeyCode::F(10));
    press(&mut picker, KeyCode::PageUp);
    for character in "?.txt".chars() {
        press(&mut picker, KeyCode::Char(character));
    }
    press(&mut picker, KeyCode::Enter);

    assert_eq!(names(&picker), ["..", "subdir", "İ.txt", "中.txt"]);
    assert_eq!(picker.selected_name(), dotted_i.file_name());
    assert!(matches!(press(&mut picker, KeyCode::Enter), Action::Open(path) if path == dotted_i));
    assert_eq!(fs::read(&dotted_i).unwrap(), "İ.txt".as_bytes());
    assert_eq!(fs::metadata(dotted_i).unwrap().modified().unwrap(), before);
}

#[test]
fn file_picker_keeps_the_reverse_direction_when_changing_sort_keys() {
    let root = tempfile::tempdir().unwrap();
    let fixtures: [(&str, u64, usize); 5] = [
        ("abc", 11, 8),
        ("a_", 9, 6),
        ("a.TXT", 0, 3),
        ("b.bin", 2, 1),
        (".note", 5, 2),
    ];
    for (name, seconds, len) in fixtures {
        let path = root.path().join(name);
        fs::write(&path, vec![0; len]).unwrap();
        fs::OpenOptions::new()
            .write(true)
            .open(path)
            .unwrap()
            .set_modified(UNIX_EPOCH + Duration::from_secs(1_750_000_000 + seconds))
            .unwrap();
    }
    for name in ["A-dir.txt", "Z-dir.bin"] {
        fs::create_dir(root.path().join(name)).unwrap();
    }

    let selected = root.path().join("b.bin");
    let mut picker = FilePicker::new(root.path().into(), Some(&selected));
    picker.reload();
    press(&mut picker, KeyCode::F(2));
    assert_eq!(
        names(&picker),
        [
            "..",
            "A-dir.txt",
            "Z-dir.bin",
            ".note",
            "a.TXT",
            "abc",
            "a_",
            "b.bin"
        ]
    );
    press(&mut picker, KeyCode::F(8));
    press(&mut picker, KeyCode::F(4));
    assert_eq!(
        names(&picker),
        [
            "..",
            "A-dir.txt",
            "Z-dir.bin",
            "a.TXT",
            ".note",
            "b.bin",
            "a_",
            "abc"
        ]
    );
    press(&mut picker, KeyCode::F(5));
    assert_eq!(
        names(&picker)[3..],
        ["a.TXT", "b.bin", ".note", "a_", "abc"]
    );
    press(&mut picker, KeyCode::F(6));
    assert_eq!(
        names(&picker),
        [
            "..",
            "Z-dir.bin",
            "A-dir.txt",
            "abc",
            "a_",
            "a.TXT",
            ".note",
            "b.bin"
        ]
    );
    press(&mut picker, KeyCode::F(7));
    let native_order = names(&picker)
        .into_iter()
        .map(str::to_owned)
        .collect::<Vec<_>>();
    press(&mut picker, KeyCode::F(8));
    assert_eq!(names(&picker), native_order);
    press(&mut picker, KeyCode::F(3));
    assert_eq!(
        names(&picker),
        [
            "..",
            "A-dir.txt",
            "Z-dir.bin",
            ".note",
            "a.TXT",
            "abc",
            "a_",
            "b.bin"
        ]
    );
    assert_eq!(picker.selected_name(), selected.file_name());
}

#[cfg(target_os = "linux")]
#[test]
fn file_picker_displays_and_opens_distinct_names_with_invalid_utf8() {
    use std::os::unix::ffi::OsStrExt;

    let root = tempfile::tempdir().unwrap();
    let first = OsStr::from_bytes(b"native-\xff.bin");
    let second = OsStr::from_bytes(b"native-\xfe.bin");
    let path = root.path().join(first);
    fs::write(&path, b"first").unwrap();
    fs::write(root.path().join(second), b"second").unwrap();
    let before = fs::metadata(&path).unwrap().modified().unwrap();
    let mut picker = FilePicker::new(root.path().into(), Some(&path));
    picker.reload();
    assert!(
        picker
            .entries
            .iter()
            .any(|entry| entry.name == first && entry.display == r"native-\xFF.bin")
    );
    assert!(
        picker
            .entries
            .iter()
            .any(|entry| entry.name == second && entry.display == r"native-\xFE.bin")
    );
    let Action::Open(opened) = press(&mut picker, KeyCode::Enter) else {
        panic!("selected native filename should open");
    };
    assert_eq!(opened, path);
    assert_eq!(fs::read(opened).unwrap(), b"first");
    assert_eq!(fs::metadata(path).unwrap().modified().unwrap(), before);
}

#[cfg(unix)]
#[test]
fn unix_file_picker_shows_modes_and_link_type_and_can_reveal_dotfiles() {
    use std::os::unix::fs::{PermissionsExt, symlink};

    let root = tempfile::tempdir().unwrap();
    let ordinary = root.path().join("ordinary");
    fs::write(&ordinary, b"x").unwrap();
    fs::set_permissions(&ordinary, fs::Permissions::from_mode(0o600)).unwrap();
    let hidden = root.path().join(".hidden");
    fs::write(&hidden, b"").unwrap();
    fs::set_permissions(&hidden, fs::Permissions::from_mode(0o644)).unwrap();
    let directory = root.path().join("directory");
    fs::create_dir(&directory).unwrap();
    fs::set_permissions(&directory, fs::Permissions::from_mode(0o750)).unwrap();
    let link = root.path().join("link");
    symlink(&directory, &link).unwrap();

    let mut picker = FilePicker::new(root.path().into(), Some(&link));
    picker.reload();
    assert_eq!(names(&picker), ["..", "directory", "link", "ordinary"]);
    assert_eq!(picker.selected_name(), link.file_name());
    let mut terminal = Terminal::new(TestBackend::new(80, 25)).unwrap();
    terminal.draw(|frame| picker.render(frame)).unwrap();
    let screen = |terminal: &Terminal<TestBackend>| {
        terminal
            .backend()
            .buffer()
            .content
            .chunks(80)
            .map(|cells| cells.iter().map(|cell| cell.symbol()).collect::<String>())
            .collect::<Vec<_>>()
            .join("\n")
    };
    let shown = screen(&terminal);
    assert!(shown.contains("/directory  │>SUB--DIR<│drwxr-x---│"));
    assert!(shown.contains("~link       │>SUB--DIR<│l"));
    assert!(shown.contains(" ordinary   │         1│-rw-------│"));
    assert!(!shown.contains(".hidden"));

    press(&mut picker, KeyCode::F(2));
    terminal.draw(|frame| picker.render(frame)).unwrap();
    assert!(screen(&terminal).contains(" .hidden    │         0│-rw-r--r--│"));
    assert_eq!(picker.selected_name(), link.file_name());
    press(&mut picker, KeyCode::Enter);
    assert_eq!(picker.directory, link);
}

#[cfg(unix)]
#[test]
fn unix_files_marks_ordinary_entries_and_displays_special_nodes_without_opening_them() {
    use std::os::unix::{
        fs::{PermissionsExt, symlink},
        net::UnixListener,
    };
    use std::process::Command;

    let root = tempfile::tempdir().unwrap();
    let dir = root.path();
    fs::create_dir(dir.join("docs")).unwrap();
    fs::write(dir.join("readme"), b"x").unwrap();
    fs::write(dir.join("run"), b"x").unwrap();
    fs::set_permissions(dir.join("run"), fs::Permissions::from_mode(0o755)).unwrap();
    symlink("readme", dir.join("readme-link")).unwrap();
    symlink("missing", dir.join("broken")).unwrap();
    symlink("docs", dir.join("docs-link")).unwrap();
    let socket = UnixListener::bind(dir.join("socket")).unwrap();
    assert!(
        Command::new("mkfifo")
            .arg(dir.join("fifo"))
            .status()
            .unwrap()
            .success()
    );

    let mut picker = FilePicker::new(dir.into(), Some(&dir.join("socket")));
    picker.reload();
    let prefix = |picker: &FilePicker, name| {
        let entry = picker
            .entries
            .iter()
            .find(|entry| entry.name == OsStr::new(name))
            .unwrap();
        entry.prefix(picker.file_markers(), picker.indent_files)
    };
    for (name, marker) in [
        ("docs", '/'),
        ("readme", ' '),
        ("run", '*'),
        ("readme-link", '@'),
        ("docs-link", '~'),
        ("broken", '!'),
        ("socket", '='),
        ("fifo", '|'),
    ] {
        assert_eq!(prefix(&picker, name), Some(marker));
    }
    let mut terminal = Terminal::new(TestBackend::new(80, 25)).unwrap();
    terminal.draw(|frame| picker.render(frame)).unwrap();
    let rows = terminal
        .backend()
        .buffer()
        .content
        .chunks(80)
        .map(|cells| cells.iter().map(|cell| cell.symbol()).collect::<String>())
        .collect::<Vec<_>>()
        .join("\n");
    for (name, mode) in [("=socket", "s"), ("|fifo", "p"), ("!broken", "l")] {
        assert!(
            rows.lines()
                .any(|row| row.contains(name) && row.contains(&format!("│{mode}")))
        );
        picker.reorder(Some(OsStr::new(&name[1..])));
        assert!(matches!(picker.open_selected(), Action::Continue));
        assert!(picker.error.is_some());
    }
    picker.reorder(Some(OsStr::new("readme")));
    assert!(matches!(picker.open_selected(), Action::Open(path) if path == dir.join("readme")));
    picker.layout.wide = false;
    picker.reorder(None);
    assert_eq!(prefix(&picker, "docs"), None);
    assert!(!names(&picker).contains(&"socket"));
    picker.layout.wide = true;
    picker.load_directory(dir.join("docs"), None);
    fs::write(dir.join("docs/readme"), b"x").unwrap();
    picker.reload();
    assert_eq!(prefix(&picker, "readme"), None);
    drop(socket);
}

#[cfg(windows)]
#[test]
fn windows_file_picker_uses_the_read_only_and_archive_flags() {
    let root = tempfile::tempdir().unwrap();
    let file = root.path().join("file.bin");
    fs::write(&file, b"x").unwrap();
    let ordinary = fs::metadata(&file).unwrap().permissions();
    let mut read_only = ordinary.clone();
    read_only.set_readonly(true);
    fs::set_permissions(&file, read_only).unwrap();
    let flags = attributes::cells(&fs::metadata(&file).unwrap());
    fs::set_permissions(&file, ordinary).unwrap();
    assert_eq!(flags, ['r', 'a', '.', '.']);
}

#[test]
fn mouse_selects_scrolls_opens_and_isolates_the_filter() {
    use ratatui::crossterm::event::{MouseButton::Left, MouseEventKind::*};

    let root = tempfile::tempdir().unwrap();
    let directory = root.path().join("directory");
    fs::create_dir(&directory).unwrap();
    fs::write(directory.join("inside.bin"), b"abc").unwrap();
    fs::write(root.path().join("ordinary.bin"), b"other").unwrap();
    let mut picker = FilePicker::new(root.path().into(), None);
    picker.reload();
    let mut terminal = Terminal::new(TestBackend::new(80, 25)).unwrap();
    terminal.draw(|frame| picker.render(frame)).unwrap();

    let event = |kind, x, y| MouseEvent {
        kind,
        column: x,
        row: y,
        modifiers: KeyModifiers::NONE,
    };
    let now = Instant::now();
    assert!(picker.mouse(event(Down(Left), 25, 15), now).is_none());
    assert!(matches!(
        picker.mouse(event(ScrollDown, 25, 5), now),
        Some(Action::Continue)
    ));
    assert_eq!(picker.selected_name(), Some(OsStr::new("directory")));
    press(&mut picker, KeyCode::F(10));
    terminal.draw(|frame| picker.render(frame)).unwrap();
    assert!(picker.mouse(event(Down(Left), 25, 6), now).is_none());
    assert!(picker.mouse(event(Down(Left), 61, 10), now).is_none());
    assert!(matches!(
        picker.mouse(event(Up(Left), 61, 10), now),
        Some(Action::Continue)
    ));
    assert!(picker.filter_input.is_none());
    assert_eq!(picker.directory, root.path());

    terminal.draw(|frame| picker.render(frame)).unwrap();
    for _ in 0..2 {
        assert!(matches!(
            picker.mouse(event(Down(Left), 25, 5), now),
            Some(Action::Continue)
        ));
        picker.mouse(event(Up(Left), 25, 5), now);
    }
    assert_eq!(picker.directory, directory);
    assert_eq!(picker.selected_name(), Some(OsStr::new("..")));
    terminal.draw(|frame| picker.render(frame)).unwrap();
    assert!(matches!(
        picker.mouse(event(Down(Left), 25, 5), now),
        Some(Action::Continue)
    ));
    assert!(picker.mouse(event(Up(Left), 25, 5), now).is_none());
    assert_eq!(picker.selected_name(), Some(OsStr::new("inside.bin")));
}

pub(in crate::terminal) fn record_inventory(output: &mut String) {
    use crate::terminal::tests::dialog_inventory::{
        help_binding_index, observe_frame, record_modified_help, resize, select_help_binding,
    };

    let root = tempfile::tempdir().unwrap();
    let file = root.path().join("candidate.bin");
    fs::write(&file, b"fixture").unwrap();
    let mut picker = FilePicker::new(root.path().into(), Some(&file));
    picker.reload();

    let frame = observe_frame(output, "Files at startup", "H15", 1, |frame| {
        picker.render(frame);
    });
    assert!(frame.contains("candidate.bin"));

    let store = KeyEvent::new(KeyCode::F(3), KeyModifiers::CONTROL);
    let recall = KeyEvent::new(KeyCode::F(4), KeyModifiers::CONTROL);
    let help = KeyEvent::new(KeyCode::Char('g'), KeyModifiers::CONTROL);
    picker.key(help);
    let context = "Files Help shortcuts with empty path slots";
    resize::check(context, |frame| picker.render(frame));
    let active = picker.help.as_ref().unwrap();
    record_modified_help(output, context, "H15", active);
    let index = help_binding_index(active, recall);
    select_help_binding(index, |code| {
        press(&mut picker, code);
    });
    assert!(picker.help.is_some(), "an empty slot must stay unavailable");
    assert_eq!(picker.directory, root.path());

    // Compare the same path slot through the physical chord and runnable Help.
    let mut direct = FilePicker::new(root.path().into(), Some(&file));
    direct.reload();
    direct.key(store);
    let index = help_binding_index(picker.help.as_ref().unwrap(), store);
    select_help_binding(index, |code| {
        press(&mut picker, code);
    });
    assert!(picker.stored_paths[1].is_some());
    assert_eq!(picker.stored_paths[1], direct.stored_paths[1]);

    let child = root.path().join("child");
    fs::create_dir(&child).unwrap();
    for picker in [&mut direct, &mut picker] {
        picker.load_directory(child.clone(), None);
    }
    picker.key(help);
    let context = "Files Help shortcuts with a stored path";
    resize::check(context, |frame| picker.render(frame));
    let active = picker.help.as_ref().unwrap();
    record_modified_help(output, context, "H15", active);
    let index = help_binding_index(active, recall);
    select_help_binding(index, |code| {
        press(&mut picker, code);
    });
    direct.key(recall);
    assert_eq!(picker.directory, direct.directory);
    assert_eq!(picker.selected_name(), direct.selected_name());
    assert_eq!(picker.selected_name(), Some(OsStr::new("..")));

    picker.history_available = true;
    observe_frame(output, "Files from an open document", "H15", 1, |frame| {
        picker.render(frame);
    });

    let mut editor = crate::terminal::ui_for_picked_file(FileSource::open(&file).unwrap(), true);
    editor.key(KeyEvent::new(KeyCode::F(1), KeyModifiers::NONE));
    editor.key(KeyEvent::new(KeyCode::Char('i'), KeyModifiers::NONE));
    editor.open_file_information(None);
    let information = observe_frame(output, "File information", "H15", 0, |frame| {
        editor.render(frame);
    });
    assert!(information.contains("File size     7 bytes"));

    // The host list varies; the inventory records a generated one.
    let device_list = || {
        Some(devices::List::new(vec![devices::Device {
            label: "disk0".into(),
            path: PathBuf::from("/dev/disk0"),
        }]))
    };
    picker.key(KeyEvent::new(KeyCode::F(3), KeyModifiers::ALT));
    assert!(picker.devices.is_some());
    picker.error = None;
    picker.devices = device_list();
    let list = observe_frame(output, "Devices", "H15", 1, |frame| {
        picker.render(frame);
    });
    assert!(list.contains(" Devices ") && list.contains("disk0"));
    press(&mut picker, KeyCode::F(3));
    let device = observe_frame(output, "Device path entry", "H10, H15", 1, |frame| {
        picker.render(frame);
    });
    assert!(device.contains("Path  "));
    press(&mut picker, KeyCode::F(1));
    let device_help = observe_frame(output, "Device path Help", "H10, H15", 1, |frame| {
        picker.render(frame);
    });
    assert!(device_help.contains("[Device path]"));
    assert!(device_help.contains("Check write access before review"));
    press(&mut picker, KeyCode::Esc);
    press(&mut picker, KeyCode::Esc);
    press(&mut picker, KeyCode::Esc);
    assert!(picker.devices.is_none());
    picker.read_only = true;
    picker.devices = device_list();
    press(&mut picker, KeyCode::F(3));
    let device = observe_frame(
        output,
        "Read-only device path entry",
        "H10, H15",
        1,
        |frame| {
            picker.render(frame);
        },
    );
    assert!(device.contains("Path  "));
    press(&mut picker, KeyCode::Esc);
    press(&mut picker, KeyCode::Esc);

    press(&mut picker, KeyCode::F(10));
    assert!(picker.filter_input.as_ref().unwrap().has_caret());
    observe_frame(output, "Filename mask", "H10, H15", 1, |frame| {
        picker.render(frame);
    });
    press(&mut picker, KeyCode::PageUp);
    for character in "*.bin".chars() {
        press(&mut picker, KeyCode::Char(character));
    }
    press(&mut picker, KeyCode::Enter);
    assert_eq!(picker.filter, "*.bin");

    press(&mut picker, KeyCode::F(10));
    press(&mut picker, KeyCode::PageDown);
    assert!(!picker.filter_input.as_ref().unwrap().has_caret());
    assert!(
        observe_frame(output, "Filename mask history", "H10, H15", 1, |frame| {
            picker.render(frame);
        })
        .contains("History")
    );
}

/// The text of a bar row and its HIEW console attributes as runs, such as
/// `0-1:07 2-7:30`: 07h for a key number, 30h for a caption that acts and
/// 37h for a blank or inactive one.
pub(in crate::terminal) fn bar_row(
    buffer: &ratatui::buffer::Buffer,
    y: u16,
    width: u16,
) -> (String, String) {
    let attribute = |x| {
        let cell = &buffer[(x, y)];
        match (cell.fg, cell.bg) {
            (Color::Gray, Color::Black) => 0x07,
            (Color::Black, Color::Cyan) => 0x30,
            (Color::Gray, Color::Cyan) => 0x37,
            colors => panic!("unexpected bar colors {colors:?} at {x},{y}"),
        }
    };
    let text = (0..width).map(|x| buffer[(x, y)].symbol()).collect();
    let mut runs = Vec::new();
    let mut start = 0;
    for x in 1..=width {
        if x == width || attribute(x) != attribute(start) {
            runs.push(format!("{start}-{}:{:02X}", x - 1, attribute(start)));
            start = x;
        }
    }
    (text, runs.join(" "))
}

fn render_bar(picker: &mut FilePicker, width: u16, height: u16) -> (String, String) {
    let mut terminal = Terminal::new(TestBackend::new(width, height)).unwrap();
    terminal.draw(|frame| picker.render(frame)).unwrap();
    bar_row(terminal.backend().buffer(), height - 1, width)
}

/// The caption of each slot and its attribute. At 100 columns hiewbie
/// spreads the slots over the whole row, where HIEW leaves four cells.
pub(in crate::terminal) fn bar_slots(text: &str, runs: &str) -> Vec<(String, String)> {
    let cells: Vec<char> = text.chars().collect();
    let runs: Vec<_> = runs
        .split(' ')
        .map(|run| {
            let (range, attribute) = run.split_once(':').unwrap();
            let (start, end) = range.split_once('-').unwrap();
            (
                start.parse::<usize>().unwrap(),
                end.parse::<usize>().unwrap(),
                attribute.to_owned(),
            )
        })
        .collect();
    runs.chunks(2)
        .filter(|pair| pair.len() == 2)
        .map(|pair| {
            let (start, end, attribute) = &pair[1];
            (
                cells[*start..=*end]
                    .iter()
                    .collect::<String>()
                    .trim()
                    .to_owned(),
                attribute.clone(),
            )
        })
        .collect()
}

/// FK-30: the Ctrl and Alt layers of HIEW 8.63's Files bar, measured at
/// 80x25 and 100x35, with the recall slots inactive until a store. Shift
/// shows a blank bar.
#[test]
fn fk_30_held_ctrl_and_alt_show_hiew_files_layers_at_80x25_and_100x35() {
    let root = tempfile::tempdir().unwrap();
    let mut picker = FilePicker::new(root.path().into(), None);
    picker.reload();
    let ctrl_80 =
        " 1Store  2recal0 3Store  4recal1 5Store  6recal2 7Store  8recal3 9StaOn 10Home  ";
    let alt_80 = " 1Drive  2Drive  3Device 4ReRead 5Info   6SizeKb 7Archiv 8Bytes  9ArgOn 10      ";
    let slots = |text: &str, runs: &str| bar_slots(text, runs);
    let empty_slots = "0-1:07 2-7:30 8-9:07 10-15:37 16-17:07 18-23:30 24-25:07 26-31:37 \
        32-33:07 34-39:30 40-41:07 42-47:37 48-49:07 50-55:30 56-57:07 58-63:37 64-65:07 \
        66-71:30 72-73:07 74-79:30";
    // F5, F7, F8 and F9 are hiewbie's own keys. HIEW leaves them blank. F9 is
    // inactive because this command line has no start options.
    let alt = "0-1:07 2-7:30 8-9:07 10-15:30 16-17:07 18-23:30 24-25:07 26-31:30 32-33:07 \
        34-39:30 40-41:07 42-47:30 48-49:07 50-55:30 56-57:07 58-63:30 64-65:07 66-71:37 \
        72-73:07 74-79:37";

    let wide = |text: &str, runs: &str| {
        let mut slots = slots(text, runs);
        slots.extend([("".into(), "37".into()), ("".into(), "37".into())]);
        slots
    };

    picker.held.hold(KeyModifiers::CONTROL);
    assert_eq!(
        render_bar(&mut picker, 80, 25),
        (ctrl_80.into(), empty_slots.into())
    );
    let (text, runs) = render_bar(&mut picker, 100, 35);
    assert_eq!(slots(&text, &runs), wide(ctrl_80, empty_slots));
    picker.key(KeyEvent::new(KeyCode::F(1), KeyModifiers::CONTROL));
    let (_, stored) = render_bar(&mut picker, 80, 25);
    assert!(
        stored.starts_with("0-1:07 2-7:30 8-9:07 10-15:30 16-17:07"),
        "{stored}"
    );
    picker.key(KeyEvent::new(KeyCode::F(9), KeyModifiers::CONTROL));
    assert!(
        render_bar(&mut picker, 80, 25)
            .0
            .contains(" 9StaOff10Home  ")
    );

    picker.held.hold(KeyModifiers::ALT);
    assert_eq!(render_bar(&mut picker, 80, 25), (alt_80.into(), alt.into()));
    let (text, runs) = render_bar(&mut picker, 100, 35);
    assert_eq!(slots(&text, &runs), wide(alt_80, alt));

    picker.held.hold(KeyModifiers::SHIFT);
    let (text, runs) = render_bar(&mut picker, 80, 25);
    assert_eq!(
        text,
        " 1       2       3       4       5       6       7       8       9      10      "
    );
    assert!(!runs.contains(":30"), "{runs}");

    picker.held.hold(KeyModifiers::NONE);
    assert!(
        render_bar(&mut picker, 80, 25)
            .0
            .starts_with(" 1Help   2Hidden 3byName")
    );
}

/// FK-60: Alt+F9 needs start options on the command line. Its label is the name
/// of the state that the next press gives, as Ctrl+F9 has it.
#[test]
fn alt_f9_switches_the_start_options_only_when_the_command_line_has_them() {
    let root = tempfile::tempdir().unwrap();
    let mut picker = FilePicker::new(root.path().into(), None);
    picker.reload();
    picker.held.hold(KeyModifiers::ALT);
    let alt_f9 = KeyEvent::new(KeyCode::F(9), KeyModifiers::ALT);
    picker.key(alt_f9);
    assert!(!picker.reuses_options());
    assert!(render_bar(&mut picker, 80, 25).0.contains(" 9ArgOn 10"));

    picker.start_options = true;
    let (text, runs) = render_bar(&mut picker, 80, 25);
    assert!(text.contains(" 9ArgOn 10"), "{text}");
    assert!(runs.contains("66-71:30"), "{runs}");
    picker.key(alt_f9);
    assert!(picker.reuses_options());
    assert!(!picker.keeps_state(), "Ctrl+F9 is another switch");
    assert!(render_bar(&mut picker, 80, 25).0.contains(" 9ArgOff10"));
    picker.key(alt_f9);
    assert!(!picker.reuses_options());
    assert!(render_bar(&mut picker, 80, 25).0.contains(" 9ArgOn 10"));
}

/// #920: HIEW 8.63 shows the Ctrl layer of the Files bar while Ctrl+Shift
/// is held and the Alt layer for Alt+Shift, at 80x25 and 100x35. A function
/// key runs that layer's command: Alt+Shift+F6 switches SizeKb as Alt+F6.
#[test]
fn held_pairs_show_and_run_the_ctrl_and_alt_files_layers_like_hiew() {
    let root = tempfile::tempdir().unwrap();
    let mut picker = FilePicker::new(root.path().into(), None);
    picker.reload();
    let ctrl_80 =
        " 1Store  2recal0 3Store  4recal1 5Store  6recal2 7Store  8recal3 9StaOn 10Home  ";
    let alt_80 = " 1Drive  2Drive  3Device 4ReRead 5Info   6SizeKb 7Archiv 8Bytes  9ArgOn 10      ";
    let ctrl_runs = "0-1:07 2-7:30 8-9:07 10-15:37 16-17:07 18-23:30 24-25:07 26-31:37 \
        32-33:07 34-39:30 40-41:07 42-47:37 48-49:07 50-55:30 56-57:07 58-63:37 64-65:07 \
        66-71:30 72-73:07 74-79:30";
    // F5, F7, F8 and F9 are hiewbie's own keys. HIEW leaves them blank. F9 is
    // inactive because this command line has no start options.
    let alt_runs = "0-1:07 2-7:30 8-9:07 10-15:30 16-17:07 18-23:30 24-25:07 26-31:30 32-33:07 \
        34-39:30 40-41:07 42-47:30 48-49:07 50-55:30 56-57:07 58-63:30 64-65:07 66-71:37 \
        72-73:07 74-79:37";
    let wide = |text: &str, runs: &str| {
        let mut slots = bar_slots(text, runs);
        slots.extend([("".into(), "37".into()), ("".into(), "37".into())]);
        slots
    };
    for (held, text, runs) in [
        (
            KeyModifiers::CONTROL | KeyModifiers::SHIFT,
            ctrl_80,
            ctrl_runs,
        ),
        (KeyModifiers::ALT | KeyModifiers::SHIFT, alt_80, alt_runs),
    ] {
        picker.held.hold(held);
        assert_eq!(render_bar(&mut picker, 80, 25), (text.into(), runs.into()));
        let (wide_text, wide_runs) = render_bar(&mut picker, 100, 35);
        assert_eq!(bar_slots(&wide_text, &wide_runs), wide(text, runs));
    }

    assert!(!picker.size_in_units);
    let key = picker.held.key(KeyEvent::new(
        KeyCode::F(6),
        KeyModifiers::ALT | KeyModifiers::SHIFT,
    ));
    picker.key(key);
    assert!(picker.size_in_units);
    // Without the held pair the chord keeps its own modifiers.
    picker.held.hold(KeyModifiers::NONE);
    let key = picker.held.key(KeyEvent::new(
        KeyCode::F(6),
        KeyModifiers::ALT | KeyModifiers::SHIFT,
    ));
    assert_eq!(key.modifiers, KeyModifiers::ALT | KeyModifiers::SHIFT);
}

/// #920: HIEW 8.63 draws its Ctrl+Alt panel over Files too, at 8,9 62x10 on
/// 80x25 and 13,19 on 100x35, with a blank bar. Hiewbie draws its own
/// information panel there (FK-47).
#[test]
fn held_ctrl_and_alt_show_the_information_panel_over_files_like_hiew() {
    let root = tempfile::tempdir().unwrap();
    let file = root.path().join("fixture.bin");
    fs::write(&file, [0x41; 0x400]).unwrap();
    let mut editor = crate::terminal::ui_for_picked_file(FileSource::open(&file).unwrap(), true);
    let mut picker = FilePicker::new(root.path().into(), None);
    picker.reload();
    let title = concat!(" hiewbie ", env!("CARGO_PKG_VERSION"), " ");
    for (width, height, top, left) in [(80, 25, 8, 9), (100, 35, 13, 19)] {
        let row = |cells: &ratatui::buffer::Buffer, y: u16| -> String {
            (left..left + 62).map(|x| cells[(x, y)].symbol()).collect()
        };
        for (held, shown) in [
            (KeyModifiers::CONTROL | KeyModifiers::ALT, true),
            (KeyModifiers::CONTROL, false),
        ] {
            picker.held.hold(held);
            let mut terminal = Terminal::new(TestBackend::new(width, height)).unwrap();
            terminal
                .draw(|frame| picker.render_over(frame, Some(&mut editor)))
                .unwrap();
            let cells = terminal.backend().buffer();
            let top_row = row(cells, top);
            assert_eq!(top_row.contains(title), shown, "{top_row}");
            if !shown {
                continue;
            }
            assert!(
                top_row.starts_with('╔') && top_row.ends_with('╗'),
                "{top_row}"
            );
            let bottom = row(cells, top + 9);
            assert!(bottom.starts_with('╚') && bottom.ends_with('╝'), "{bottom}");
            let rows: Vec<_> = (top + 1..top + 9).map(|y| row(cells, y)).collect();
            assert!(
                rows.iter().any(|row| row
                    .trim_start_matches('║')
                    .trim_start()
                    .starts_with("File: ")),
                "{rows:#?}"
            );
            let (bar, runs) = bar_row(cells, height - 1, width);
            assert!(
                bar.chars().all(|ch| ch.is_ascii_digit() || ch == ' '),
                "{bar}"
            );
            assert!(!runs.contains(":30"), "{runs}");
        }
    }
}

/// FK-30: Store keeps the directory, a recall and Home open the directory
/// at its first row as HIEW does, and nothing on disk changes.
#[test]
fn fk_30_store_recall_and_home_open_directories_at_the_first_row() {
    let root = tempfile::tempdir().unwrap();
    let home = root.path().join("work");
    let deep = home.join("sub").join("deep");
    fs::create_dir_all(&deep).unwrap();
    fs::write(deep.join("leaf.bin"), b"leaf").unwrap();
    fs::write(home.join("top.bin"), b"top").unwrap();
    let mut picker = FilePicker::new(home.clone(), None);
    picker.reload();
    let ctrl = |code| KeyEvent::new(code, KeyModifiers::CONTROL);

    picker.load_directory(deep.clone(), Some(OsStr::new("leaf.bin")));
    assert_eq!(picker.selected_name(), Some(OsStr::new("leaf.bin")));
    picker.key(ctrl(KeyCode::F(5)));
    assert_eq!(picker.stored_paths[2].as_deref(), Some(deep.as_path()));
    picker.key(ctrl(KeyCode::F(10)));
    assert_eq!(picker.directory, home);
    assert_eq!(picker.selected_name(), Some(OsStr::new("..")));
    assert!(matches!(
        modal_keys::action(&picker.path_bindings(), ctrl(KeyCode::F(2))),
        Some(Err("This path slot is empty"))
    ));
    picker.key(ctrl(KeyCode::F(6)));
    assert_eq!(picker.directory, deep);
    assert_eq!(picker.selected_name(), Some(OsStr::new("..")));

    assert!(!picker.keeps_state());
    picker.key(ctrl(KeyCode::F(9)));
    assert!(picker.keeps_state());
    picker.key(ctrl(KeyCode::F(9)));
    assert!(!picker.keeps_state());
    assert_eq!(fs::read(deep.join("leaf.bin")).unwrap(), b"leaf");
    assert_eq!(fs::read(home.join("top.bin")).unwrap(), b"top");
}

/// FK-31: the size strings that HIEW 8.63 showed for the measured sizes.
#[test]
fn fk_31_sizes_in_units_match_the_measured_hiew_strings() {
    for (size, bytes, units) in [
        (0, "0", "0 K"),
        (1, "1", "0,000 K"),
        (64, "64", "0,062 K"),
        (1023, "1023", "0,999 K"),
        (1025, "1025", "1,000 K"),
        (1535, "1535", "1,499 K"),
        (1536, "1536", "1,500 K"),
        (102_399, "102399", "99,999 K"),
        (999_999, "999999", "976,561 K"),
        (1_048_575, "1048575", "1023,999 K"),
        (1_048_576, "1048576", "1,000 M"),
        (1_503_232, "1503232", "1,433 M"),
        (9_999_999, "9999999", "9,536 M"),
        (1_073_741_823, "1073741823", "1023,999 M"),
        (1_073_741_824, "1073741824", "1,000 G"),
        (2_147_483_648, "2147483648", "2,000 G"),
        (4_294_967_295, "4294967295", "3,999 G"),
        (4_294_967_296, "4,000 G", "4,000 G"),
        (5_000_000_000, "4,656 G", "4,656 G"),
        (9_999_999_999, "9,312 G", "9,312 G"),
        (10_995_116_277_760, "10,000 T", "10,000 T"),
        // Not measured: the largest size still fits the ten cells.
        (u64::MAX, "15,999 E", "15,999 E"),
    ] {
        assert_eq!(size_cell(size, false), bytes, "{size} in bytes");
        assert_eq!(size_cell(size, true), units, "{size} in units");
        assert!(units.len() <= usize::from(SIZE_WIDTH));
    }
}

/// FK-31: Alt+F6 switches the column to units in the same cells at 80x25
/// and 100x35, keeps the size order and lasts until the next press.
#[test]
fn fk_31_alt_f6_shows_sizes_in_hiew_units_at_80x25_and_100x35() {
    let root = tempfile::tempdir().unwrap();
    for (name, size) in [("n02.bin", 1023), ("n05.bin", 1535), ("fixture.bin", 1025)] {
        fs::write(root.path().join(name), vec![7; size]).unwrap();
    }
    let mut picker = FilePicker::new(root.path().into(), None);
    picker.reload();
    picker.key(KeyEvent::new(KeyCode::F(6), KeyModifiers::NONE));
    for (width, height) in [(80, 25), (100, 35)] {
        let mut terminal = Terminal::new(TestBackend::new(width, height)).unwrap();
        picker.size_in_units = false;
        terminal.draw(|frame| picker.render(frame)).unwrap();
        let row = |terminal: &Terminal<TestBackend>, y: u16| {
            (0..width)
                .map(|x| terminal.backend().buffer()[(x, y)].symbol())
                .collect::<String>()
        };
        assert!(row(&terminal, 5).contains("│      1023│"));
        picker.key(KeyEvent::new(KeyCode::F(6), KeyModifiers::ALT));
        terminal.draw(|frame| picker.render(frame)).unwrap();
        assert!(
            row(&terminal, 5).contains("n02.bin     │   0,999 K│"),
            "{}",
            row(&terminal, 5)
        );
        assert!(row(&terminal, 6).contains("fixture.bin │   1,000 K│"));
        assert!(row(&terminal, 7).contains("n05.bin     │   1,499 K│"));
    }
    assert!(picker.size_in_units);
    let fixture = root.path().join("fixture.bin");
    assert_eq!(fs::read(fixture).unwrap(), vec![7; 1025]);
}

/// #947. HIEW uses the separator cell for the marker, even on a directory.
/// A Unix mode needs six more cells than the Windows DOS attributes.
#[test]
fn files_keep_four_columns_on_each_side_and_mark_only_cut_names() {
    let extra = attributes::WIDTH as u16 - 4;
    for (width, height) in [(80, 25), (100, 35), (132, 43), (160, 50), (200, 50)] {
        let limit = width - 48 - extra;
        for length in [limit - 1, limit, 41] {
            let root = tempfile::tempdir().unwrap();
            let leaf = "a".repeat(usize::from(length - 1));
            let file = root.path().join(format!("f{leaf}"));
            let folder = root.path().join(format!("d{leaf}"));
            fs::create_dir(&folder).unwrap();
            fs::write(&file, b"example").unwrap();
            let mut picker = FilePicker::new(root.path().into(), Some(&file));
            picker.reload();
            let mut terminal = Terminal::new(TestBackend::new(width, height)).unwrap();
            terminal.draw(|frame| picker.render(frame)).unwrap();
            let cells = terminal.backend().buffer();
            let shown = (length + 1).min(limit);
            let frame_width = shown + 40 + extra;
            let left = (width - frame_width) / 2;
            assert_eq!(cells[(left, 3)].symbol(), "╔", "{width} {length}");
            assert_eq!(cells[(left + frame_width - 1, 3)].symbol(), "╗");
            let edge = left + 2 + shown;
            for (row, prefix, first, style) in [
                (5, std::path::MAIN_SEPARATOR_STR, "d", BODY),
                (6, " ", "f", FOCUSED_ROW),
            ] {
                assert_eq!(cells[(left + 2, row)].symbol(), prefix);
                assert_eq!(cells[(left + 3, row)].symbol(), first);
                assert_eq!(cells[(edge - 1, row)].symbol(), "a");
                let marker = if length + 1 > limit { "►" } else { "│" };
                assert_eq!(cells[(edge, row)].symbol(), marker);
                assert_eq!(cells[(edge, row)].fg, style.fg.unwrap());
                assert_eq!(cells[(edge, row)].bg, style.bg.unwrap());
                assert_eq!(cells[(edge + 11, row)].symbol(), "│");
            }
            assert!(
                matches!(press(&mut picker, KeyCode::Enter), Action::Open(path) if path == file)
            );
            press(&mut picker, KeyCode::Up);
            press(&mut picker, KeyCode::Enter);
            assert_eq!(picker.directory, folder);
            assert_eq!(fs::read(file).unwrap(), b"example");
        }
    }
}

#[test]
fn a_double_width_character_at_the_files_boundary_never_overwrites_the_separator() {
    let root = tempfile::tempdir().unwrap();
    let width = 80 - 44 - attributes::WIDTH;
    for (count, marker, last) in [(width - 2, "│", "中"), (width - 1, "►", "a")] {
        let name = format!("{}中", "a".repeat(count));
        let file = root.path().join(&name);
        fs::write(&file, b"example").unwrap();
        let mut picker = FilePicker::new(root.path().into(), Some(&file));
        picker.reload();
        let mut terminal = Terminal::new(TestBackend::new(80, 25)).unwrap();
        terminal.draw(|frame| picker.render(frame)).unwrap();
        let cells = terminal.backend().buffer();
        let edge = 6 + width as u16;
        assert_eq!(cells[(edge - 2, 5)].symbol(), last);
        assert_eq!(cells[(edge, 5)].symbol(), marker);
        assert!(matches!(press(&mut picker, KeyCode::Enter), Action::Open(path) if path == file));
        fs::remove_file(file).unwrap();
    }
}

/// FK-33: the caption keeps one border cell on each side, centers a name
/// that fits and shows the end of one that does not, at 80x25 and 100x35.
#[test]
fn fk_33_a_long_directory_caption_shows_its_end_at_80x25_and_100x35() {
    let root = tempfile::tempdir().unwrap();
    let mut long = root.path().to_path_buf();
    for (level, letters) in ["bcdef", "cdefg", "defgh", "efghi", "fghij", "ghijk"]
        .iter()
        .enumerate()
    {
        long.push(format!("d{:02}_{letters}", level + 1));
    }
    fs::create_dir_all(&long).unwrap();
    for (directory, width, height) in [
        // The filesystem root has a short name on every host.
        (
            root.path().ancestors().last().unwrap().to_path_buf(),
            80,
            25,
        ),
        (long.clone(), 80, 25),
        (long.clone(), 100, 35),
    ] {
        let mut picker = FilePicker::new(directory.clone(), None);
        picker.reload();
        let mut terminal = Terminal::new(TestBackend::new(width, height)).unwrap();
        terminal.draw(|frame| picker.render(frame)).unwrap();
        let buffer = terminal.backend().buffer();
        let row: Vec<_> = (0..width).map(|x| buffer[(x, 3)].symbol()).collect();
        let left = row.iter().position(|cell| *cell == "╔").unwrap();
        let right = row.iter().position(|cell| *cell == "╗").unwrap();
        let inner = right - left - 1;
        let name = escaped_native_name(directory.as_os_str());
        let shown: String = name
            .chars()
            .skip(name.chars().count().saturating_sub(inner - 2))
            .collect();
        let fill = inner - shown.chars().count();
        let expected = format!(
            "{}{shown}{}",
            "═".repeat(fill / 2),
            "═".repeat(fill - fill / 2)
        );
        assert_eq!(row[left + 1..right].concat(), expected);
        assert!(row[left + 1].starts_with('═') && row[right - 1].starts_with('═'));
        if directory == long {
            assert!(shown.ends_with("d06_ghijk") && shown.len() < name.len());
        }
        assert_eq!(
            buffer[(u16::try_from(left).unwrap() + 2, 3)].bg,
            Color::Cyan
        );
    }
}

/// HIEW 8.63: F1 in Files opens Help at 3,6 68×19 at 80x25 and fills the
/// screen at 3,6 88×29 at 100x35 (FK-38).
#[test]
fn fk38_files_help_uses_hiews_frame_at_80x25_and_100x35() {
    let root = tempfile::tempdir().unwrap();
    let file = root.path().join("sample.bin");
    fs::write(&file, b"abc").unwrap();
    for ((width, height), frame) in [((80, 25), (3, 6, 68, 19)), ((100, 35), (3, 6, 88, 29))] {
        let mut picker = FilePicker::new(root.path().into(), Some(&file));
        picker.reload();
        press(&mut picker, KeyCode::F(1));
        let mut terminal = Terminal::new(TestBackend::new(width, height)).unwrap();
        terminal.draw(|frame| picker.render(frame)).unwrap();
        crate::terminal::tests::fk_help_tests::assert_help_frame(
            terminal.backend().buffer(),
            frame,
            "[FileList]",
        );
        press(&mut picker, KeyCode::Esc);
        assert!(picker.help.is_none());
        assert_eq!(picker.selected_name(), file.file_name());
    }
}

/// The console attribute of a cell in HIEW's legacy palette.
fn console_attribute(buffer: &ratatui::buffer::Buffer, x: u16, y: u16) -> u8 {
    const PALETTE: [Color; 16] = [
        Color::Black,
        Color::Blue,
        Color::Green,
        Color::Cyan,
        Color::Red,
        Color::Magenta,
        Color::Yellow,
        Color::Gray,
        Color::DarkGray,
        Color::LightBlue,
        Color::LightGreen,
        Color::LightCyan,
        Color::LightRed,
        Color::LightMagenta,
        Color::LightYellow,
        Color::White,
    ];
    let cell = &buffer[(x, y)];
    let index = |color: Color| {
        PALETTE
            .iter()
            .position(|known| *known == color)
            .unwrap_or_else(|| panic!("{color:?} at {x},{y}")) as u8
    };
    index(cell.bg) << 4 | index(cell.fg)
}

/// FK-32: Alt+F3 opens HIEW 8.63's Devices list over Files: an 18 by 3 frame
/// centered at 11,31 (80x25) and 16,41 (100x35) on a gray surface, one row
/// per device with a 14-cell 0Fh highlight, no caret, and a bar that is
/// blank except for the F3 Path addition. Enter opens the selected device
/// read-only, F3 opens the typed Open Device dialog, Esc returns to Files.
#[test]
fn fk_32_alt_f3_lists_devices_in_hiew_window_at_80x25_and_100x35() {
    let root = tempfile::tempdir().unwrap();
    let file = root.path().join("lines-32.txt");
    fs::write(&file, b"Line 00").unwrap();
    let mut picker = FilePicker::new(root.path().into(), Some(&file));
    picker.reload();
    let missing = root.path().join("no-such-device");
    let one = || {
        vec![devices::Device {
            label: "C:".into(),
            path: root.path().join("no-such-device"),
        }]
    };
    for (width, height, left, top) in [(80, 25, 31, 11), (100, 35, 41, 16)] {
        picker.key(KeyEvent::new(KeyCode::F(3), KeyModifiers::ALT));
        assert!(picker.devices.is_some());
        picker.error = None;
        picker.devices = Some(devices::List::new(one()));
        let mut terminal = Terminal::new(TestBackend::new(width, height)).unwrap();
        terminal.draw(|frame| picker.render(frame)).unwrap();
        // HIEW hides the console caret in the list.
        assert!(!terminal.backend().cursor_visible(), "{width}x{height}");
        let buffer = terminal.backend().buffer().clone();
        let text = |y: u16, from: u16, to: u16| -> String {
            (from..to).map(|x| buffer[(x, y)].symbol()).collect()
        };
        assert_eq!(text(top, left, left + 18), "╔═══ Devices ════╗");
        assert_eq!(text(top + 1, left, left + 18), "║ C:             ║");
        assert_eq!(text(top + 2, left, left + 18), "╚════════════════╝");
        assert_eq!(text(top - 1, left + 17, left + 20), "[x]");
        // The gray surface two cells around the frame, then a black shadow.
        for y in top - 1..top + 4 {
            for x in left - 2..left + 20 {
                let expected = match (x, y) {
                    (x, y) if y == top - 1 && x >= left + 17 => 0x78,
                    (x, y) if y == top + 1 && (left + 2..left + 16).contains(&x) => 0x0F,
                    _ => 0x70,
                };
                assert_eq!(console_attribute(&buffer, x, y), expected, "{x},{y}");
            }
        }
        for y in top..top + 4 {
            for x in left + 20..left + 22 {
                assert_eq!(console_attribute(&buffer, x, y) >> 4, 0, "shadow {x},{y}");
            }
        }
        for x in left..left + 22 {
            assert_eq!(console_attribute(&buffer, x, top + 4) >> 4, 0, "shadow {x}");
        }
        let (bar, runs) = bar_row(&buffer, height - 1, width);
        for (slot, (label, attribute)) in bar_slots(&bar, &runs).iter().enumerate() {
            if slot == 2 {
                assert_eq!(
                    (label.as_str(), attribute.as_str()),
                    ("Path", "30"),
                    "{bar}"
                );
            } else {
                assert!(label.is_empty(), "{bar}");
            }
        }

        // Letters, F1 and other function keys do nothing, as in HIEW.
        for code in [
            KeyCode::Char('c'),
            KeyCode::F(1),
            KeyCode::F(2),
            KeyCode::F(10),
        ] {
            assert!(matches!(press(&mut picker, code), Action::Continue));
            assert!(picker.devices.is_some() && picker.device.is_none());
            assert_eq!(fs::read(&file).unwrap(), b"Line 00");
        }
        // A device that cannot be opened reports it over the list.
        assert!(matches!(
            press(&mut picker, KeyCode::Enter),
            Action::Continue
        ));
        assert!(
            picker
                .error
                .as_deref()
                .is_some_and(|error| error.starts_with("Cannot open C:."))
        );
        assert_eq!(fs::read(&file).unwrap(), b"Line 00");
        press(&mut picker, KeyCode::Esc);
        assert!(picker.error.is_none() && picker.devices.is_some());
        // F3 opens the typed path; Esc there returns to the list.
        press(&mut picker, KeyCode::F(3));
        assert!(
            picker
                .device
                .as_ref()
                .is_some_and(device::Prompt::has_caret)
        );
        terminal.draw(|frame| picker.render(frame)).unwrap();
        assert!(terminal.backend().cursor_visible(), "Open Device caret");
        press(&mut picker, KeyCode::Esc);
        assert!(picker.device.is_none() && picker.devices.is_some());
        press(&mut picker, KeyCode::Esc);
        assert!(picker.devices.is_none());
        assert_eq!(picker.selected_name(), file.file_name());
    }
    assert!(!missing.exists());
    assert_eq!(fs::read(&file).unwrap(), b"Line 00");
}

/// FK-32: the highlight follows Up, Down, Home and End, the window grows one
/// row per device, and a held modifier blanks the bar as in HIEW.
#[test]
fn fk_32_the_devices_list_moves_its_highlight_and_blanks_held_layers() {
    let root = tempfile::tempdir().unwrap();
    let mut picker = FilePicker::new(root.path().into(), None);
    picker.reload();
    let devices = ["disk0", "disk3", "disk3s1"]
        .iter()
        .map(|name| devices::Device {
            label: (*name).into(),
            path: PathBuf::from("/dev").join(name),
        })
        .collect();
    picker.devices = Some(devices::List::new(devices));
    let mut terminal = Terminal::new(TestBackend::new(80, 25)).unwrap();
    let highlighted = |terminal: &mut Terminal<TestBackend>, picker: &mut FilePicker| {
        terminal.draw(|frame| picker.render(frame)).unwrap();
        let buffer = terminal.backend().buffer();
        (11..14)
            .find(|&y| console_attribute(buffer, 33, y) == 0x0F)
            .map(|y| {
                (33..47)
                    .map(|x| buffer[(x, y)].symbol())
                    .collect::<String>()
                    .trim_end()
                    .to_owned()
            })
    };
    // Three rows: the frame is 18 by 5 at 10,31 with rows 11 to 13.
    terminal.draw(|frame| picker.render(frame)).unwrap();
    let top: String = (31..49)
        .map(|x| terminal.backend().buffer()[(x, 10)].symbol())
        .collect();
    assert_eq!(top, "╔═══ Devices ════╗");
    assert_eq!(
        highlighted(&mut terminal, &mut picker).as_deref(),
        Some("disk0")
    );
    press(&mut picker, KeyCode::Down);
    assert_eq!(
        highlighted(&mut terminal, &mut picker).as_deref(),
        Some("disk3")
    );
    press(&mut picker, KeyCode::End);
    assert_eq!(
        highlighted(&mut terminal, &mut picker).as_deref(),
        Some("disk3s1")
    );
    press(&mut picker, KeyCode::Down);
    assert_eq!(
        highlighted(&mut terminal, &mut picker).as_deref(),
        Some("disk3s1")
    );
    press(&mut picker, KeyCode::Home);
    assert_eq!(
        highlighted(&mut terminal, &mut picker).as_deref(),
        Some("disk0")
    );

    for modifier in [
        KeyModifiers::CONTROL,
        KeyModifiers::ALT,
        KeyModifiers::SHIFT,
    ] {
        picker.held.hold(modifier);
        terminal.draw(|frame| picker.render(frame)).unwrap();
        let (bar, _) = bar_row(terminal.backend().buffer(), 24, 80);
        assert!(!bar.contains("Path"), "{modifier:?}: {bar}");
        picker.held.hold(KeyModifiers::NONE);
    }
    // A modified F3 does not open the typed path.
    picker.key(KeyEvent::new(KeyCode::F(3), KeyModifiers::CONTROL));
    assert!(picker.device.is_none() && picker.devices.is_some());
}
