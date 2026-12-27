use std::sync::atomic::AtomicBool;

use hiewbie_core::Document;
use ratatui::backend::TestBackend;

use super::super::archive_member_tests::archive_images::Archives as ArchiveImages;
use super::*;
use crate::settings::Archives;

/// Files in the folder of the fixtures, with `name` selected.
fn picker(archives: &ArchiveImages, name: &str) -> FilePicker {
    let path = archives.path(name);
    let mut picker = FilePicker::new(path.parent().unwrap().into(), Some(&path));
    picker.reload();
    assert_eq!(picker.selected_name(), path.file_name());
    picker
}

fn press(picker: &mut FilePicker, code: KeyCode, modifiers: KeyModifiers) -> Action {
    picker.key(KeyEvent::new(code, modifiers))
}

/// Do what the session does with the answer of a key, without a password. The
/// user wants the files of an archive.
fn settle(picker: &mut FilePicker, action: Action) -> Option<Opened> {
    settle_with(picker, action, Purpose::List).0
}

/// The same with another answer, and whether there was a question.
fn settle_with(picker: &mut FilePicker, action: Action, answer: Purpose) -> (Option<Opened>, bool) {
    let (mut opening, selection) = match action {
        Action::Open(path) => (Opening::file(path, picker.archives.purpose()), None),
        Action::Follow { opening, selection } => (*opening, selection),
        Action::Continue => return (None, false),
        _ => panic!("the key opens something else"),
    };
    let canceled = AtomicBool::new(false);
    let mut opened = opening.run(&canceled).unwrap();
    let asked = matches!(opened, Opened::Archive(_));
    if asked {
        opening.choose(answer);
        opened = opening.run(&canceled).unwrap();
    }
    let opened = match opened {
        Opened::Folder(shelf) => {
            picker.show_shelf(shelf, selection.as_deref());
            None
        }
        opened => Some(opened),
    };
    (opened, asked)
}

fn enter(picker: &mut FilePicker, name: &str) -> Option<Opened> {
    select(picker, name);
    let action = press(picker, KeyCode::Enter, KeyModifiers::NONE);
    settle(picker, action)
}

fn select(picker: &mut FilePicker, name: &str) {
    picker.selected = names(picker)
        .iter()
        .position(|row| row == name)
        .unwrap_or_else(|| panic!("no {name} in {:?}", names(picker)));
}

fn names(picker: &FilePicker) -> Vec<String> {
    picker
        .order
        .iter()
        .map(|index| picker.entries[*index].display.clone())
        .collect()
}

fn screen(picker: &mut FilePicker, width: u16, height: u16) -> Vec<String> {
    let mut terminal = Terminal::new(TestBackend::new(width, height)).unwrap();
    terminal.draw(|frame| picker.render(frame)).unwrap();
    terminal
        .backend()
        .buffer()
        .content
        .chunks(usize::from(width))
        .map(|row| row.iter().map(|cell| cell.symbol()).collect())
        .collect()
}

#[test]
fn an_archive_is_listed_like_a_directory() {
    let archives = ArchiveImages::new();
    let mut picker = picker(&archives, "tools.zip");
    assert!(enter(&mut picker, "tools.zip").is_none());
    for (width, height) in [(80, 25), (100, 35)] {
        let rows = screen(&mut picker, width, height);
        assert!(rows[3].contains("tools.zip═"), "{}", rows[3]);
        for (row, expected) in rows[4..9].iter().zip([
            "║ ..          │>UP---DIR<│Packed    │---Date---│--Time-- ║",
            "║ docs        │>SUB--DIR<│          │17-04-2026│12:20:15 ║",
            "║ HELLO.EXE   │      2560│       229│17-04-2026│12:20:15 ║",
            "║ inner.zip   │       156│       156│17-04-2026│12:20:15 ║",
            "║                                                        ║",
        ]) {
            assert_eq!(row.trim(), expected);
        }
    }
    // A folder of the archive and back, with the row it came from selected.
    let folder = names(&picker)[1].clone();
    assert!(enter(&mut picker, &folder).is_none());
    assert!(
        picker
            .location()
            .ends_with(Path::new("tools.zip").join(&folder))
    );
    assert!(enter(&mut picker, "..").is_none());
    assert_eq!(picker.selected_name(), Some(OsStr::new(&folder)));
    // Out of the archive.
    assert!(enter(&mut picker, "..").is_none());
    assert!(picker.shelf.is_none());
    assert_eq!(picker.selected_name(), Some(OsStr::new("tools.zip")));
}

