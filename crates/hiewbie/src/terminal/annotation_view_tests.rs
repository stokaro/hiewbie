use super::*;
use hiewbie_core::annotations::{AnnotationDialog, MarkColor, TextAnnotation};

#[test]
fn h22_fields_and_list_keep_the_measured_columns_on_resize() {
    for (width, height) in [(80, 25), (100, 35)] {
        let input = b"0123456789ABCDEF".repeat(8);
        let mut app = ui(&input);
        app.dispatch(Command::Goto(FileOffset::new(4)));
        let mut terminal = Terminal::new(TestBackend::new(width, height)).unwrap();
        let y = height / 2;
        for (kind, text) in [
            (TextAnnotation::Name, "AlphaMix"),
            (TextAnnotation::Comment, "CommentOne"),
        ] {
            app.dispatch(Command::OpenAnnotations(AnnotationDialog::Text(kind)));
            terminal.draw(|frame| app.render(frame)).unwrap();
            assert_eq!(terminal.get_cursor_position().unwrap(), (9, y).into());
            type_text(&mut app, text);
            let field = screen_cells(&mut app, width, height);
            assert_eq!(field[(7, y - 1)].symbol(), "╔");
            assert_eq!(field[(width - 8, y + 1)].symbol(), "╝");
            for x in 9..width - 9 {
                let cell = &field[(x, y)];
                assert_eq!((cell.fg, cell.bg), (Color::White, Color::Cyan));
            }
            key(&mut app, KeyCode::F(1));
            key(&mut app, KeyCode::Esc);
            terminal.draw(|frame| app.render(frame)).unwrap();
            assert_eq!(
                terminal.get_cursor_position().unwrap(),
                (9 + text.len() as u16, y).into()
            );
            assert_eq!(*terminal.backend().buffer(), field);
            key(&mut app, KeyCode::Enter);
        }
        app.dispatch(Command::OpenAnnotations(AnnotationDialog::Text(
            TextAnnotation::Name,
        )));
        type_text(&mut app, "DropMe");
        key(&mut app, KeyCode::Esc);
        app.dispatch(Command::Goto(FileOffset::new(6)));
        key(&mut app, KeyCode::F(12));
        for selected in [4, 5] {
            let frame = screen_cells(&mut app, width, height);
            assert_eq!(frame[(6, 3)].symbol(), "╔");
            assert_eq!(frame[(width - 7, height - 4)].symbol(), "╝");
            for (row, glyph) in [(4, "A"), (5, "C")] {
                assert_eq!(frame[(19, row)].symbol(), glyph);
                let colors = if row == selected {
                    (Color::White, Color::Black)
                } else {
                    (Color::Blue, Color::Cyan)
                };
                for x in 8..width - 8 {
                    let cell = &frame[(x, row)];
                    assert_eq!((cell.fg, cell.bg), colors, "{x},{row}");
                }
            }
            if selected == 4 {
                key(&mut app, KeyCode::Down);
            }
        }
        for (w, h) in [(44, 12), (24, 7), (8, 3), (1, 1)] {
            screen(&mut app, w, h);
        }
        key(&mut app, KeyCode::Enter);
        assert_eq!(app.editor.cursor().get(), 4);
        key(&mut app, KeyCode::Backspace);
        assert_eq!(app.editor.cursor().get(), 6);
        assert_unchanged(&mut app, &input);
    }
}

#[test]
fn all_kept_colors_distinguish_marked_bytes_in_every_native_view() {
    let source = [b'A'; 64];
    for mode in [ViewMode::Hex, ViewMode::Code, ViewMode::Text] {
        let mut app = ui(&source);
        app.dispatch(Command::SetMode(mode));
        let plain = screen_cells(&mut app, 80, 25);
        for (index, color) in [
            MarkColor::Yellow,
            MarkColor::Cyan,
            MarkColor::Green,
            MarkColor::Magenta,
        ]
        .into_iter()
        .enumerate()
        {
            app.dispatch(Command::Goto(FileOffset::new(index as u64 + 1)));
            app.dispatch(Command::SetAnnotationColor(color));
        }
        app.dispatch(Command::Goto(FileOffset::new(0)));
        let marked = screen_cells(&mut app, 80, 25);
        for (fg, bg) in [
            (Color::LightYellow, Color::Blue),
            (Color::Black, Color::Cyan),
            (Color::LightGreen, Color::Blue),
            (Color::LightMagenta, Color::Blue),
        ] {
            let found = marked.content.iter().zip(&plain.content).any(|(m, p)| {
                (p.fg, p.bg) == (Color::LightCyan, Color::Blue)
                    && (m.fg, m.bg) == (fg, bg)
                    && m.symbol() == p.symbol()
                    && !m.symbol().trim().is_empty()
            });
            assert!(found, "{mode:?} lacks {fg:?} on {bg:?}");
        }
        assert_unchanged(&mut app, &source);
    }
}

