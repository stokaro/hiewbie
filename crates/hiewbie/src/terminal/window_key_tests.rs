//! The colors, the answers and the key texts of windows (#1192, WIN-01 to
//! WIN-03 in docs/ux-deviations.md).

use ratatui::style::Color;
use ratatui::text::Line;

use super::super::render::render_progress;
use super::*;

/// The colors of the cell where `text` starts.
fn colors(app: &mut Ui<MemorySource>, text: &str) -> (Color, Color) {
    let mut terminal = Terminal::new(TestBackend::new(80, 25)).unwrap();
    let frame = terminal.draw(|frame| app.render(frame)).unwrap();
    let rows = frame.buffer.content.chunks(80).map(|row| {
        let line: String = row.iter().map(|cell| cell.symbol()).collect();
        (row, line)
    });
    for (row, line) in rows {
        if let Some(index) = line.find(text) {
            let cell = &row[line[..index].chars().count()];
            return (cell.fg, cell.bg);
        }
    }
    panic!("{text} is not on the screen");
}

fn marked() -> Ui<MemorySource> {
    let mut app = ui(b"ABCDEFGH");
    app.dispatch(Command::SetMode(ViewMode::Hex));
    key(&mut app, KeyCode::Char('*'));
    key(&mut app, KeyCode::Right);
    key(&mut app, KeyCode::Char('*'));
    key(&mut app, KeyCode::Right);
    key(&mut app, KeyCode::Right);
    app
}

#[test]
fn ordinary_questions_are_gray_and_take_enter() {
    for (answer, expected) in [
        (KeyCode::Enter, b"ABCABFGH".as_slice()),
        (KeyCode::Char('y'), b"ABCABFGH"),
        (KeyCode::Char('n'), b"ABCDEFGH"),
        (KeyCode::Esc, b"ABCDEFGH"),
    ] {
        let mut app = marked();
        app.key(KeyEvent::new(KeyCode::F(5), KeyModifiers::SHIFT));
        assert!(screen(&mut app, 80, 25).contains("(Y)es or (N)o ?"));
        assert_eq!(
            colors(&mut app, "Copy and overwrite block"),
            (Color::Black, Color::Gray)
        );
        key(&mut app, KeyCode::Char('x'));
        assert!(screen(&mut app, 80, 25).contains("(Y)es or (N)o ?"));
        key(&mut app, answer);
        assert!(!screen(&mut app, 80, 25).contains("(Y)es or (N)o ?"));
        if app.editor.block_transfer_position().is_some() {
            assert!(app.editor.check_block_transfer().unwrap());
            app.publish_transfer();
        }
        assert_eq!(bytes(&mut app), expected, "{answer:?}");
    }
}

#[test]
fn red_questions_need_y() {
    for (answer, length) in [(KeyCode::Char('y'), 6), (KeyCode::Char('n'), 8)] {
        let mut app = marked();
        app.key(KeyEvent::new(KeyCode::F(2), KeyModifiers::SHIFT));
        assert_eq!(
            colors(&mut app, "Delete block"),
            (Color::LightYellow, Color::Red)
        );
        key(&mut app, KeyCode::Enter);
        assert!(screen(&mut app, 80, 25).contains("Delete block"));
        assert_eq!(bytes(&mut app).len(), 8);
        key(&mut app, answer);
        assert!(!screen(&mut app, 80, 25).contains("Delete block"));
        assert_eq!(bytes(&mut app).len(), length, "{answer:?}");
    }
}

#[test]
fn a_progress_window_names_esc_only_while_it_can_stop() {
    for stops in [true, false] {
        let mut terminal = Terminal::new(TestBackend::new(80, 25)).unwrap();
        let mut close = Rect::default();
        let frame = terminal
            .draw(|frame| {
                let lines = vec![Line::raw("Searching")];
                close = render_progress(frame, frame.area(), lines, stops);
            })
            .unwrap();
        let rows: Vec<String> = frame
            .buffer
            .content
            .chunks(80)
            .map(|row| row.iter().map(|cell| cell.symbol()).collect())
            .collect();
        let lower = rows.iter().find(|row| row.contains('╚')).unwrap();
        let frame_text = lower.trim();
        assert_eq!(frame_text.contains("═ Esc ═"), stops, "{frame_text}");
        if stops {
            let left = frame_text.chars().take_while(|&cell| cell != ' ').count();
            let right = frame_text
                .chars()
                .rev()
                .take_while(|&cell| cell != ' ')
                .count();
            assert!(left.abs_diff(right) <= 1, "{frame_text}");
        }
        assert_eq!(rows.iter().any(|row| row.contains("[x]")), stops);
        assert_eq!(close.is_empty(), !stops);
    }
}

#[test]
fn a_window_names_only_unusual_keys() {
    // The file prompt names `*`, which is no file there. Enter and Esc do what
    // they always do, so neither this prompt nor Goto names them.
    let mut app = marked();
    app.key(KeyEvent::new(KeyCode::F(4), KeyModifiers::SHIFT));
    let print = screen(&mut app, 80, 25);
    assert!(
        print.contains(" Enter filename, '*' = save to clipboard "),
        "{print}"
    );
    let mut other = ui(b"ABC");
    other.dispatch(Command::SetMode(ViewMode::Hex));
    key(&mut other, KeyCode::F(5));
    for text in [print, screen(&mut other, 80, 25)] {
        for named in ["Enter applies", "Enter goes", "Esc ", "Escape "] {
            assert!(!text.contains(named), "{text}");
        }
    }
}
