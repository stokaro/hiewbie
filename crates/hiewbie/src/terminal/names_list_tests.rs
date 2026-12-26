//! The F12 Names list against the measured HIEW 8.63 window (FK-39).

use super::*;
use hiewbie_core::annotations::name_transfer::{ImportChoice, NameFormat, parse};
use hiewbie_core::annotations::{
    AnnotationDomain, AnnotationText, AnnotationValue, MarkColor, TextAnnotation,
};

/// HIEW's sample names in generated text: `zeta` at 0, `mid` at 2, the
/// comment `note` at 4 and `beta` at 6.
fn named(cursor: u64) -> (Ui<MemorySource>, Vec<u8>) {
    let source: Vec<u8> = (0..0x200u32)
        .map(|index| b'a' + (index % 26) as u8)
        .collect();
    let mut app = ui(&source);
    for (offset, kind, text) in [
        (0, TextAnnotation::Name, "zeta"),
        (2, TextAnnotation::Name, "mid"),
        (4, TextAnnotation::Comment, "note"),
        (6, TextAnnotation::Name, "beta"),
    ] {
        put(&mut app, offset, kind, text);
    }
    app.dispatch(Command::Goto(FileOffset::new(cursor)));
    (app, source)
}

fn put(app: &mut Ui<MemorySource>, offset: u64, kind: TextAnnotation, text: &str) {
    app.dispatch(Command::Goto(FileOffset::new(offset)));
    app.dispatch_checked(Command::SetAnnotationText {
        kind,
        domain: AnnotationDomain::File,
        text: AnnotationText::new(text).unwrap(),
        id: None,
    })
    .unwrap();
}

fn color_block(app: &mut Ui<MemorySource>) {
    app.dispatch(Command::SelectFileBlock(FileRange {
        offset: FileOffset::new(0x20),
        len: 4,
    }));
    app.dispatch_checked(Command::SetAnnotationColor(MarkColor::Green.into()))
        .unwrap();
}

fn text(frame: &ratatui::buffer::Buffer, y: u16, from: u16, to: u16) -> String {
    (from..to).map(|x| frame[(x, y)].symbol()).collect()
}

fn colors(frame: &ratatui::buffer::Buffer, x: u16, y: u16) -> (Color, Color) {
    (frame[(x, y)].fg, frame[(x, y)].bg)
}

/// The rows of Names at 80×25 from the first, without the frame.
fn rows(app: &mut Ui<MemorySource>) -> Vec<String> {
    let frame = screen_cells(app, 80, 25);
    (4..21)
        .map(|y| text(&frame, y, 8, 72).trim_end().to_owned())
        .take_while(|row| !row.is_empty())
        .collect()
}

/// The labels of the bar that HIEW 8.63 draws gray on cyan (37h).
fn unavailable(frame: &ratatui::buffer::Buffer, width: u16, height: u16) -> Vec<String> {
    let footer = text(frame, height - 1, 0, width);
    let mut labels = Vec::new();
    for slot in 1..=12u16 {
        if width <= 80 && slot > 10 {
            continue;
        }
        let Some(at) = footer.find(&format!("{slot:>2}")) else {
            continue;
        };
        // The digits are 07h; the label follows them.
        let start = at + 2;
        let label: String = footer[start..]
            .chars()
            .take_while(|c| !c.is_ascii_digit() && *c != ' ')
            .collect();
        if !label.is_empty()
            && colors(frame, start as u16, height - 1) == (Color::Gray, Color::Cyan)
        {
            labels.push(label);
        }
    }
    labels
}

fn caret(app: &mut Ui<MemorySource>, width: u16, height: u16) -> (u16, u16) {
    let mut terminal = Terminal::new(TestBackend::new(width, height)).unwrap();
    terminal.draw(|frame| app.render(frame)).unwrap();
    let position = terminal.get_cursor_position().unwrap();
    (position.x, position.y)
}

fn blank_bar(frame: &ratatui::buffer::Buffer, width: u16, height: u16) -> bool {
    text(frame, height - 1, 0, width)
        .chars()
        .all(|c| c.is_ascii_digit() || c == ' ')
}

#[test]
fn names_list_takes_the_hiew_frame_title_rows_and_footer() {
    for (width, height) in [(80u16, 25u16), (100, 35)] {
        let (mut app, source) = named(6);
        key(&mut app, KeyCode::F(12));
        assert!(!app.has_input_caret());
        let frame = screen_cells(&mut app, width, height);
        // HIEW 8.63 insets the frame six columns and three rows, puts the
        // close box above its right corner and the surface around it.
        let (right, bottom) = (width - 7, height - 4);
        assert_eq!(frame[(6, 3)].symbol(), "╔");
        assert_eq!(frame[(right, bottom)].symbol(), "╝");
        assert_eq!(text(&frame, 2, right, right + 3), "[x]");
        for (x, y) in [(4, 2), (width - 5, height - 3), (7, 4), (width - 8, 4)] {
            assert_eq!(colors(&frame, x, y), (Color::Black, Color::Cyan), "{x},{y}");
        }
        // The marker of the entries shown is the only title.
        assert_eq!(text(&frame, 3, 6, 11), "╔═+;═");
        assert_eq!(
            text(&frame, bottom, 6, right + 1),
            format!("╚{}╝", "═".repeat(usize::from(right - 7)))
        );
        // Sorted by text with the entry at the cursor selected: the address
        // marker at column 8, eight digits from column 9, then a space or the
        // semicolon of a comment at column 18 and the text from column 19.
        for (y, row) in [
            (4, " 00000006  beta"),
            (5, " 00000002  mid"),
            (6, " 00000004 ;note"),
            (7, " 00000000  zeta"),
        ] {
            assert_eq!(text(&frame, y, 8, 8 + row.len() as u16), row);
            let expected = if y == 4 {
                (Color::White, Color::Black)
            } else {
                (Color::Blue, Color::Cyan)
            };
            for x in 8..width - 8 {
                assert_eq!(colors(&frame, x, y), expected, "{x},{y}");
            }
        }
        for x in 8..width - 8 {
            assert_eq!(colors(&frame, x, 8), (Color::Black, Color::Cyan));
        }
        let footer = text(&frame, height - 1, 0, width);
        if width == 80 {
            assert_eq!(
                footer,
                " 1Help   2Coment 3Local  4Global 5Names  6Shift  7       8Clear  9Filter10Load  "
            );
        } else {
            assert!(footer.contains("11Store") && footer.contains("12Import"));
        }
        // A raw file has no local addresses to sort by.
        assert_eq!(unavailable(&frame, width, height), ["Local"]);
        assert_unchanged(&mut app, &source);
    }
}