#[test]
fn h22_accepting_a_cleared_field_removes_only_the_existing_entry() {
    let source = b"0123456789ABCDEF";
    let mut app = ui(source);
    app.dispatch(Command::Goto(FileOffset::new(4)));
    let name = Command::OpenAnnotations(AnnotationDialog::Text(TextAnnotation::Name));
    let comment = Command::OpenAnnotations(AnnotationDialog::Text(TextAnnotation::Comment));
    for (open, value) in [(name, "AlphaMix"), (comment, "CommentOne")] {
        app.dispatch(open);
        type_text(&mut app, value);
        key(&mut app, KeyCode::Enter);
    }
    let before = app.editor.annotations().clone();
    app.annotation_visit.dirty = false;
    for (open, count, finish, remaining) in [
        (name, 8, KeyCode::Esc, 2),
        (name, 8, KeyCode::Enter, 1),
        (comment, 10, KeyCode::Enter, 0),
    ] {
        app.dispatch(open);
        for _ in 0..count {
            key(&mut app, KeyCode::Backspace);
        }
        key(&mut app, finish);
        assert!(app.dialog.is_none());
        assert_eq!(
            app.editor.annotations().entries(),
            &before.entries()[2 - remaining..]
        );
        assert_eq!(app.annotation_visit.dirty, remaining < 2);
        assert_eq!(app.editor.cursor().get(), 4);
        assert_unchanged(&mut app, source);
    }
    app.annotation_visit.dirty = false;
    app.dispatch(name);
    key(&mut app, KeyCode::Enter);
    assert!(screen(&mut app, 80, 25).contains("Enter text or use Delete in Names"));
    assert!(!app.annotation_visit.dirty);
    key(&mut app, KeyCode::Esc);
    assert!(app.editor.annotations().entries().is_empty());
}

#[test]
fn h22_confirming_a_color_exposes_the_whole_mark_and_cancel_keeps_the_block() {
    let source = b"0123456789ABCDEF".repeat(8);
    let mut app = ui(&source);
    app.dispatch(Command::Goto(FileOffset::new(4)));
    for code in [
        KeyCode::Char('*'),
        KeyCode::Right,
        KeyCode::Right,
        KeyCode::Char('*'),
    ] {
        key(&mut app, code);
    }
    let block = app.editor.block_selection().unwrap();
    assert_eq!(block.range.len, 3);
    alt(&mut app, KeyCode::Char('m'));
    key(&mut app, KeyCode::Esc);
    assert_eq!(app.editor.block_selection(), Some(block));
    assert!(app.editor.annotations().entries().is_empty());
    assert!(!app.annotation_visit.dirty);
    alt(&mut app, KeyCode::Char('m'));
    key(&mut app, KeyCode::Char('2'));
    assert!(app.editor.block_selection().is_none());
    assert!(app.annotation_visit.dirty);
    assert_eq!(app.editor.cursor().get(), 6);
    for _ in 0..3 {
        key(&mut app, KeyCode::Right);
    }
    let frame = screen_cells(&mut app, 80, 25);
    for x in [25, 28, 31] {
        let digit = &frame[(x, 1)];
        assert_eq!((digit.fg, digit.bg), (Color::Black, Color::Cyan));
    }
    alt(&mut app, KeyCode::Char('n'));
    assert_eq!(app.editor.cursor().get(), 4);
    key(&mut app, KeyCode::F(12));
    key(&mut app, KeyCode::Delete);
    key(&mut app, KeyCode::Esc);
    assert!(app.editor.annotations().entries().is_empty());
    assert_eq!(app.editor.cursor().get(), 4);
    assert_unchanged(&mut app, &source);
}