#[test]
fn a_member_opens_under_the_path_of_the_archive() {
    let archives = ArchiveImages::new();
    let mut picker = picker(&archives, "tools.zip");
    enter(&mut picker, "tools.zip");
    let Some(Opened::Member(source)) = enter(&mut picker, "HELLO.EXE") else {
        panic!("Enter opens the member");
    };
    assert!(source.path().ends_with("tools.zip/HELLO.EXE"));
    assert!(source.is_member());
    // The list stays in the archive for the next member.
    assert!(picker.shelf.is_some());
}

/// #1560: only the user knows which of the two to open.
#[test]
fn enter_asks_whether_to_open_an_archive_or_a_file_from_it() {
    let archives = ArchiveImages::new();
    let answer = |picker: &mut FilePicker, name: &str, answer| {
        select(picker, name);
        let action = press(picker, KeyCode::Enter, KeyModifiers::NONE);
        settle_with(picker, action, answer)
    };
    let mut list = picker(&archives, "tools.zip");
    // A JAR too, and an archive with encrypted names, before its password.
    for name in ["tools.zip", "tools.jar", "sealed.7z"] {
        let (opened, asked) = answer(&mut list, name, Purpose::Bytes);
        assert!(asked && matches!(opened, Some(Opened::File(_))), "{name}");
        assert!(list.shelf.is_none());
    }
    // A program with an archive behind it asks too (#1563).
    let (opened, asked) = answer(&mut list, "setup.exe", Purpose::Bytes);
    assert!(asked && matches!(opened, Some(Opened::File(_))));
    let (opened, asked) = answer(&mut list, "setup.exe", Purpose::List);
    assert!(asked && opened.is_none());
    assert!(list.location().ends_with("setup.exe"));

    let mut list = picker(&archives, "tools.zip");
    let (opened, asked) = answer(&mut list, "tools.zip", Purpose::List);
    assert!(asked && opened.is_none() && list.shelf.is_some());
    let (opened, asked) = answer(&mut list, "HELLO.EXE", Purpose::List);
    assert!(!asked && matches!(opened, Some(Opened::Member(_))));
    // The same holds for an archive in the archive.
    let (opened, asked) = answer(&mut list, "inner.zip", Purpose::Bytes);
    let Some(Opened::Member(source)) = opened else {
        panic!("No opens the bytes of the member");
    };
    assert!(asked && source.path().ends_with("tools.zip/inner.zip"));
    let (opened, asked) = answer(&mut list, "inner.zip", Purpose::List);
    assert!(asked && opened.is_none());
    assert!(list.location().ends_with("tools.zip/inner.zip"));

    // The profile can answer for the user.
    let mut chosen = picker(&archives, "tools.zip");
    chosen.archives = Archives::List;
    let (opened, asked) = answer(&mut chosen, "tools.jar", Purpose::List);
    assert!(!asked && matches!(opened, Some(Opened::File(_))));
    let (opened, asked) = answer(&mut chosen, "tools.zip", Purpose::Bytes);
    assert!(!asked && opened.is_none() && chosen.shelf.is_some());
}

#[test]
fn alt_f7_and_alt_f8_choose_between_members_and_bytes() {
    let archives = ArchiveImages::new();
    let mut list = picker(&archives, "setup.exe");
    let action = press(&mut list, KeyCode::F(8), KeyModifiers::ALT);
    assert!(matches!(settle(&mut list, action), Some(Opened::File(_))));
    let action = press(&mut list, KeyCode::F(7), KeyModifiers::ALT);
    assert!(settle(&mut list, action).is_none());
    assert!(list.shelf.is_some());

    let mut bytes = picker(&archives, "tools.zip");
    let action = press(&mut bytes, KeyCode::F(8), KeyModifiers::ALT);
    assert!(matches!(settle(&mut bytes, action), Some(Opened::File(_))));
    bytes.archives = Archives::Bytes;
    let action = press(&mut bytes, KeyCode::Enter, KeyModifiers::NONE);
    assert!(matches!(settle(&mut bytes, action), Some(Opened::File(_))));

    // A row that is no file.
    select(&mut bytes, "..");
    press(&mut bytes, KeyCode::F(7), KeyModifiers::ALT);
    assert_eq!(bytes.error.as_deref(), Some("Select a file"));
}

#[test]
fn a_stored_place_in_an_archive_comes_back_and_reread_keeps_the_row() {
    let archives = ArchiveImages::new();
    let mut picker = picker(&archives, "tools.zip");
    enter(&mut picker, "tools.zip");
    let folder = names(&picker)[1].clone();
    enter(&mut picker, &folder);
    let place = picker.location();
    press(&mut picker, KeyCode::F(1), KeyModifiers::CONTROL);
    press(&mut picker, KeyCode::F(10), KeyModifiers::CONTROL);
    assert!(picker.shelf.is_none());
    let action = press(&mut picker, KeyCode::F(2), KeyModifiers::CONTROL);
    settle(&mut picker, action);
    assert_eq!(picker.location(), place);
    assert_eq!(picker.selected, 0);

    press(&mut picker, KeyCode::End, KeyModifiers::NONE);
    let row = picker.selected_name().unwrap().to_owned();
    let action = press(&mut picker, KeyCode::F(4), KeyModifiers::ALT);
    settle(&mut picker, action);
    assert_eq!(picker.location(), place);
    assert_eq!(picker.selected_name(), Some(row.as_os_str()));
}