#[test]
fn names_footer_follows_hiew_availability_for_an_empty_list_and_held_keys() {
    for (width, height) in [(80u16, 25u16), (100, 35)] {
        let mut app = ui(b"ABCD");
        key(&mut app, KeyCode::F(12));
        let frame = screen_cells(&mut app, width, height);
        let mut expected = vec!["Local", "Global", "Names", "Shift", "Clear"];
        if width > 80 {
            expected.push("Store");
            assert!(text(&frame, height - 1, 0, width).contains("12Import"));
        }
        assert_eq!(unavailable(&frame, width, height), expected);
        assert_eq!(text(&frame, 4, 8, 72).trim(), "");

        // Held Shift offers only Export, which has room from 100 columns.
        app.update_held_modifiers(KeyModifiers::SHIFT, true);
        let shifted = text(&screen_cells(&mut app, width, height), height - 1, 0, width);
        let labels: Vec<_> = shifted
            .split(|c: char| c.is_ascii_digit() || c == ' ')
            .filter(|label| !label.is_empty())
            .collect();
        let export: &[&str] = if width > 80 { &["Export"] } else { &[] };
        assert_eq!(labels, export);
        app.update_held_modifiers(KeyModifiers::NONE, false);
        app.update_held_modifiers(KeyModifiers::ALT, true);
        assert!(blank_bar(
            &screen_cells(&mut app, width, height),
            width,
            height
        ));
        app.update_held_modifiers(KeyModifiers::NONE, false);

        // The keys of an empty list do nothing.
        for slot in [3, 4, 5, 6, 8] {
            key(&mut app, KeyCode::F(slot));
            assert_eq!(screen_cells(&mut app, width, height), frame, "F{slot}");
        }
        key(&mut app, KeyCode::Down);
        key(&mut app, KeyCode::Enter);
        assert_eq!(screen_cells(&mut app, width, height), frame);
        key(&mut app, KeyCode::Esc);
        assert!(app.dialog.is_none());
        assert_unchanged(&mut app, b"ABCD");
    }
}

#[test]
fn names_f2_hides_comments_then_names_and_f3_to_f5_sort_as_hiew_does() {
    let (mut app, source) = named(3);
    key(&mut app, KeyCode::F(12));
    // With no entry at the cursor HIEW 8.63 selects the first row.
    let frame = screen_cells(&mut app, 80, 25);
    assert_eq!(colors(&frame, 8, 4), (Color::White, Color::Black));
    let all = [
        " 00000006  beta",
        " 00000002  mid",
        " 00000004 ;note",
        " 00000000  zeta",
    ];
    assert_eq!(rows(&mut app), all);
    for (marker, shown) in [
        ("-;", vec![all[0], all[1], all[3]]),
        (";;", vec![all[2]]),
        ("+;", all.to_vec()),
    ] {
        key(&mut app, KeyCode::F(2));
        let frame = screen_cells(&mut app, 80, 25);
        assert_eq!(text(&frame, 3, 7, 10), format!("═{marker}"));
        assert_eq!(rows(&mut app), shown);
    }
    // F4 sorts by file offset and keeps the selected row, F3 does nothing on
    // a raw file, and F5 sorts by name again.
    key(&mut app, KeyCode::Down);
    key(&mut app, KeyCode::F(4));
    let global = [all[3], all[1], all[2], all[0]];
    assert_eq!(rows(&mut app), global);
    let frame = screen_cells(&mut app, 80, 25);
    assert_eq!(colors(&frame, 8, 5), (Color::White, Color::Black));
    key(&mut app, KeyCode::F(3));
    assert_eq!(rows(&mut app), global);
    key(&mut app, KeyCode::F(5));
    assert_eq!(rows(&mut app), all);
    // The order and the entries shown stay for the next opening.
    key(&mut app, KeyCode::F(4));
    key(&mut app, KeyCode::F(2));
    key(&mut app, KeyCode::Esc);
    key(&mut app, KeyCode::F(12));
    assert_eq!(rows(&mut app), [all[3], all[1], all[0]]);
    assert_unchanged(&mut app, &source);
}

#[test]
fn names_f9_filters_with_wildcards_and_shows_the_pattern_in_the_bottom_frame() {
    for (width, height) in [(80u16, 25u16), (100, 35)] {
        let (mut app, source) = named(6);
        key(&mut app, KeyCode::F(12));
        key(&mut app, KeyCode::F(9));
        // A gray 48 by 5 window over a dimmed shadow, its title without
        // spaces and a 40-cell field with the caret at its start.
        let (x, y) = ((width - 48) / 2, (height - 5) / 2);
        let frame = screen_cells(&mut app, width, height);
        assert_eq!(text(&frame, y + 1, x + 2, x + 19), "╔═══════════════E");
        assert_eq!(text(&frame, y + 1, x + 17, x + 30), "═Enter filter");
        assert_eq!(text(&frame, y + 2, x + 4, x + 44), "░".repeat(40));
        assert_eq!(colors(&frame, x + 4, y + 2), (Color::White, Color::Cyan));
        assert_eq!(colors(&frame, x, y + 2), (Color::Black, Color::Gray));
        assert_eq!(text(&frame, y, x + 45, x + 48), "[x]");
        assert!(app.has_input_caret());
        assert_eq!(caret(&mut app, width, height), (x + 4, y + 2));
        let footer = text(&frame, height - 1, 0, width);
        assert!(footer.starts_with(" 1Help ") && !footer.contains("Coment"));
        assert!(unavailable(&frame, width, height).is_empty());

        type_text(&mut app, "*eta");
        key(&mut app, KeyCode::Enter);
        assert_eq!(rows(&mut app), [" 00000006  beta", " 00000000  zeta"]);
        let frame = screen_cells(&mut app, width, height);
        let at = 7 + (width - 14 - 4) / 2;
        assert_eq!(text(&frame, height - 4, at - 1, at + 5), "═*eta═");

        // The filter comes back with the caret after it; a letter replaces it.
        key(&mut app, KeyCode::F(9));
        assert_eq!(caret(&mut app, width, height), (x + 8, y + 2));
        type_text(&mut app, "b");
        key(&mut app, KeyCode::Enter);
        assert!(rows(&mut app).is_empty());
        // Escape keeps the filter; an empty one shows everything.
        key(&mut app, KeyCode::F(9));
        key(&mut app, KeyCode::PageUp);
        key(&mut app, KeyCode::Esc);
        assert!(rows(&mut app).is_empty());
        key(&mut app, KeyCode::F(9));
        key(&mut app, KeyCode::PageUp);
        key(&mut app, KeyCode::Enter);
        assert_eq!(rows(&mut app).len(), 4);
        // The text of a comment counts, and a question mark is one character.
        key(&mut app, KeyCode::F(9));
        type_text(&mut app, "N?TE");
        key(&mut app, KeyCode::Enter);
        assert_eq!(rows(&mut app), [" 00000004 ;note"]);
        assert_unchanged(&mut app, &source);
    }
}

