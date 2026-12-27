use ratatui::Terminal;
use ratatui::backend::TestBackend;
use ratatui::crossterm::event::{MouseButton, MouseEventKind};

use super::super::background::render_state;
use super::*;

fn press(prompt: &mut Prompt, code: KeyCode) -> Answer {
    prompt.key(KeyEvent::new(code, KeyModifiers::NONE))
}

fn screen(width: u16, height: u16, draw: impl FnOnce(&mut Frame<'_>)) -> Vec<String> {
    let mut terminal = Terminal::new(TestBackend::new(width, height)).unwrap();
    terminal.draw(draw).unwrap();
    terminal
        .backend()
        .buffer()
        .content
        .chunks(usize::from(width))
        .map(|row| row.iter().map(|cell| cell.symbol()).collect())
        .collect()
}

#[test]
fn a_menu_asks_whether_to_open_an_archive_or_a_file_from_it() {
    let archive = Path::new("games/tools.zip");
    for (width, height) in [(80, 25), (100, 35)] {
        let mut menu = ArchiveMenu::new(archive, Holder::Archive);
        let shown = screen(width, height, |frame| menu.render(frame)).join("\n");
        for text in [
            "═ tools.zip ═",
            "║ Open a file from the archive ║",
            "║ Open the archive itself      ║",
            "[x]",
        ] {
            assert!(shown.contains(text), "{shown}");
        }
    }
    // The end of a long name has the type of the archive.
    let long = format!("{}.tar.gz", "long-name-".repeat(20));
    let mut menu = ArchiveMenu::new(Path::new(&long), Holder::Archive);
    let shown = screen(80, 25, |frame| menu.render(frame)).join("\n");
    assert!(shown.contains("long-name-.tar.gz "), "{shown}");
    for (width, height) in [(1, 1), (3, 2), (12, 5), (30, 6)] {
        screen(width, height, |frame| menu.render(frame));
    }
}

/// #1563: HIEW opens a program, so that is the first item of its menu.
#[test]
fn the_menu_of_a_self_extracting_program_offers_the_program_first() {
    let mut menu = ArchiveMenu::new(Path::new("setup.exe"), Holder::Program("ZIP"));
    let shown = screen(80, 25, |frame| menu.render(frame)).join("\n");
    let reason = shown.find("║ Self-extracting ZIP archive  ║");
    let program = shown.find("║ Open the program itself      ║");
    let member = shown.find("║ Open a file from the archive ║");
    assert!(shown.contains("═ setup.exe ═"), "{shown}");
    assert!(reason.is_some() && reason < program, "{shown}");
    assert!(program.is_some() && program < member, "{shown}");
    for format in ["7z", "RAR"] {
        let mut menu = ArchiveMenu::new(Path::new("setup.exe"), Holder::Program(format));
        let shown = screen(80, 25, |frame| menu.render(frame)).join("\n");
        let text = format!("Self-extracting {format} archive");
        assert!(shown.contains(&text), "{shown}");
        // The two items stay in a terminal without room for the reason.
        for height in 3..8 {
            screen(80, height, |frame| menu.render(frame));
        }
    }
    let press = |menu: &mut ArchiveMenu, code| menu.key(KeyEvent::new(code, KeyModifiers::NONE));
    assert!(matches!(
        press(&mut menu, KeyCode::Enter),
        Choice::Open(Purpose::Bytes)
    ));
    assert!(matches!(press(&mut menu, KeyCode::Down), Choice::Pending));
    assert!(matches!(
        press(&mut menu, KeyCode::Enter),
        Choice::Open(Purpose::List)
    ));
}

#[test]
fn the_menu_opens_the_selected_item_and_escape_opens_nothing() {
    let answer = |keys: &[(KeyCode, KeyModifiers)]| {
        let mut menu = ArchiveMenu::new(Path::new("tools.zip"), Holder::Archive);
        let (&last, first) = keys.split_last().unwrap();
        for &(code, modifiers) in first {
            let choice = menu.key(KeyEvent::new(code, modifiers));
            assert!(matches!(choice, Choice::Pending));
        }
        match menu.key(KeyEvent::new(last.0, last.1)) {
            Choice::Pending => panic!("the menu stays open"),
            Choice::Cancel => None,
            Choice::Open(purpose) => Some(purpose),
        }
    };
    let plain = |code| (code, KeyModifiers::NONE);
    let [up, down, enter] = [KeyCode::Up, KeyCode::Down, KeyCode::Enter].map(plain);
    assert_eq!(answer(&[enter]), Some(Purpose::List));
    assert_eq!(answer(&[down, enter]), Some(Purpose::Bytes));
    assert_eq!(answer(&[down, down, enter]), Some(Purpose::Bytes));
    assert_eq!(answer(&[down, up, up, enter]), Some(Purpose::List));
    assert_eq!(
        answer(&[plain(KeyCode::Char('n')), enter]),
        Some(Purpose::List)
    );
    assert_eq!(answer(&[down, plain(KeyCode::Esc)]), None);
    assert_eq!(answer(&[(KeyCode::Char('c'), KeyModifiers::CONTROL)]), None);
}

#[test]
fn a_double_click_opens_an_item_of_the_menu() {
    let mut menu = ArchiveMenu::new(Path::new("tools.zip"), Holder::Archive);
    let shown = screen(80, 25, |frame| menu.render(frame));
    let place = |text: &str| {
        let row = shown.iter().position(|line| line.contains(text)).unwrap();
        let column = shown[row].split(text).next().unwrap().chars().count();
        (column as u16, row as u16)
    };
    let now = Instant::now();
    let mut click = |(column, row)| {
        let [down, up] = [MouseEventKind::Down, MouseEventKind::Up].map(|kind| MouseEvent {
            kind: kind(MouseButton::Left),
            column,
            row,
            modifiers: KeyModifiers::NONE,
        });
        assert!(matches!(menu.mouse(down, now), Choice::Pending));
        menu.mouse(up, now)
    };
    let bytes = place("Open the archive itself");
    assert!(matches!(click(bytes), Choice::Pending));
    assert!(matches!(click(bytes), Choice::Open(Purpose::Bytes)));
    assert!(matches!(click(place("[x]")), Choice::Cancel));
}

#[test]
fn a_password_is_on_the_screen_only_while_f2_shows_it() {
    for (width, height) in [(80, 25), (100, 35)] {
        let mut prompt = Prompt::new(Path::new("/games/locked.zip"));
        assert!(matches!(
            press(&mut prompt, KeyCode::Enter),
            Answer::Pending
        ));
        let empty = screen(width, height, |frame| prompt.render(frame)).join("\n");
        assert!(empty.contains("Enter the password"), "{empty}");
        for ch in "open sesame".chars() {
            press(&mut prompt, KeyCode::Char(ch));
        }
        let shown = screen(width, height, |frame| prompt.render(frame)).join("\n");
        assert!(shown.contains(" Password "), "{shown}");
        assert!(shown.contains("***********░"), "{shown}");
        assert!(shown.contains("locked.zip"), "{shown}");
        assert!(!shown.contains("sesame"), "{shown}");
        assert!(shown.contains("2Show"), "{shown}");
        press(&mut prompt, KeyCode::F(2));
        let shown = screen(width, height, |frame| prompt.render(frame)).join("\n");
        assert!(shown.contains("open sesame░"), "{shown}");
        assert!(shown.contains("2Hide"), "{shown}");
        press(&mut prompt, KeyCode::F(2));
        let shown = screen(width, height, |frame| prompt.render(frame)).join("\n");
        assert!(!shown.contains("sesame"), "{shown}");
        let Answer::Password(password) = press(&mut prompt, KeyCode::Enter) else {
            panic!("Enter gives the password");
        };
        assert_eq!(password, "open sesame");
    }
}

#[test]
fn a_wrong_password_comes_back_hidden_and_can_be_corrected() {
    let mut prompt = Prompt::again(Path::new("locked.zip"), "opan");
    let shown = screen(80, 25, |frame| prompt.render(frame)).join("\n");
    assert!(shown.contains("The password is wrong"), "{shown}");
    assert!(shown.contains("****░"), "{shown}");
    assert!(!shown.contains("opan"), "{shown}");
    press(&mut prompt, KeyCode::F(1));
    let help = screen(80, 25, |frame| prompt.render(frame)).join("\n");
    assert!(help.contains("[Password]"), "{help}");
    // Escape closes Help first, then the window.
    assert!(matches!(press(&mut prompt, KeyCode::Esc), Answer::Pending));
    // The field overwrites, as every field does until Insert.
    press(&mut prompt, KeyCode::Left);
    press(&mut prompt, KeyCode::Left);
    press(&mut prompt, KeyCode::Char('e'));
    let Answer::Password(password) = press(&mut prompt, KeyCode::Enter) else {
        panic!("Enter gives the corrected password");
    };
    assert_eq!(password, "open");
    assert!(matches!(press(&mut prompt, KeyCode::Esc), Answer::Cancel));
}

#[test]
fn the_progress_window_says_how_to_stop() {
    let work = screen(80, 25, |frame| {
        render_state(frame, "Reading the archive", false)
    })
    .join("\n");
    assert!(work.contains("Reading the archive"), "{work}");
    assert!(work.contains(" Esc "), "{work}");
    assert!(work.contains("[x]"), "{work}");
    let stop = screen(80, 25, |frame| {
        render_state(frame, "Reading the archive", true)
    })
    .join("\n");
    assert!(stop.contains("Canceling"), "{stop}");
    assert!(!stop.contains(" Esc ") && !stop.contains("[x]"), "{stop}");
}
