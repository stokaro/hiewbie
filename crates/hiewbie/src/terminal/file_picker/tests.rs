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
    press(&mut picker, KeyCode::Down);
    press(&mut picker, KeyCode::Down);
    press(&mut picker, KeyCode::Char(' '));
    assert!(picker.help.is_none());
    assert!(names(&picker).contains(&"arrived.bin"));
    assert_eq!(picker.selected_name(), file.file_name());
    assert_eq!(fs::read(file).unwrap(), b"selected");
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
    let (date, time) = timestamp::columns(&fs::metadata(&file).unwrap());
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
        ("x*", "ax", false),
        ("*.bin", "thing.bin.tmp", false),
        ("?", "ab", false),
        ("a*b", "a", false),
    ] {
        assert_eq!(filter::matches(pattern, name), expect, "{pattern} {name}");
    }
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
    assert!(shown.contains("directory   │>SUB--DIR<│drwxr-x---│"));
    assert!(shown.contains("link        │>SUB--DIR<│l"));
    assert!(shown.contains("ordinary    │         1│-rw-------│"));
    assert!(!shown.contains(".hidden"));

    press(&mut picker, KeyCode::F(2));
    terminal.draw(|frame| picker.render(frame)).unwrap();
    assert!(screen(&terminal).contains(".hidden     │         0│-rw-r--r--│"));
    assert_eq!(picker.selected_name(), link.file_name());
    press(&mut picker, KeyCode::Enter);
    assert_eq!(picker.directory, link);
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