#[test]
fn names_typed_letters_select_the_first_match_under_the_list_as_in_hiew() {
    for (width, height) in [(80u16, 25u16), (100, 35)] {
        let (mut app, source) = named(6);
        key(&mut app, KeyCode::F(12));
        let selected = |app: &mut Ui<MemorySource>| {
            let frame = screen_cells(app, width, height);
            (4..8)
                .find(|&y| colors(&frame, 8, y) == (Color::White, Color::Black))
                .map(|y| text(&frame, y, 19, 23))
        };
        let search =
            |app: &mut Ui<MemorySource>| text(&screen_cells(app, width, height), height - 3, 8, 40);
        type_text(&mut app, "z");
        assert_eq!(selected(&mut app).as_deref(), Some("zeta"));
        assert_eq!(search(&mut app), format!("z{}", "░".repeat(31)));
        let frame = screen_cells(&mut app, width, height);
        assert_eq!(colors(&frame, 8, height - 3), (Color::Black, Color::Cyan));
        assert_eq!(colors(&frame, 39, height - 3), (Color::Black, Color::Cyan));
        // A letter that matches nothing forgets the letters.
        type_text(&mut app, "x");
        assert_eq!(selected(&mut app).as_deref(), Some("zeta"));
        assert_eq!(search(&mut app).trim(), "");
        // Backspace with nothing typed selects the first row.
        key(&mut app, KeyCode::Backspace);
        assert_eq!(selected(&mut app).as_deref(), Some("beta"));
        type_text(&mut app, "M");
        assert_eq!(selected(&mut app).as_deref(), Some("mid "));
        // Moving forgets the letters; the text of a comment counts.
        key(&mut app, KeyCode::Down);
        assert_eq!(search(&mut app).trim(), "");
        type_text(&mut app, "n");
        assert_eq!(selected(&mut app).as_deref(), Some("note"));
        key(&mut app, KeyCode::Enter);
        assert!(app.dialog.is_none());
        assert_eq!(app.editor.cursor(), FileOffset::new(4));
        // Reopening selects the entry at the cursor.
        key(&mut app, KeyCode::F(12));
        assert_eq!(selected(&mut app).as_deref(), Some("note"));
        assert_unchanged(&mut app, &source);
    }
}

#[test]
fn names_f6_shifts_the_names_from_the_selected_one_and_reports_the_count() {
    let (mut app, source) = named(6);
    put(&mut app, 0x10, TextAnnotation::Name, "far");
    color_block(&mut app);
    app.dispatch(Command::Goto(FileOffset::new(6)));
    app.annotation_visit.dirty = false;
    key(&mut app, KeyCode::F(12));
    key(&mut app, KeyCode::F(6));
    // HIEW 8.63: a 23 by 5 gray window, its title in the top frame and a
    // 15-cell field with `+0` and the caret after it.
    let frame = screen_cells(&mut app, 80, 25);
    assert_eq!(text(&frame, 11, 30, 49), "╔═ Shift globals ═╗");
    assert_eq!(text(&frame, 12, 32, 47), format!("+0{}", "░".repeat(13)));
    assert_eq!(colors(&frame, 32, 12), (Color::White, Color::Cyan));
    assert_eq!(colors(&frame, 28, 12), (Color::Black, Color::Gray));
    assert_eq!(text(&frame, 10, 48, 51), "[x]");
    assert!(blank_bar(&frame, 80, 25));
    assert_eq!(caret(&mut app, 80, 25), (34, 12));
    // Escape moves nothing.
    let before = app.editor.annotations().clone();
    key(&mut app, KeyCode::Esc);
    assert_eq!(app.editor.annotations(), &before);

    // The first digit replaces `+0`; the distance is hexadecimal. HIEW 8.63
    // moves the entries at and after the selected one, `beta` at 6.
    key(&mut app, KeyCode::F(6));
    type_text(&mut app, "a");
    key(&mut app, KeyCode::Enter);
    let frame = screen_cells(&mut app, 80, 25);
    assert_eq!(
        text(&frame, 12, 19, 61),
        "         2 names has been shifted         "
    );
    assert_eq!(colors(&frame, 16, 12), (Color::LightYellow, Color::Red));
    assert_eq!(text(&frame, 11, 18, 19), "╔");
    assert!(blank_bar(&frame, 80, 25));
    // HIEW 8.63 redraws the list only when the message closes.
    assert_eq!(text(&frame, 4, 8, 23), " 00000006  beta");
    let anchors: Vec<_> = app
        .editor
        .annotations()
        .entries()
        .iter()
        .map(|entry| {
            (
                entry.anchor.offset.expect("file-backed fixture"),
                entry.anchor.length,
            )
        })
        .collect();
    assert_eq!(
        anchors,
        [(0, 1), (2, 1), (4, 1), (0x10, 1), (0x1a, 1), (0x20, 4)]
    );
    assert!(app.annotation_visit.dirty);
    // Any key closes the message and does nothing else.
    key(&mut app, KeyCode::F(6));
    assert!(matches!(
        app.dialog,
        Some(Dialog::Annotations(annotations::Panel::List {
            prompt: None,
            ..
        }))
    ));
    assert_eq!(rows(&mut app)[0], " 00000010  beta");

    // A distance outside the file or a bad number moves nothing.
    let before = app.editor.annotations().clone();
    for (distance, message) in [
        ("-11", "A name would move outside the file"),
        ("1E6", "A name would move outside the file"),
        ("+x", "Invalid number"),
        ("1At", "Invalid number"),
    ] {
        key(&mut app, KeyCode::F(6));
        type_text(&mut app, distance);
        key(&mut app, KeyCode::Enter);
        assert!(screen(&mut app, 80, 25).contains(message), "{distance}");
        assert_eq!(app.editor.annotations(), &before);
        key(&mut app, KeyCode::Esc);
    }
    // A `t` after the digits makes the distance decimal.
    key(&mut app, KeyCode::F(6));
    type_text(&mut app, "-10t");
    key(&mut app, KeyCode::Enter);
    assert!(screen(&mut app, 80, 25).contains("2 names has been shifted"));
    assert_eq!(app.editor.annotations().entries()[3].anchor.offset, Some(6));
    assert_eq!(app.editor.annotations().entries()[0].anchor.offset, Some(0));
    assert_unchanged(&mut app, &source);
}

