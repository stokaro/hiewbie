//! Moves on the screen keep the instruction set of the listing (#1395).

use std::time::Instant;

use ratatui::crossterm::event::{MouseButton, MouseEvent, MouseEventKind};

use super::objects::{FIRST_SECTION, Object, Section, Symbol, linked_object};
use super::*;

const FUNCTION: u64 = 0x60;

/// An ARM object file without mapping symbols, with Thumb code of two and four
/// bytes. Automatic mode decodes it as ARM.
fn thumb_object() -> Vec<u8> {
    let code = [0x00, 0xeb, 0x40, 0x00, 0x01, 0x20].repeat(0x80);
    let object = Object {
        machine: 40,
        wide: false,
        big: false,
        flags: 0x0500_0000,
    };
    let section = Section {
        name: ".text",
        code: &code,
        relocated: &[],
    };
    let function = Symbol {
        name: b"thumb_fn",
        kind: 0x12,
        other: 0,
        section: 1,
        value: FUNCTION | 1,
    };
    linked_object(object, &[section], &[], &[function])
}

/// Decode with the function in the first row, opened with F5.
fn listing(image: &[u8]) -> Ui<MemorySource> {
    let mut app = ui(image);
    app.dispatch(Command::SetMode(ViewMode::Code));
    screen(&mut app, 80, 25);
    key(&mut app, KeyCode::F(5));
    app.paste("thumb_fn");
    key(&mut app, KeyCode::Enter);
    assert_eq!(app.editor.cursor().get(), FIRST_SECTION + FUNCTION);
    app
}

/// The rows without the title, which names the position.
fn body(app: &mut Ui<MemorySource>) -> Vec<String> {
    let shown = screen(app, 80, 25);
    assert!(shown.lines().next().unwrap().contains("THM"), "{shown}");
    let rows = shown.lines().skip(1).take(23);
    rows.map(|row| row.chars().skip(1).collect()).collect()
}

fn pointer(app: &mut Ui<MemorySource>, kind: MouseEventKind, row: u16) {
    let event = MouseEvent {
        kind,
        column: 12,
        row,
        modifiers: KeyModifiers::NONE,
    };
    app.mouse_at(event, Instant::now());
}

#[test]
fn moves_on_the_screen_keep_the_instruction_set_of_a_symbol() {
    let image = thumb_object();
    let mut app = listing(&image);
    let rows = body(&mut app);
    assert!(
        rows[0].contains("add.w") && rows[1].contains("movs"),
        "{rows:?}"
    );

    let mut positions = Vec::new();
    for step in 0..6 {
        match step {
            0 => drop(key(&mut app, KeyCode::End)),
            1 => drop(key(&mut app, KeyCode::Home)),
            2 => {
                pointer(&mut app, MouseEventKind::Down(MouseButton::Left), 5);
                pointer(&mut app, MouseEventKind::Up(MouseButton::Left), 5);
            }
            3 => pointer(&mut app, MouseEventKind::ScrollDown, 5),
            4 => pointer(&mut app, MouseEventKind::ScrollUp, 5),
            _ => {
                key(&mut app, KeyCode::F(3));
                key(&mut app, KeyCode::Char('9'));
                key(&mut app, KeyCode::Char('0'));
                key(&mut app, KeyCode::Esc);
            }
        }
        assert_eq!(body(&mut app), rows, "step {step}");
        positions.push(app.editor.cursor().get() - FIRST_SECTION - FUNCTION);
    }
    // Two rows have six bytes.
    assert_eq!(positions, [66, 0, 12, 16, 12, 12]);

    // Page Up shows the instructions before the function, also at the start of
    // the file.
    for _ in 0..4 {
        key(&mut app, KeyCode::PageUp);
        body(&mut app);
    }
    assert_unchanged(&mut app, &image);
}

#[test]
fn edited_bytes_keep_the_instruction_set_of_a_symbol() {
    let image = thumb_object();
    let mut app = listing(&image);
    let rows = body(&mut app);
    // movs r1,#0 in place of the first half of add.w.
    key(&mut app, KeyCode::F(3));
    type_text(&mut app, "0021");
    let edited = body(&mut app);
    assert!(
        edited[0].contains("movs") && edited[0].contains("r1"),
        "{edited:?}"
    );
    // The columns of an edit are wider.
    let text = |rows: &[String]| {
        let words = rows.iter().map(|row| row.split_whitespace());
        words
            .map(Vec::from_iter)
            .map(|row| row.join(" "))
            .collect::<Vec<_>>()
    };
    assert_eq!(text(&edited[3..20]), text(&rows[2..19]));
    key(&mut app, KeyCode::Esc);
    assert_eq!(body(&mut app), rows);

    // A second edit, with undo and moves.
    key(&mut app, KeyCode::F(3));
    body(&mut app);
    for code in [
        KeyCode::Char('1'),
        KeyCode::Char('0'),
        KeyCode::Enter,
        KeyCode::Down,
        KeyCode::Backspace,
        KeyCode::F(3),
        KeyCode::End,
        KeyCode::Home,
        KeyCode::Tab,
    ] {
        key(&mut app, code);
        body(&mut app);
    }
}

#[test]
fn a_place_outside_the_listing_has_its_own_instruction_set() {
    let mut app = listing(&thumb_object());
    body(&mut app);
    app.dispatch(Command::Goto(FileOffset::new(FIRST_SECTION)));
    let shown = screen(&mut app, 80, 25);
    assert!(shown.lines().next().unwrap().contains("a32"), "{shown}");
}

#[test]
fn the_strings_list_returns_to_the_instruction_set_of_a_symbol() {
    let mut image = thumb_object();
    let string = image.len() as u64;
    image.extend(b"some readable text\0");
    let mut app = listing(&image);
    let rows = body(&mut app);
    control(&mut app, KeyCode::Char('w'));
    while app.strings_scanning() {
        app.advance_strings();
    }
    key(&mut app, KeyCode::F(5));
    type_text(&mut app, &format!("{string:X}"));
    key(&mut app, KeyCode::Enter);
    assert_eq!(app.editor.cursor().get(), string);
    key(&mut app, KeyCode::Backspace);
    assert!(matches!(app.dialog, Some(Dialog::Strings(_))));
    key(&mut app, KeyCode::Esc);
    assert_eq!(body(&mut app), rows);
}
