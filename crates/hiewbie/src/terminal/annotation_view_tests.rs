use super::*;
use hiewbie_core::annotations::{
    AnnotationDialog, AnnotationValue, MarkColor, SavedColor, TextAnnotation,
};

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
            // HIEW's name prompt ignores F1 (FK-13); the comment has Help.
            if kind == TextAnnotation::Comment {
                key(&mut app, KeyCode::Esc);
            }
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
            // HIEW 8.63 marks a comment with a semicolon before its text.
            for (row, kind, glyph) in [(4, " ", "A"), (5, ";", "C")] {
                assert_eq!(frame[(18, row)].symbol(), kind);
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
            app.dispatch(Command::SetAnnotationColor(color.into()));
        }
        // A palette attribute sets both colors.
        app.dispatch(Command::Goto(FileOffset::new(5)));
        app.dispatch(Command::SetAnnotationColor(SavedColor::Attribute(0x4E)));
        app.dispatch(Command::Goto(FileOffset::new(0)));
        let marked = screen_cells(&mut app, 80, 25);
        for (fg, bg) in [
            (Color::LightYellow, Color::Blue),
            (Color::Black, Color::Cyan),
            (Color::LightGreen, Color::Blue),
            (Color::LightMagenta, Color::Blue),
            (Color::LightYellow, Color::Red),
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
    for _ in 0..4 {
        key(&mut app, KeyCode::Up);
    }
    key(&mut app, KeyCode::Enter);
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

/// The name and comment at a byte, as `h22_fields_and_list_keep_the_measured_columns_on_resize`
/// stages them.
fn named(source: &[u8], offset: u64, name: &str, comment: Option<&str>) -> Ui<MemorySource> {
    let mut app = ui(source);
    app.dispatch(Command::Goto(FileOffset::new(offset)));
    let texts = [
        (TextAnnotation::Name, Some(name)),
        (TextAnnotation::Comment, comment),
    ];
    for (kind, text) in texts {
        let Some(text) = text else { continue };
        app.dispatch(Command::OpenAnnotations(AnnotationDialog::Text(kind)));
        type_text(&mut app, text);
        key(&mut app, KeyCode::Enter);
    }
    app
}

fn row_text(frame: &Buffer, y: u16, from: u16, to: u16) -> String {
    (from..to).map(|x| frame[(x, y)].symbol()).collect()
}

#[test]
fn h22_hex_prints_the_name_and_comment_over_the_rows_as_hiew_does() {
    let source = b"0123456789ABCDEF".repeat(64);
    for (width, height) in [(80, 25), (100, 35)] {
        let mut app = named(&source, 4, "AlphaMix", Some("CommentOne"));
        let frame = screen_cells(&mut app, width, height);
        // The cursor is on the first row; the notes start four rows below
        // it, after the address, colon and space, black on gray.
        for (y, text) in [(5, "AlphaMix"), (6, "; CommentOne")] {
            assert_eq!(row_text(&frame, y, 12, 12 + text.len() as u16), text);
            for x in 12..12 + text.len() as u16 {
                assert_eq!(
                    (frame[(x, y)].fg, frame[(x, y)].bg),
                    (Color::Black, Color::Gray)
                );
            }
            assert_eq!(frame[(12 + text.len() as u16, y)].bg, Color::Blue);
        }
        assert_eq!(row_text(&frame, 5, 0, 12), "▓ 00000040: ");
        assert!(!row_text(&frame, height - 2, 0, width).contains("AlphaMix"));
        // Leaving the byte removes them; coming back shows them again.
        key(&mut app, KeyCode::Right);
        let away = screen(&mut app, width, height);
        assert!(!away.contains("AlphaMix") && !away.contains("CommentOne"));
        key(&mut app, KeyCode::Left);
        assert_eq!(screen_cells(&mut app, width, height), frame);
    }
}

#[test]
fn h22_hex_notes_move_above_the_cursor_near_the_last_row_and_stop_before_the_edge() {
    let source = b"0123456789ABCDEF".repeat(64);
    // HIEW 8.63 at 80x25: a cursor on screen row 18 puts the notes on rows
    // 22 and 23; from row 19 on they start four rows above the cursor.
    for (cursor_row, first) in [(18u16, 22u16), (19, 15), (23, 19)] {
        let offset = 16 * u64::from(cursor_row - 1);
        let mut app = named(&source, offset, "Bottom", Some("Note"));
        let frame = screen_cells(&mut app, 80, 25);
        assert_eq!(
            row_text(&frame, first, 12, 18),
            "Bottom",
            "row {cursor_row}"
        );
        assert_eq!(
            row_text(&frame, first + 1, 12, 18),
            "; Note",
            "row {cursor_row}"
        );
    }
    // A name alone uses the same rows.
    let mut app = named(&source, 16 * 18, "Alone", None);
    assert_eq!(
        row_text(&screen_cells(&mut app, 80, 25), 15, 12, 17),
        "Alone"
    );
    // The text stops two cells before the right edge.
    let long = "N".repeat(100);
    let mut app = named(&source, 4, &long, None);
    let frame = screen_cells(&mut app, 80, 25);
    assert_eq!(row_text(&frame, 5, 12, 78), "N".repeat(66));
    assert_ne!(frame[(78, 5)].symbol(), "N");
    // Narrow and short terminals clip the notes.
    for (width, height) in [(30, 8), (14, 6), (12, 4), (1, 1)] {
        let _ = screen(&mut app, width, height);
    }
}

#[test]
fn h22_alt_m_opens_the_measured_hiew_palette() {
    let source = b"0123456789ABCDEF".repeat(8);
    for (width, height, left, top) in [(80, 25, 13, 3), (100, 35, 23, 8)] {
        let mut app = ui(&source);
        app.dispatch(Command::Goto(FileOffset::new(4)));
        for code in [KeyCode::Char('*'), KeyCode::Right, KeyCode::Char('*')] {
            key(&mut app, code);
        }
        alt(&mut app, KeyCode::Char('m'));
        let frame = screen_cells(&mut app, width, height);
        let (right, bottom) = (left + 53, top + 18);
        assert_eq!(frame[(left, top)].symbol(), "╔");
        assert_eq!(frame[(right, bottom)].symbol(), "╝");
        assert_eq!(row_text(&frame, top - 1, right, right + 3), "[x]");
        let title = row_text(&frame, top, left, right + 1);
        assert_eq!(
            title
                .trim_matches('═')
                .trim_matches(['╔', '╗'])
                .trim_matches('═'),
            "As Is"
        );
        let footer_x = left + 22;
        assert_eq!(
            row_text(&frame, bottom, footer_x, footer_x + 9),
            "Color: 70"
        );
        for x in footer_x..footer_x + 9 {
            assert_eq!(
                (frame[(x, bottom)].fg, frame[(x, bottom)].bg),
                (Color::Black, Color::Gray)
            );
        }
        assert_eq!(
            row_text(&frame, top + 1, left + 1, right),
            "    00 01 02 03 04 05 06 07 08 09 0A 0B 0C 0D 0E 0F "
        );
        assert_eq!(
            row_text(&frame, top + 6, left + 1, right),
            " 40  @  A  B  C  D  E  F  G  H  I  J  K  L  M  N  O "
        );
        assert_eq!(row_text(&frame, top + 2, left + 1, left + 8), " 00    ");
        assert_eq!(
            (frame[(left + 1, top + 6)].fg, frame[(left + 1, top + 6)].bg),
            (Color::Black, Color::Gray)
        );
        // HIEW leaves every slot of the bar blank under the palette.
        let bar = row_text(&frame, height - 1, 0, width);
        assert!(
            bar.split_whitespace()
                .all(|slot| slot.parse::<u8>().is_ok()),
            "{bar}"
        );
        // The shadow falls two columns right of the surface.
        assert_eq!(frame[(right + 3, top + 1)].bg, Color::Black);
        // Smaller terminals clip the palette without losing its state.
        for (width, height) in [(57, 20), (30, 8), (12, 4), (1, 1)] {
            let _ = screen(&mut app, width, height);
        }
        assert!(screen(&mut app, 80, 25).contains("Color: 70"));
    }
}

#[test]
fn h22_palette_arrows_wrap_each_half_and_enter_keeps_any_of_the_256_attributes() {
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
    assert!(app.editor.block_selection().is_some());
    alt(&mut app, KeyCode::Char('m'));
    let color = |app: &mut Ui<MemorySource>| {
        let text = screen(app, 80, 25);
        let at = text.find("Color: ").unwrap() + 7;
        text[at..at + 2].to_owned()
    };
    for (code, expected) in [
        (KeyCode::Up, "60"),
        (KeyCode::Down, "70"),
        (KeyCode::Right, "71"),
        (KeyCode::Left, "70"),
        (KeyCode::Left, "7F"),
        (KeyCode::Right, "70"),
        (KeyCode::Home, "70"),
        (KeyCode::End, "70"),
        (KeyCode::Char('1'), "70"),
    ] {
        key(&mut app, code);
        assert_eq!(color(&mut app), expected, "{code:?}");
    }
    for _ in 0..7 {
        key(&mut app, KeyCode::Up);
    }
    assert_eq!(color(&mut app), "00");
    key(&mut app, KeyCode::Up);
    assert_eq!(color(&mut app), "F0");
    key(&mut app, KeyCode::Down);
    assert_eq!(color(&mut app), "00");
    // The palette's footer is drawn in the chosen attribute.
    for _ in 0..3 {
        key(&mut app, KeyCode::Down);
    }
    let frame = screen_cells(&mut app, 80, 25);
    assert_eq!(
        (frame[(35, 21)].fg, frame[(35, 21)].bg),
        (Color::Black, Color::Cyan)
    );
    // F1 explains the keys and Escape returns to the palette.
    key(&mut app, KeyCode::F(1));
    let help = screen(&mut app, 80, 25);
    assert!(
        help.contains("1E 30 1A 1D also open in old hiewbie"),
        "{help}"
    );
    key(&mut app, KeyCode::Esc);
    assert_eq!(color(&mut app), "30");
    // Any attribute applies, as in HIEW, and colors the block with it.
    key(&mut app, KeyCode::Right);
    key(&mut app, KeyCode::Enter);
    assert!(app.dialog.is_none());
    let entries = app.editor.annotations().entries();
    assert_eq!(entries.len(), 1);
    assert_eq!(
        entries[0].value,
        AnnotationValue::Color(SavedColor::Attribute(0x31))
    );
    assert_eq!(entries[0].anchor.offset, Some(4));
    assert_eq!(entries[0].anchor.length, 3);
    assert_eq!(app.editor.block_selection(), None);
    assert!(app.annotation_visit.dirty);
    // The named attributes keep their names. Page Up applies like Enter.
    for (attribute, expected, apply) in [
        (0x1E, SavedColor::Named(MarkColor::Yellow), KeyCode::Enter),
        (0x30, SavedColor::Named(MarkColor::Cyan), KeyCode::Enter),
        (0x1A, SavedColor::Named(MarkColor::Green), KeyCode::Enter),
        (0x1D, SavedColor::Named(MarkColor::Magenta), KeyCode::PageUp),
        (0x4F, SavedColor::Attribute(0x4F), KeyCode::PageUp),
        (0x00, SavedColor::Attribute(0x00), KeyCode::Enter),
    ] {
        let mut app = ui(&source);
        app.dispatch(Command::Goto(FileOffset::new(4)));
        app.mark_attribute = attribute;
        alt(&mut app, KeyCode::Char('m'));
        assert_eq!(color(&mut app), format!("{attribute:02X}"));
        key(&mut app, apply);
        assert!(app.dialog.is_none());
        let entries = app.editor.annotations().entries();
        assert_eq!(entries.len(), 1);
        assert_eq!(entries[0].value, AnnotationValue::Color(expected));
        // The next palette starts at the last chosen color, as in HIEW.
        alt(&mut app, KeyCode::Char('m'));
        assert_eq!(color(&mut app), format!("{attribute:02X}"));
        key(&mut app, KeyCode::Esc);
        assert_unchanged(&mut app, &source);
    }
}

#[test]
fn decode_comment_color_stays_on_immediates_and_comments() {
    // LEAVE, PUSHAD, PUSH 'DCBA', RET 4241h, NOP.
    let source = [
        0xc9, 0x60, 0x68, 0x41, 0x42, 0x43, 0x44, 0xc2, 0x41, 0x42, 0x90,
    ];
    for (offset, mnemonic) in [(0, "leave"), (1, "pushad")] {
        let mut app = named(&source, offset, "Label", Some("Check"));
        app.dispatch(Command::SetMode(ViewMode::Code));
        app.dispatch(Command::SetDecodeMode(Some(DecodeMode::X86_32)));
        app.dispatch(Command::Goto(FileOffset::new(0)));
        screen_cells(&mut app, 120, 25);
        app.dispatch(Command::Goto(FileOffset::new(offset)));
        let normal = screen_cells(&mut app, 120, 25);
        app.code_colors.comment = Some(0x2e);
        let frame = screen_cells(&mut app, 120, 25);
        assert!(row_text(&frame, 1 + offset as u16, 1, 120).contains(mnemonic));
        let noted = 1 + offset as u16;
        let text = row_text(&frame, noted, 1, 120);
        assert!(text.starts_with("Label:"), "{text}");
        assert!(text.contains(&format!("{mnemonic} ;Check")), "{text}");
        for (row, payload) in [(3, "'DCBA'"), (4, "'BA'"), (noted, "Check")] {
            let text = row_text(&frame, row, 0, 120);
            let (before, _) = text
                .split_once(payload)
                .unwrap_or_else(|| panic!("missing {payload} in {text}"));
            let start = before.chars().count();
            for x in 0..120 {
                let cell = &frame[(x, row)];
                if (start..start + payload.len()).contains(&usize::from(x)) {
                    assert_eq!(
                        (cell.fg, cell.bg),
                        (Color::LightYellow, Color::Green),
                        "{text} column {x}"
                    );
                } else {
                    assert_eq!(cell, &normal[(x, row)], "{text} column {x}");
                }
            }
        }
        for y in [3 - noted, 5, 6, 23] {
            for x in 0..120 {
                assert_eq!(frame[(x, y)], normal[(x, y)]);
            }
        }
        app.code_colors.comment = None;
        assert_eq!(screen_cells(&mut app, 120, 25), normal);
        app.code_colors.comment = Some(0x2e);
        app.notice("Pending notice");
        let notice = screen_cells(&mut app, 120, 25);
        assert!(row_text(&notice, 23, 1, 120).starts_with("Pending notice"));
        assert_ne!(notice[(10, 23)].bg, Color::Green);
        assert_eq!(bytes(&mut app), source);
        assert!(!app.editor.document().is_dirty());
    }
}

#[test]
fn comment_color_never_overrides_search_cursor_block_or_the_users_byte_mark() {
    // The same five bytes are printable text and PUSH 44434241h in Decode.
    let source = b"hABCD";
    for mode in [ViewMode::Hex, ViewMode::Text, ViewMode::Code] {
        let mut app = named(source, 0, "Main", Some("Note"));
        app.code_colors.comment = Some(0x2e);
        for at in [0, 1, 4] {
            app.dispatch(Command::Goto(FileOffset::new(at)));
            app.dispatch(Command::SetAnnotationColor(SavedColor::Attribute(0x4e)));
        }
        app.dispatch(Command::Goto(FileOffset::new(0)));
        app.dispatch(Command::ToggleBlock);
        app.dispatch(Command::Move(3));
        app.dispatch(Command::ToggleBlock);
        app.dispatch(Command::Goto(FileOffset::new(0)));
        app.dispatch(Command::SetMode(mode));
        if mode == ViewMode::Code {
            app.dispatch(Command::SetDecodeMode(Some(DecodeMode::X86_32)));
        }
        let x = match mode {
            ViewMode::Hex => [13, 16, 25],
            ViewMode::Text => [1, 2, 5],
            ViewMode::Code => [12, 14, 20],
        };
        let colors = |frame: &Buffer| {
            x.map(|col| {
                let cell = &frame[(col, 1)];
                (cell.fg, cell.bg)
            })
        };
        let hit = (Color::Blue, Color::Gray);
        let marked = (Color::LightYellow, Color::Magenta);
        let user = (Color::LightYellow, Color::Red);
        let frame = screen_cells(&mut app, 120, 25);
        let current = if mode == ViewMode::Text { marked } else { hit };
        assert_eq!(colors(&frame), [current, marked, user], "{mode:?}");
        if mode != ViewMode::Code {
            app.code_colors.comment = None;
            assert_eq!(screen_cells(&mut app, 120, 25), frame);
            app.code_colors.comment = Some(0x2e);
        }
        app.editor
            .start_search(SearchRequest::bytes(source.to_vec()).unwrap());
        app.advance_search();
        let frame = screen_cells(&mut app, 120, 25);
        let expected = if mode == ViewMode::Hex {
            [hit, marked, user]
        } else {
            [hit; 3]
        };
        assert_eq!(colors(&frame), expected, "{mode:?}");
        assert_unchanged(&mut app, source);
    }
}

#[test]
fn a_staged_byte_outranks_a_saved_mark_but_not_the_block() {
    let source = b"hABCD";
    for block in [true, false] {
        let mut app = ui(source);
        app.code_colors.comment = Some(0x2e);
        app.dispatch(Command::SetAnnotationColor(SavedColor::Attribute(0x4e)));
        if block {
            app.dispatch(Command::ToggleBlock);
            app.dispatch(Command::Move(1));
            app.dispatch(Command::ToggleBlock);
            app.dispatch(Command::Goto(FileOffset::new(0)));
        }
        key(&mut app, KeyCode::F(3));
        type_text(&mut app, "69");
        let frame = screen_cells(&mut app, 80, 25);
        let cell = &frame[(13, 1)];
        assert_eq!(cell.symbol(), "6");
        assert_eq!(cell.fg, Color::LightYellow);
        assert_eq!(cell.bg, if block { Color::Magenta } else { Color::Blue });
        assert!(app.editor.document().is_dirty());
        assert_eq!(bytes(&mut app), b"iABCD");
        key(&mut app, KeyCode::Esc);
        assert_unchanged(&mut app, source);
    }
}