#[test]
fn the_rows_sort_and_filter_as_in_a_directory() {
    let archives = ArchiveImages::new();
    let mut picker = picker(&archives, "tools.zip");
    enter(&mut picker, "tools.zip");
    press(&mut picker, KeyCode::F(6), KeyModifiers::NONE);
    let sizes: Vec<_> = picker
        .order
        .iter()
        .map(|index| &picker.entries[*index])
        .filter(|entry| entry.kind == EntryKind::File)
        .map(|entry| entry.size)
        .collect();
    assert!(sizes.is_sorted(), "{sizes:?}");
    picker.filter = "*.EXE".into();
    picker.reorder(None);
    assert!(
        picker
            .order
            .iter()
            .map(|index| &picker.entries[*index])
            .all(|entry| entry.directory() || entry.display.ends_with(".EXE"))
    );
}

#[test]
fn an_output_file_is_never_chosen_in_an_archive() {
    let archives = ArchiveImages::new();
    let mut picker = picker(&archives, "tools.zip");
    picker.output_selection = true;
    let action = press(&mut picker, KeyCode::Enter, KeyModifiers::NONE);
    assert!(matches!(action, Action::Open(path) if path.ends_with("tools.zip")));
    let action = press(&mut picker, KeyCode::F(7), KeyModifiers::ALT);
    assert!(matches!(action, Action::Continue));
    assert!(picker.shelf.is_none());
}

/// Press Alt+F5 on a row, read the file as the session does, and return the screen.
fn describe(picker: &mut FilePicker, name: &str) -> String {
    select(picker, name);
    let Action::Describe(mut opening) = press(picker, KeyCode::F(5), KeyModifiers::ALT) else {
        panic!("Alt+F5 describes a file");
    };
    let source = match opening.run(&AtomicBool::new(false)).unwrap() {
        Opened::File(path) => FileSource::open(path).unwrap(),
        Opened::Member(source) => *source,
        _ => panic!("a file has bytes"),
    };
    let mut rows = information::file_rows(&source);
    rows.extend(file_summary::rows(
        &mut Document::new(source),
        &AtomicBool::new(false),
    ));
    picker.information = Some(information::window(rows));
    screen(picker, 80, 25).join("\n")
}

#[test]
fn alt_f5_says_what_a_file_is_without_opening_it() {
    let archives = ArchiveImages::new();
    let mut picker = picker(&archives, "tools.zip");
    let shown = describe(&mut picker, "tools.zip");
    for text in [
        " File information ",
        "Type          Zip archive data",
        "Modified UTC",
    ] {
        assert!(shown.contains(text), "{text} is missing in {shown}");
    }
    let wide = screen(&mut picker, 100, 35).join("\n");
    assert!(wide.contains("Type          Zip archive data"), "{wide}");
    // Esc goes back to the same row.
    assert!(matches!(
        press(&mut picker, KeyCode::Esc, KeyModifiers::NONE),
        Action::Continue
    ));
    assert!(picker.information.is_none());
    assert_eq!(picker.selected_name(), Some(OsStr::new("tools.zip")));

    // A folder has no type.
    select(&mut picker, "..");
    assert!(matches!(
        press(&mut picker, KeyCode::F(5), KeyModifiers::ALT),
        Action::Continue
    ));
    assert_eq!(picker.error.take().as_deref(), Some("Select a file"));
}

#[test]
fn alt_f5_describes_a_program_inside_an_archive() {
    let archives = ArchiveImages::new();
    let mut picker = picker(&archives, "tools.zip");
    enter(&mut picker, "tools.zip");
    let shown = describe(&mut picker, "HELLO.EXE");
    for text in [
        "File size   2560 bytes",
        "Archive     Member, saved only as a new file",
        "Type        PE32+ executable",
        "Machine     x86-64",
    ] {
        assert!(shown.contains(text), "{text} is missing in {shown}");
    }
    // The facts go on below the window, and the frame says so.
    assert!(shown.contains("═ PgDn ═"), "{shown}");
    press(&mut picker, KeyCode::End, KeyModifiers::NONE);
    let end = screen(&mut picker, 80, 25).join("\n");
    assert!(end.contains("═ PgUp ═"), "{end}");
    press(&mut picker, KeyCode::Enter, KeyModifiers::NONE);
    assert!(picker.information.is_none());
    assert_eq!(picker.selected_name(), Some(OsStr::new("HELLO.EXE")));
}