#[test]
fn names_f8_asks_to_save_changed_names_and_clears_them_on_every_answer() {
    let (mut app, _) = named(6);
    color_block(&mut app);
    key(&mut app, KeyCode::F(12));
    key(&mut app, KeyCode::F(8));
    let frame = screen_cells(&mut app, 80, 25);
    assert_eq!(
        text(&frame, 12, 19, 61),
        "    Names are changed. Save to file ?     "
    );
    assert_eq!(text(&frame, 13, 31, 48), " (Y)es or (N)o ? ");
    assert_eq!(colors(&frame, 16, 12), (Color::LightYellow, Color::Red));
    assert!(blank_bar(&frame, 80, 25));
    // Other keys leave the question; Y offers F11 Store first.
    key(&mut app, KeyCode::Char('q'));
    assert_eq!(screen_cells(&mut app, 80, 25), frame);
    key(&mut app, KeyCode::Char('y'));
    let field = text(&screen_cells(&mut app, 80, 25), 12, 9, 71);
    assert!(
        field.trim_end_matches('░').ends_with("fixture.names"),
        "{field}"
    );
    assert_eq!(app.editor.annotations().entries().len(), 5);
    // Escape at that prompt still clears the names.
    key(&mut app, KeyCode::Esc);
    assert_eq!(rows(&mut app), [" 00000020  ■■ Green  length 4"]);
    // HIEW 8.63 clears the names after Escape as after No.
    for answer in [KeyCode::Esc, KeyCode::Char('n')] {
        let (mut app, _) = named(6);
        key(&mut app, KeyCode::F(12));
        key(&mut app, KeyCode::F(8));
        key(&mut app, answer);
        assert!(rows(&mut app).is_empty());
        assert!(app.editor.annotations().entries().is_empty());
        assert!(app.annotation_visit.dirty);
    }
    // Saved names go at once, and the color mark stays.
    let (mut app, source) = named(6);
    color_block(&mut app);
    app.names_stored();
    app.annotation_visit.dirty = false;
    key(&mut app, KeyCode::F(12));
    key(&mut app, KeyCode::F(8));
    assert!(
        app.editor
            .annotations()
            .entries()
            .iter()
            .all(|entry| matches!(entry.value, AnnotationValue::Color(_)))
    );
    assert_eq!(rows(&mut app), [" 00000020  ■■ Green  length 4"]);
    assert!(app.annotation_visit.dirty);
    assert_unchanged(&mut app, &source);
}

#[test]
fn virtual_only_names_mark_the_list_and_decode_and_never_navigate_to_a_file_byte() {
    let mut source = pe_fixture();
    source[0x190..0x194].copy_from_slice(&0x300u32.to_le_bytes());
    // At VA 140001000, MOV EAX, [RIP + 1FAh] reads the first zero-fill byte.
    source[0x200..0x206].copy_from_slice(&[0x8b, 0x05, 0xfa, 0x01, 0, 0]);
    for (width, height) in [(80, 25), (100, 35)] {
        let mut app = ui(&source);
        app.dispatch(Command::SetMode(ViewMode::Hex));
        put(&mut app, 0x200, TextAnnotation::Name, "buffer");
        key(&mut app, KeyCode::F(12));
        key(&mut app, KeyCode::F(6));
        type_text(&mut app, "200");
        key(&mut app, KeyCode::Enter);
        key(&mut app, KeyCode::Esc);
        let names = screen(&mut app, width, height);
        assert!(
            names.contains(".00000001`40001200  [virtual] buffer"),
            "{names}"
        );
        let annotations = app.editor.annotations().clone();
        let cursor = app.editor.cursor();
        key(&mut app, KeyCode::Enter);
        let error = screen(&mut app, width, height);
        assert!(
            error.contains("Virtual-only name has no file offset"),
            "{error}"
        );
        assert_eq!(app.editor.cursor(), cursor);
        assert_eq!(app.editor.annotations(), &annotations);
        key(&mut app, KeyCode::Esc);
        key(&mut app, KeyCode::Esc);
        app.dispatch(Command::SetMode(ViewMode::Code));
        app.top = 0x200;
        let code = screen(&mut app, width, height);
        assert!(
            code.lines()
                .any(|line| line.contains("mov") && line.contains("[virtual] buffer")),
            "{code}"
        );
        app.symbolic_operands = false;
        assert!(!screen(&mut app, width, height).contains("buffer"));
        assert_eq!(app.editor.cursor(), cursor);
        assert_eq!(app.editor.annotations(), &annotations);
        assert_unchanged(&mut app, &source);
    }
}

