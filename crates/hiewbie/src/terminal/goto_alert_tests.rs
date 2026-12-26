//! The answers of F5 to an entry that leads nowhere, against HIEW 8.63.

use super::*;

/// HIEW's line, and the reason on a second line (H01-06).
const UNMAPPED: &str = "Offset is out of file address has no file-backed mapping";

fn enter(app: &mut Ui<MemorySource>, input: &str) {
    key(app, KeyCode::F(5));
    app.paste(input);
    key(app, KeyCode::Enter);
}

/// The text of the red message window, if one is open.
fn alert(app: &mut Ui<MemorySource>, width: u16, height: u16) -> Option<String> {
    let frame = screen_cells(app, width, height);
    let mut text = String::new();
    for y in 0..height {
        for x in 0..width {
            let cell = &frame[(x, y)];
            if (cell.fg, cell.bg) == (Color::LightYellow, Color::Red) {
                text.push_str(cell.symbol());
            }
        }
    }
    let text = text.replace(['╔', '═', '╗', '║', '╚', '╝'], "");
    let text = text.replace("[x]", "");
    let words: Vec<&str> = text.split_whitespace().collect();
    (!words.is_empty()).then(|| words.join(" "))
}

#[test]
fn goto_answers_an_address_outside_the_file_like_hiew() {
    let image = super::code_names::named_dll(false, &[0xc3], ["A", "B", "C", "D", "E", "F"]);
    for (width, height) in [(80, 25), (100, 35)] {
        for mode in [ViewMode::Text, ViewMode::Hex, ViewMode::Code] {
            let mut app = ui(&image);
            app.dispatch(Command::SetMode(mode));
            let _ = screen(&mut app, width, height);
            for (input, message) in [
                ("FFFF0000", "Jump out of file"),
                ("-5", "Jump out of file"),
                ("+FFFFFF", "Jump out of file"),
                ("101%", "Jump out of file"),
                (".FFFF0000", UNMAPPED),
                (".401F00", UNMAPPED),
                ("NoName", "The file has no such name"),
                ("1:2:3", "This is not an address"),
                ("1:2", "This is not an address"),
                ("10.20", "This is not an address"),
            ] {
                enter(&mut app, input);
                let shown = alert(&mut app, width, height);
                assert_eq!(shown.as_deref(), Some(message), "{mode:?} {input}");
                let field = screen_cells(&mut app, width, height)[(1, 1)].clone();
                assert_eq!((field.fg, field.bg), (Color::LightCyan, Color::Blue));
                // The key closes the window and does no more. The field keeps
                // the entry (H01-06).
                key(&mut app, KeyCode::F(3));
                assert_eq!(alert(&mut app, width, height), None);
                assert_eq!(entry(&app), Some(input.to_owned()));
                assert!(!app.editor.is_editing());
                assert_eq!(app.editor.cursor().get(), 0, "{input}");
                key(&mut app, KeyCode::Esc);
                assert!(app.dialog.is_none(), "{input}");
                // The next F5 offers the entry again.
                key(&mut app, KeyCode::F(5));
                assert!(screen(&mut app, width, height).contains(input), "{input}");
                key(&mut app, KeyCode::Esc);
            }
        }
    }
}

#[test]
fn goto_gives_one_answer_for_every_address_without_a_byte() {
    let mut app = ui(&[0; 0x200]);
    app.dispatch(Command::SetMode(ViewMode::Code));
    app.dispatch(Command::SetDecodeMode(Some(DecodeMode::X86_32)));
    app.dispatch(Command::SetRawBase(VirtualAddress::new(0x40_1000)));
    for (input, reason) in [
        (".402000", "address has no file-backed mapping"),
        (".401200", "address has no file-backed mapping"),
        (".400000", "virtual address precedes the explicit raw base"),
    ] {
        enter(&mut app, input);
        let expected = format!("Offset is out of file {reason}");
        assert_eq!(alert(&mut app, 80, 25), Some(expected), "{input}");
        key(&mut app, KeyCode::Esc);
        key(&mut app, KeyCode::Esc);
    }
    enter(&mut app, ".4011FF");
    assert_eq!(app.editor.cursor().get(), 0x1ff);
}

#[test]
fn a_paste_key_closes_the_red_window_and_leaves_the_clipboard() {
    for key_event in [
        KeyEvent::new(KeyCode::Char('v'), KeyModifiers::CONTROL),
        KeyEvent::new(KeyCode::Char('v'), KeyModifiers::ALT),
        KeyEvent::new(KeyCode::Insert, KeyModifiers::SHIFT),
    ] {
        let mut app = ui(&[0; 0x200]);
        enter(&mut app, "FFFF0000");
        assert!(alert(&mut app, 80, 25).is_some());
        let pasted = app.clipboard_key(key_event, |_| panic!("the clipboard was read"));
        assert!(!pasted, "{key_event:?}");
        let _ = app.key(key_event);
        assert!(alert(&mut app, 80, 25).is_none(), "{key_event:?}");
        assert_eq!(entry(&app).as_deref(), Some("FFFF0000"));
    }
}

fn entry(app: &Ui<MemorySource>) -> Option<String> {
    match &app.dialog {
        Some(Dialog::Input(prompt)) if prompt.alert.is_none() => Some(prompt.input.text()),
        _ => None,
    }
}

#[test]
fn goto_keeps_a_wrong_entry_for_a_correction() {
    let mut app = ui(&[0; 0x200]);
    enter(&mut app, "1F0");
    assert_eq!(app.editor.cursor().get(), 0x1f0);
    // The offered entry fails after a cut, and a digit then corrects it.
    app.editor
        .dispatch(Command::Goto(FileOffset::new(0)))
        .unwrap();
    enter(&mut app, "1F00");
    assert!(alert(&mut app, 80, 25).is_some());
    // The key that closes the window is not typed.
    key(&mut app, KeyCode::Char('7'));
    assert_eq!(entry(&app).as_deref(), Some("1F00"));
    key(&mut app, KeyCode::Backspace);
    key(&mut app, KeyCode::Enter);
    assert!(app.dialog.is_none());
    assert_eq!(app.editor.cursor().get(), 0x1f0);
    // An entry of the history that F5 offers is edited after its failure too.
    enter(&mut app, "FFF");
    key(&mut app, KeyCode::Esc);
    key(&mut app, KeyCode::Esc);
    key(&mut app, KeyCode::F(5));
    key(&mut app, KeyCode::Enter);
    key(&mut app, KeyCode::Enter);
    key(&mut app, KeyCode::Char('0'));
    assert_eq!(entry(&app).as_deref(), Some("FFF0"));
}

#[test]
fn goto_reads_a_missing_number_as_zero_like_hiew() {
    let mut app = ui(&[0; 0x200]);
    for (input, target) in [(".20", 0x20), ("-", 0x20), ("+", 0x20), ("", 0)] {
        key(&mut app, KeyCode::F(5));
        control(&mut app, KeyCode::Char('u'));
        app.paste(input);
        key(&mut app, KeyCode::Enter);
        assert!(app.dialog.is_none(), "{input}");
        assert_eq!(app.editor.cursor().get(), target, "{input}");
    }
}
