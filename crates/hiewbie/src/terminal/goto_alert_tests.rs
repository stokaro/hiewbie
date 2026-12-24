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
            ] {
                enter(&mut app, input);
                let shown = alert(&mut app, width, height);
                assert_eq!(shown.as_deref(), Some(message), "{mode:?} {input}");
                let field = screen_cells(&mut app, width, height)[(1, 1)].clone();
                assert_eq!((field.fg, field.bg), (Color::LightCyan, Color::Blue));
                // The key closes the window and the field, and does no more.
                key(&mut app, KeyCode::F(3));
                assert!(app.dialog.is_none(), "{input}");
                assert!(!app.editor.is_editing());
                assert_eq!(app.editor.cursor().get(), 0, "{input}");
                assert_eq!(alert(&mut app, width, height), None);
                // The next F5 offers the entry again.
                key(&mut app, KeyCode::F(5));
                assert!(screen(&mut app, width, height).contains(input), "{input}");
                key(&mut app, KeyCode::Esc);
            }
        }
    }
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