#[test]
fn names_of_an_image_show_local_addresses_and_sort_and_shift_them() {
    let source = pe_fixture();
    let mut app = ui(&source);
    app.dispatch(Command::SetMode(ViewMode::Hex));
    put(&mut app, 0x204, TextAnnotation::Name, "after");
    put(&mut app, 0x200, TextAnnotation::Name, "start");
    put(&mut app, 0x201, TextAnnotation::Comment, "cmt");
    key(&mut app, KeyCode::F(12));
    // HIEW 8.63 marks local addresses with a dot and offers F3, not F4.
    assert_eq!(
        rows(&mut app),
        [
            ".00000001`40001004  after",
            ".00000001`40001001 ;cmt",
            ".00000001`40001000  start",
        ]
    );
    let frame = screen_cells(&mut app, 80, 25);
    assert_eq!(unavailable(&frame, 80, 25), ["Global"]);
    key(&mut app, KeyCode::F(4));
    key(&mut app, KeyCode::F(3));
    assert_eq!(rows(&mut app)[0], ".00000001`40001000  start");
    // The selection stays on `cmt`, the entry at the cursor: F6 moves it
    // and the entries at higher local addresses.
    key(&mut app, KeyCode::F(6));
    assert!(screen(&mut app, 80, 25).contains("═ Shift locals ═"));
    type_text(&mut app, "8");
    key(&mut app, KeyCode::Enter);
    assert!(screen(&mut app, 80, 25).contains("2 names has been shifted"));
    key(&mut app, KeyCode::Esc);
    assert_eq!(
        rows(&mut app),
        [
            ".00000001`40001000  start",
            ".00000001`40001009 ;cmt",
            ".00000001`4000100C  after",
        ]
    );
    assert_eq!(
        app.editor.annotations().entries()[1].anchor.offset,
        Some(0x200)
    );
    assert_eq!(
        app.editor.annotations().entries()[2].anchor.offset,
        Some(0x209)
    );
    assert_unchanged(&mut app, &source);
}

#[test]
fn names_of_a_raw_file_move_through_its_addresses() {
    let image = [
        4, 0x20, 0x55, 0x30, 1, 0x28, 3, 0x19, 0x23, 0x21, 0, 0x28, 8, 0,
    ];
    for (pic, base, before, after, moved) in [
        (true, 0, ".00000001 ;here", ".00000002 ;here", 4),
        (true, 0x100, ".00000101 ;here", ".00000102 ;here", 4),
        (false, 0x100, ".00000102 ;here", ".00000103 ;here", 3),
    ] {
        let mut app = super::extensions_tests::with_decoder(&image, "plugins/pic/pic.hxe", 0);
        if pic {
            // The first decoder of the package, pic.p16.
            press(&mut app, KeyCode::Char('a'), KeyModifiers::CONTROL);
            key(&mut app, KeyCode::Char('7'));
            key(&mut app, KeyCode::Enter);
        } else {
            app.dispatch(Command::SetDecodeMode(Some(DecodeMode::X86_32)));
        }
        app.dispatch(Command::SetRawBase(VirtualAddress::new(base)));
        put(&mut app, 2, TextAnnotation::Comment, "here");
        key(&mut app, KeyCode::F(12));
        assert_eq!(rows(&mut app), [before]);
        let frame = screen_cells(&mut app, 80, 25);
        assert_eq!(unavailable(&frame, 80, 25), ["Global"]);
        key(&mut app, KeyCode::F(6));
        assert!(screen(&mut app, 80, 25).contains("═ Shift locals ═"));
        type_text(&mut app, "1");
        key(&mut app, KeyCode::Enter);
        let shifted = screen(&mut app, 80, 25);
        assert!(shifted.contains("1 names has been shifted"), "{shifted}");
        key(&mut app, KeyCode::Esc);
        assert_eq!(rows(&mut app), [after]);
        let entry = &app.editor.annotations().entries()[0];
        assert_eq!(entry.anchor.offset, Some(moved));
        assert_unchanged(&mut app, &image);
    }
}

/// H22-15, an approved addition: color marks stay in Names with a swatch,
/// and Ctrl+F2 shows every entry, names and comments only, or color marks
/// only.
#[test]
fn names_ctrl_f2_cycles_names_and_color_marks_shown_with_a_swatch() {
    let (mut app, source) = named(6);
    color_block(&mut app);
    app.dispatch(Command::SelectFileBlock(FileRange {
        offset: FileOffset::new(0x30),
        len: 2,
    }));
    app.dispatch_checked(Command::SetAnnotationColor(
        hiewbie_core::annotations::SavedColor::Attribute(0x4F),
    ))
    .unwrap();
    key(&mut app, KeyCode::F(12));
    key(&mut app, KeyCode::F(4));
    let all = [
        " 00000000  zeta",
        " 00000002  mid",
        " 00000004 ;note",
        " 00000006  beta",
        " 00000020  ■■ Green  length 4",
        " 00000030  ■■ Color 4F  length 2",
    ];
    assert_eq!(rows(&mut app), all);
    for (width, height) in [(80u16, 25u16), (100, 35)] {
        let frame = screen_cells(&mut app, width, height);
        assert_eq!(text(&frame, 3, 6, 10), "╔═+;");
        assert_eq!(frame[(10, 3)].symbol(), "═");
        // The swatch takes the mark's palette attribute; the rest of the
        // row keeps the list colors.
        for (y, attribute) in [(8u16, 0x1Au8), (9, 0x4F)] {
            let swatch = super::render::dos_style(attribute);
            for x in [19, 20] {
                assert_eq!(frame[(x, y)].symbol(), "■");
                assert_eq!(
                    colors(&frame, x, y),
                    (swatch.fg.unwrap(), swatch.bg.unwrap())
                );
            }
            assert_eq!(colors(&frame, 22, y), (Color::Blue, Color::Cyan));
        }
    }
    // Ctrl+F2 lists names and comments, then color marks, then all again.
    control(&mut app, KeyCode::F(2));
    assert_eq!(rows(&mut app), all[..4]);
    let frame = screen_cells(&mut app, 80, 25);
    assert_eq!(text(&frame, 3, 6, 18), "╔═+;═ Names ");
    control(&mut app, KeyCode::F(2));
    assert_eq!(rows(&mut app), all[4..]);
    for (width, height) in [(80u16, 25u16), (100, 35)] {
        let frame = screen_cells(&mut app, width, height);
        assert_eq!(text(&frame, 3, 6, 19), "╔═+;═ Colors ");
    }
    // F2 still applies: no comment is a color mark.
    key(&mut app, KeyCode::F(2));
    key(&mut app, KeyCode::F(2));
    assert!(rows(&mut app).is_empty());
    key(&mut app, KeyCode::F(2));
    control(&mut app, KeyCode::F(2));
    assert_eq!(rows(&mut app), all);
    // Delete still removes a selected color mark (H22-05).
    key(&mut app, KeyCode::End);
    key(&mut app, KeyCode::Delete);
    assert_eq!(rows(&mut app), all[..5]);
    assert_unchanged(&mut app, &source);
}

