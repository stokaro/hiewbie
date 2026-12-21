//! H03, H06 and H25. Generated inputs from the Windows binary table replay.

use super::*;

const WORDS: &[u8] = b"A\0\xe9\0B\0\x34\x01\x10\x04\0\xd8\xff\xffC\0D\0E\0F";

fn unicode_hex(data: &[u8], odd: bool) -> Ui<MemorySource> {
    let mut app = ui(data);
    app.key(KeyEvent::new(KeyCode::F(8), KeyModifiers::ALT));
    key(&mut app, KeyCode::Down);
    if odd {
        key(&mut app, KeyCode::F(6));
    }
    key(&mut app, KeyCode::Enter);
    app
}

#[test]
fn h25_partial_word_pads_only_the_missing_high_byte() {
    use ratatui::crossterm::event::{MouseButton::Left, MouseEventKind::Down};

    let mut app = unicode_hex(WORDS, false);
    for (width, height) in [(80, 25), (100, 35), (80, 25)] {
        let view = screen(&mut app, width, height);
        let row = view.lines().nth(2).unwrap();
        assert!(row.contains(" 00000010:  0044 0045 0046     "), "{row}");
        assert_unchanged(&mut app, WORDS);
    }
    // A click on padding cannot start an edit at an imaginary offset.
    assert_eq!(pointer(&mut app, Down(Left), 23, 2), None);
    assert_eq!(app.editor.cursor().get(), 0);
    pointer(&mut app, Down(Left), 25, 2).unwrap();
    assert_eq!(app.editor.cursor().get(), 20);
    key(&mut app, KeyCode::F(3));
    key(&mut app, KeyCode::Char('5'));
    assert!(screen(&mut app, 80, 25).contains("0044 0045 0056"));
    assert_eq!(bytes(&mut app), WORDS);
    assert!(!app.editor.document().is_dirty());
    key(&mut app, KeyCode::Char('A'));
    let mut expected = WORDS.to_vec();
    expected[20] = 0x5a;
    assert_eq!(bytes(&mut app), expected);
    assert!(app.editor.document().is_dirty());
    key(&mut app, KeyCode::Esc);
    assert_unchanged(&mut app, WORDS);
}

#[test]
fn h25_word_padding_follows_the_alignment_and_stops_at_eof() {
    for odd in [false, true] {
        let source: &[u8] = if odd { b"_A" } else { b"A" };
        let mut app = unicode_hex(source, odd);
        let view = screen(&mut app, 80, 25);
        let first = view.lines().nth(1).unwrap();
        assert_eq!(
            first.chars().skip(13).take(9).collect::<String>(),
            "0041     "
        );
        assert_eq!(app.editor.cursor().get(), u64::from(odd));
        assert_unchanged(&mut app, source);
    }
    let mut empty = unicode_hex(b"", false);
    assert!(!screen(&mut empty, 80, 25).contains(":  0000"));
    assert_unchanged(&mut empty, b"");
}

#[test]
fn h25_first_edit_digit_points_to_the_low_byte_of_the_word() {
    let mut app = unicode_hex(WORDS, false);
    let mut terminal = Terminal::new(TestBackend::new(80, 25)).unwrap();
    key(&mut app, KeyCode::F(3));
    terminal.draw(|frame| app.render(frame)).unwrap();
    terminal.backend_mut().assert_cursor_position((15, 1));
    key(&mut app, KeyCode::Char('5'));
    terminal.draw(|frame| app.render(frame)).unwrap();
    terminal.backend_mut().assert_cursor_position((16, 1));
    assert_eq!(app.editor.cursor().get(), 0);
    assert_eq!(bytes(&mut app), WORDS);
    assert!(!app.editor.document().is_dirty());
    key(&mut app, KeyCode::Char('2'));
    let mut expected = WORDS.to_vec();
    expected[0] = 0x52;
    assert_eq!(bytes(&mut app), expected);
    assert!(app.editor.document().is_dirty());
    key(&mut app, KeyCode::Esc);
    assert_unchanged(&mut app, WORDS);
}

#[test]
fn h25_utf8_glyphs_keep_a_cell_for_each_byte_of_the_paired_input() {
    let data = b"A\xd0\x96B\xc3\xa9C\xe2\x82\xacD\xf0\x9f\x99\x82\xc3\xa9E\xffF\xc2G\x80H\xc2";
    let mut app = ui(data);
    app.key(KeyEvent::new(KeyCode::F(8), KeyModifiers::ALT));
    key(&mut app, KeyCode::End);
    key(&mut app, KeyCode::Enter);
    let view = screen(&mut app, 80, 25);
    for (row, glyphs) in [(1, "AЖ.Bé.C€..D?...é"), (2, ".E.F.G.H.")] {
        let line = view.lines().nth(row).unwrap();
        assert_eq!(line.chars().skip(62).collect::<String>(), glyphs);
    }
    assert_unchanged(&mut app, data);
}

#[test]
fn h03_selecting_xlt_during_edit_returns_to_the_active_transaction() {
    let mut app = hex_with_fixture_table(b"ABCD");
    key(&mut app, KeyCode::F(3));
    app.key(KeyEvent::new(KeyCode::F(8), KeyModifiers::ALT));
    key(&mut app, KeyCode::Down);
    key(&mut app, KeyCode::Enter);
    assert!(app.dialog.is_none());
    assert!(app.editor.is_editing());
    assert!(!app.editor.document().is_dirty());
    assert!(
        screen(&mut app, 80, 25)
            .lines()
            .nth(1)
            .unwrap()
            .ends_with("xyCD")
    );
    key(&mut app, KeyCode::Tab);
    key(&mut app, KeyCode::Char('q'));
    assert_eq!(bytes(&mut app), b"BBCD");
    assert!(app.editor.document().is_dirty());
    assert_eq!(key(&mut app, KeyCode::F(9)), UiAction::Save);
    key(&mut app, KeyCode::Esc);
    assert_unchanged(&mut app, b"ABCD");
}

#[test]
fn h07_switching_xlt_keeps_the_selected_hit_and_repeats_the_original_bytes() {
    let data = b"!\x80-\x80";
    let mut app = text_at_first_xlt_hit(data);
    let revision = app.editor.document().revision().unwrap();
    key(&mut app, KeyCode::F(8));
    key(&mut app, KeyCode::Down);
    key(&mut app, KeyCode::Enter);
    assert_eq!(app.editor.cursor().get(), 1);
    app.key(KeyEvent::new(KeyCode::F(7), KeyModifiers::SHIFT));
    app.advance_search();
    assert_eq!(app.editor.cursor().get(), 3);
    assert_eq!(app.editor.last_search_match().unwrap().len, 1);
    assert!(revision.matches(app.editor.document()));
    assert_unchanged(&mut app, data);
}