/// H22-11 and H22-12, approved additions: the keys of hiewbie's own Names
/// functions.
#[test]
fn names_ctrl_layer_keeps_bookmarks_reconciliation_and_reattach() {
    let (mut app, source) = named(6);
    key(&mut app, KeyCode::F(12));
    app.update_held_modifiers(KeyModifiers::CONTROL, true);
    let frame = screen_cells(&mut app, 80, 25);
    let footer = text(&frame, 24, 0, 80);
    assert!(
        footer.starts_with(" 1       2Colors 3Bkmark 4Recon  5Attach 6Info "),
        "{footer}"
    );
    assert_eq!(unavailable(&frame, 80, 25), ["Recon"]);
    app.update_held_modifiers(KeyModifiers::NONE, false);
    control(&mut app, KeyCode::F(3));
    assert!(app.editor.persistent_bookmarks().is_some());
    control(&mut app, KeyCode::F(3));
    assert!(app.editor.persistent_bookmarks().is_none());
    // Ctrl+F5 moves the selected entry to the cursor.
    app.annotation_visit.dirty = false;
    control(&mut app, KeyCode::F(5));
    assert!(app.annotation_visit.dirty);
    assert_eq!(rows(&mut app)[0], " 00000006  beta");
    key(&mut app, KeyCode::Down);
    control(&mut app, KeyCode::F(5));
    assert_eq!(rows(&mut app)[1], " 00000006  mid");

    // A sidecar of another revision lists its entries gray until Ctrl+F4.
    let mut stale = app.editor.annotations().clone();
    stale.mark_stale();
    app.editor.replace_annotations(stale).unwrap();
    app.annotation_visit.set_stale();
    let frame = screen_cells(&mut app, 80, 25);
    assert_eq!(colors(&frame, 8, 4), (Color::Gray, Color::Cyan));
    assert_eq!(unavailable(&frame, 80, 25), ["Local", "Load"]);
    key(&mut app, KeyCode::Enter);
    assert!(screen(&mut app, 80, 25).contains("Stale annotation"));
    key(&mut app, KeyCode::Esc);
    control(&mut app, KeyCode::F(4));
    assert!(screen(&mut app, 80, 25).contains("Keep its entries for manual reattachment ?"));
    key(&mut app, KeyCode::Char('y'));
    assert!(!app.annotation_visit.is_stale());
    assert!(screen(&mut app, 80, 25).contains("Ctrl-F5 moves the selected entry"));
    key(&mut app, KeyCode::Esc);
    control(&mut app, KeyCode::F(5));
    assert!(!app.editor.annotations().entries()[1].anchor.stale);
    let frame = screen_cells(&mut app, 80, 25);
    assert_eq!(colors(&frame, 8, 4), (Color::Gray, Color::Cyan));
    assert_unchanged(&mut app, &source);
}

#[test]
fn names_sort_ignores_the_letter_case_as_in_hiew() {
    let source = vec![b'a'; 0x20];
    let mut app = ui(&source);
    for (offset, name) in ["Zed", "adam", "Bert", "_under", "1num", "Alice", "bob"]
        .into_iter()
        .enumerate()
    {
        put(&mut app, offset as u64, TextAnnotation::Name, name);
    }
    key(&mut app, KeyCode::F(12));
    let names: Vec<String> = rows(&mut app)
        .iter()
        .map(|row| row[11..].to_owned())
        .collect();
    assert_eq!(
        names,
        ["1num", "_under", "adam", "Alice", "Bert", "bob", "Zed"]
    );
}

#[test]
fn names_page_keys_turn_whole_pages_as_in_hiew() {
    let source = vec![b'a'; 0x400];
    for (width, height) in [(80u16, 25u16), (100, 35)] {
        let mut app = ui(&source);
        for index in 0..40u64 {
            put(
                &mut app,
                0x10 * index,
                TextAnnotation::Name,
                &format!("n{index:02}"),
            );
        }
        app.dispatch(Command::Goto(FileOffset::new(0)));
        key(&mut app, KeyCode::F(12));
        let page = height - 8;
        // The first shown entry and the selected one.
        let view = |app: &mut Ui<MemorySource>| {
            let frame = screen_cells(app, width, height);
            let first = text(&frame, 4, 19, 22);
            let selected = (4..4 + page)
                .find(|&y| colors(&frame, 8, y) == (Color::White, Color::Black))
                .map(|y| text(&frame, y, 19, 22))
                .unwrap();
            (first, selected)
        };
        let name = |index: u16| format!("n{index:02}");
        let (last, max_top) = (39, 40 - page);
        assert_eq!(view(&mut app), (name(0), name(0)));
        // Page Down turns a page, at most to the last full page, and selects
        // the last shown entry.
        let top = page.min(max_top);
        key(&mut app, KeyCode::PageDown);
        assert_eq!(
            view(&mut app),
            (name(top), name((top + page - 1).min(last)))
        );
        key(&mut app, KeyCode::PageDown);
        assert_eq!(view(&mut app), (name(max_top), name(last)));
        // Page Up turns back and selects the first shown entry.
        let top = max_top.saturating_sub(page);
        key(&mut app, KeyCode::PageUp);
        assert_eq!(view(&mut app), (name(top), name(top)));
        key(&mut app, KeyCode::Down);
        key(&mut app, KeyCode::Down);
        key(&mut app, KeyCode::PageUp);
        let top = top.saturating_sub(page);
        assert_eq!(view(&mut app), (name(top), name(top)));
        // Up above the first shown entry scrolls by one.
        key(&mut app, KeyCode::End);
        assert_eq!(view(&mut app), (name(max_top), name(last)));
        key(&mut app, KeyCode::Up);
        assert_eq!(view(&mut app), (name(max_top), name(last - 1)));
        key(&mut app, KeyCode::PageUp);
        let top = max_top.saturating_sub(page);
        assert_eq!(view(&mut app), (name(top), name(top)));
        if top > 0 {
            key(&mut app, KeyCode::Up);
            assert_eq!(view(&mut app), (name(top - 1), name(top - 1)));
        }
        key(&mut app, KeyCode::Home);
        assert_eq!(view(&mut app), (name(0), name(0)));
    }
}

/// The function at 290h with the exports `Zeta` and `Alpha` and the alias
/// `Shape_Draw`.
fn aliased() -> (Ui<MemorySource>, Vec<u8>) {
    let names = ["Start", "Zeta", "Alpha", "Last", "gCounter", "NoFileBytes"];
    let image = super::code_names::named_dll(false, &[0xc3], names);
    let mut app = ui(&image);
    app.dispatch(Command::SetMode(ViewMode::Code));
    put(&mut app, 0x290, TextAnnotation::Name, "Shape_Draw");
    (app, image)
}

fn press(app: &mut Ui<MemorySource>, code: KeyCode, modifiers: KeyModifiers) {
    let _ = app.key(KeyEvent::new(code, modifiers));
}

#[test]
fn a_name_at_an_exported_address_is_an_alias() {
    for (width, height) in [(80, 25), (100, 35)] {
        let (mut app, image) = aliased();
        let shown = |app: &mut Ui<MemorySource>, at: u64| {
            app.dispatch(Command::Goto(FileOffset::new(at)));
            app.top = 0x280;
            screen(app, width, height)
        };
        let row = |app: &mut Ui<MemorySource>| {
            let code = shown(app, 0x280);
            ["Shape_Draw:", "Alpha:", "Zeta:"].map(|name| code.contains(name))
        };
        assert_eq!(row(&mut app), [true, false, false]);
        // The prompt shows the names of the file above the field.
        let _ = shown(&mut app, 0x290);
        press(&mut app, KeyCode::F(12), KeyModifiers::SHIFT);
        let prompt = screen(&mut app, width, height);
        let lines: Vec<&str> = prompt
            .lines()
            .skip_while(|line| !line.contains("═ Name at offset .00401090 ═"))
            .filter_map(|line| line.split('║').nth(1))
            .map(|line| line.trim_matches([' ', '░']))
            .collect();
        assert_eq!(
            lines,
            [
                "Export: Alpha",
                "Export: Zeta",
                "User-defined name:",
                "Shape_Draw"
            ],
            "{prompt}"
        );
        // An empty name removes the alias, and the export name is back.
        for _ in 0..10 {
            press(&mut app, KeyCode::Backspace, KeyModifiers::NONE);
        }
        press(&mut app, KeyCode::Enter, KeyModifiers::NONE);
        assert_eq!(row(&mut app), [false, true, false]);
        assert_unchanged(&mut app, &image);
    }
}

#[test]
fn names_find_an_alias_by_the_name_of_the_file() {
    let rest = |app: &mut Ui<MemorySource>, pattern: &str| {
        press(app, KeyCode::F(9), KeyModifiers::NONE);
        for letter in pattern.chars() {
            press(app, KeyCode::Char(letter), KeyModifiers::NONE);
        }
        press(app, KeyCode::Enter, KeyModifiers::NONE);
        rows(app)
    };
    let (mut app, _) = aliased();
    put(&mut app, 0x200, TextAnnotation::Name, "beta");
    press(&mut app, KeyCode::F(12), KeyModifiers::NONE);
    assert_eq!(rows(&mut app), [".00401000  beta", ".00401090  Shape_Draw"]);
    // Typed letters find the text of a row first, then the export name.
    for (letters, selected) in [("sh", "Shape_Draw"), ("al", "Shape_Draw"), ("b", "beta")] {
        press(&mut app, KeyCode::Home, KeyModifiers::NONE);
        for letter in letters.chars() {
            press(&mut app, KeyCode::Char(letter), KeyModifiers::NONE);
        }
        press(&mut app, KeyCode::F(6), KeyModifiers::CONTROL);
        let info = screen(&mut app, 80, 25);
        assert!(info.contains(&format!("Text     {selected}")), "{info}");
        for row in ["Address  .00401090", "Offset   00000290", "Export   Alpha"] {
            assert_eq!(info.contains(row), selected != "beta", "{row}: {info}");
        }
        press(&mut app, KeyCode::Esc, KeyModifiers::NONE);
    }
    // So does the filter.
    assert_eq!(rest(&mut app, "zet*"), [".00401090  Shape_Draw"]);
    assert_eq!(rest(&mut app, "b*"), [".00401000  beta"]);
}

/// The lines of the open window without its frame and the fill of a field.
fn window_lines(app: &mut Ui<MemorySource>, width: u16, height: u16) -> Vec<String> {
    let frame = screen(app, width, height);
    let lines = frame.lines().filter_map(|line| line.split('║').nth(1));
    lines
        .map(|line| line.trim_matches([' ', '░']).to_owned())
        .collect()
}

#[test]
fn the_field_of_a_name_stays_visible_in_a_low_terminal() {
    for (names, height, expected) in [
        (
            ["Zeta", "Alpha"],
            25,
            &["Export: Alpha", "Export: Zeta"][..],
        ),
        (["Zeta", "Alpha"], 9, &["Export: Alpha", "Export: Zeta"]),
        (["Zeta", "Alpha"], 8, &["Export: Alpha"]),
        (["Zeta", "Alpha"], 7, &[]),
    ] {
        let all = [
            "Start",
            names[0],
            names[1],
            "Last",
            "gCounter",
            "NoFileBytes",
        ];
        let image = super::code_names::named_dll(false, &[0xc3], all);
        let mut app = ui(&image);
        app.dispatch(Command::SetMode(ViewMode::Code));
        app.dispatch(Command::Goto(FileOffset::new(0x290)));
        press(&mut app, KeyCode::F(12), KeyModifiers::SHIFT);
        type_text(&mut app, "TypedName");
        let mut lines: Vec<&str> = expected.to_vec();
        lines.extend(["User-defined name:", "TypedName"]);
        assert_eq!(window_lines(&mut app, 80, height), lines, "{height}");
        for (width, height) in [(80, 6), (80, 5), (23, 5)] {
            let frame = screen(&mut app, width, height);
            assert!(frame.contains("TypedName"), "{width}x{height}\n{frame}");
        }
        press(&mut app, KeyCode::Enter, KeyModifiers::NONE);
        assert_eq!(app.editor.annotations().entries().len(), 1);
        assert_unchanged(&mut app, &image);
    }
}

#[test]
fn info_shows_every_digit_of_an_offset_above_four_gib() {
    for (base, at, address, offset) in [
        (
            0x1000_0000,
            0x1_2345_6789,
            ".00000001`33456789",
            "00000001`23456789",
        ),
        (0x1000_0000, 0x2345_6789, ".33456789", "23456789"),
        (0xf000_0000, 0x2345_6789, ".00000001`13456789", "23456789"),
    ] {
        let source = LargeSource {
            len: 0x1_4000_0000,
            largest_read: Rc::new(Cell::new(0)),
        };
        let editor = Editor::new(Document::new(source), false);
        let mut app = Ui::new(editor, "large.bin".into());
        app.dispatch(Command::SetMode(ViewMode::Code));
        app.dispatch(Command::SetDecodeMode(Some(DecodeMode::X86_32)));
        app.dispatch(Command::SetRawBase(VirtualAddress::new(base)));
        app.dispatch(Command::Goto(FileOffset::new(at)));
        let _ = app.key(KeyEvent::new(KeyCode::F(12), KeyModifiers::SHIFT));
        for code in "Alias".chars().map(KeyCode::Char) {
            let _ = app.key(KeyEvent::new(code, KeyModifiers::NONE));
        }
        for (code, modifiers) in [
            (KeyCode::Enter, KeyModifiers::NONE),
            (KeyCode::F(12), KeyModifiers::NONE),
            (KeyCode::F(6), KeyModifiers::CONTROL),
        ] {
            let _ = app.key(KeyEvent::new(code, modifiers));
        }
        let info = screen(&mut app, 80, 25);
        for (label, value) in [
            ("Text", "Alias"),
            ("Source", "User"),
            ("Address", address),
            ("Offset", offset),
        ] {
            let row = format!("{label:<9}{value} ");
            assert!(info.contains(&row), "{row}\n{info}");
        }
    }
}

#[test]
fn info_names_the_source_of_each_entry() {
    let (mut app, image) = aliased();
    let names = b".401001 Loaded\n.401002 *remark\n";
    let records = parse(names, NameFormat::Namet).unwrap();
    let plan = app.editor.preview_name_transfer(records).unwrap();
    app.editor
        .apply_name_transfer(&plan, ImportChoice::Merge)
        .unwrap();
    let mut entries = app.editor.annotations().entries().to_vec();
    let last = entries.last().unwrap().clone();
    for (id, owner) in [(10, "nm-names"), (11, "hem:Labels")] {
        let mut entry = last.clone();
        entry.id = id;
        entry.imported = None;
        entry.owner = Some(owner.into());
        entry.anchor.address += id;
        entry.anchor.offset = entry.anchor.offset.map(|offset| offset + id);
        entries.push(entry);
    }
    app.editor.replace_annotations(entries.into()).unwrap();
    color_block(&mut app);
    press(&mut app, KeyCode::F(12), KeyModifiers::NONE);
    press(&mut app, KeyCode::Home, KeyModifiers::NONE);
    let mut sources = Vec::new();
    for _ in 0..app.editor.annotations().entries().len() {
        press(&mut app, KeyCode::F(6), KeyModifiers::CONTROL);
        let info = screen(&mut app, 80, 25);
        let value = |label: &str| {
            let line = info.lines().find_map(|line| line.split_once(label));
            let text = line.unwrap_or_else(|| panic!("{info}")).1;
            text.split('║').next().unwrap().trim().to_owned()
        };
        sources.push((value(" Text "), value(" Source ")));
        press(&mut app, KeyCode::Esc, KeyModifiers::NONE);
        press(&mut app, KeyCode::Down, KeyModifiers::NONE);
    }
    sources.sort();
    let expected = [
        ("Green  length 4", "User"),
        ("Loaded", "Names file"),
        ("Shape_Draw", "User"),
        ("[hem:Labels] remark", "HEM module Labels"),
        ("[nm-names] remark", "Extension nm-names"),
        ("remark", "Names file"),
    ];
    let expected = expected.map(|(text, source)| (text.to_owned(), source.to_owned()));
    assert_eq!(sources, expected);
    assert_unchanged(&mut app, &image);
}

/// A universal file of two members with the export `_def` at 400h in each.
fn universal() -> Vec<u8> {
    let members = [(0x0100_0007_u32, 3, 6), (0x0100_000c, 0, 9)];
    let mut bytes = vec![0; 0x1000];
    bytes[..4].copy_from_slice(&0xcafe_babe_u32.to_be_bytes());
    bytes[4..8].copy_from_slice(&2_u32.to_be_bytes());
    for (index, (cpu, subtype, format)) in members.into_iter().enumerate() {
        let member = dyld::modern(format);
        let row = [cpu, subtype, bytes.len() as u32, member.len() as u32, 12];
        for (at, value) in (8 + index * 20..).step_by(4).zip(row) {
            bytes[at..at + 4].copy_from_slice(&value.to_be_bytes());
        }
        bytes.extend(member);
    }
    bytes
}

/// #1462: Names reads the names of the file again after a change of the view.
#[test]
fn names_follow_another_member_and_raw() {
    let member = |index| Command::SelectSlice(index);
    for (at, change, back) in [
        (0x2400, member(0), member(1)),
        (0x1400, member(1), member(0)),
        (0x1400, Command::SetRaw(true), Command::SetRaw(false)),
    ] {
        let mut app = ui(&universal());
        let found = |app: &mut Ui<MemorySource>| {
            press(app, KeyCode::F(12), KeyModifiers::NONE);
            press(app, KeyCode::F(9), KeyModifiers::NONE);
            for letter in "_def".chars() {
                press(app, KeyCode::Char(letter), KeyModifiers::NONE);
            }
            press(app, KeyCode::Enter, KeyModifiers::NONE);
            let rows = rows(app).len();
            // The next list starts without the filter.
            press(app, KeyCode::F(9), KeyModifiers::NONE);
            press(app, KeyCode::Char('*'), KeyModifiers::NONE);
            press(app, KeyCode::Enter, KeyModifiers::NONE);
            press(app, KeyCode::Esc, KeyModifiers::NONE);
            rows
        };
        app.dispatch(Command::SetMode(ViewMode::Code));
        app.dispatch(back);
        put(&mut app, at, TextAnnotation::Name, "MyDef");
        assert_eq!(found(&mut app), 1, "{at:X}");
        assert!(app.dialog.is_none());
        app.dispatch_checked(change).unwrap();
        assert_eq!(found(&mut app), 0, "{at:X}");
        app.dispatch_checked(back).unwrap();
        assert_eq!(found(&mut app), 1, "{at:X}");
    }
}
