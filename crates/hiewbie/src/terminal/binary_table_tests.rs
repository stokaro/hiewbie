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

fn assert_edit_cell(app: &mut Ui<MemorySource>, offset: u64, x: u16, y: u16, digit: &str) {
    assert!(app.editor.is_editing());
    assert_eq!(app.editor.cursor().get(), offset);
    for (width, height) in [(80, 25), (100, 35)] {
        let mut term = Terminal::new(TestBackend::new(width, height)).unwrap();
        term.draw(|frame| app.render(frame)).unwrap();
        assert!(term.backend().cursor_visible());
        term.backend_mut().assert_cursor_position((x, y));
        assert_eq!(term.backend().buffer()[(x, y)].symbol(), digit);
    }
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
    for x in [23, 24] {
        assert_eq!(pointer(&mut app, Down(Left), x, 2), None);
    }
    assert_eq!(app.editor.cursor().get(), 0);
    pointer(&mut app, Down(Left), 25, 2).unwrap();
    assert_eq!(app.editor.cursor().get(), 20);
    key(&mut app, KeyCode::F(3));
    assert_edit_cell(&mut app, 20, 25, 2, "4");
    for x in [23, 24] {
        assert_eq!(pointer(&mut app, Down(Left), x, 2), None);
    }
    key(&mut app, KeyCode::Char('5'));
    assert_edit_cell(&mut app, 20, 26, 2, "6");
    assert!(screen(&mut app, 80, 25).contains("0044 0045 0056"));
    assert_eq!(bytes(&mut app), WORDS);
    assert!(!app.editor.document().is_dirty());
    key(&mut app, KeyCode::Char('A'));
    let mut expected = WORDS.to_vec();
    expected[20] = 0x5a;
    assert!(screen(&mut app, 80, 25).contains("0044 0045 005A"));
    assert_eq!(app.editor.document().len(), 21);
    assert_eq!(bytes(&mut app), expected);
    assert!(app.editor.document().is_dirty());
    // The usual EOF position is distinct from a new, stored high byte.
    assert_eq!(app.editor.cursor().get(), 21);
    key(&mut app, KeyCode::Left);
    assert_edit_cell(&mut app, 20, 26, 2, "A");
    key(&mut app, KeyCode::Esc);
    assert_unchanged(&mut app, WORDS);
    assert_eq!(app.editor.cursor().get(), 20);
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
        key(&mut app, KeyCode::F(3));
        assert_edit_cell(&mut app, u64::from(odd), 15, 1, "4");
        key(&mut app, KeyCode::Char('6'));
        assert_edit_cell(&mut app, u64::from(odd), 16, 1, "1");
        assert_eq!(key(&mut app, KeyCode::F(9)), UiAction::Save);
        let mut expected = source.to_vec();
        expected[usize::from(odd)] = b'a';
        assert_eq!(bytes(&mut app), expected);
        assert_eq!(app.editor.document().len(), source.len() as u64);
        key(&mut app, KeyCode::Esc);
        assert_unchanged(&mut app, source);
    }
    let mut empty = unicode_hex(b"", false);
    assert!(!screen(&mut empty, 80, 25).contains(":  0000"));
    assert_unchanged(&mut empty, b"");
}

#[test]
fn h25_end_skips_padding_but_can_reach_an_empty_word_after_a_complete_pair() {
    for odd in [false, true] {
        for width in [80, 160] {
            for complete in [false, true] {
                let mut source = vec![b'_'; usize::from(odd)];
                source.extend_from_slice(b"A\0A\0A");
                if complete {
                    source.push(0);
                }
                let mut app = unicode_hex(&source, odd);
                let mut term = Terminal::new(TestBackend::new(width, 25)).unwrap();
                term.draw(|frame| app.render(frame)).unwrap();
                key(&mut app, KeyCode::F(3));
                key(&mut app, KeyCode::End);
                term.draw(|frame| app.render(frame)).unwrap();
                let x = if complete { 30 } else { 25 };
                term.backend_mut().assert_cursor_position((x, 1));
                let target = usize::from(odd) + if complete { 6 } else { 4 };
                assert_eq!(app.editor.cursor().get(), target as u64);
                assert_unchanged_editing(&mut app, &source);
                key(&mut app, KeyCode::Char('5'));
                term.draw(|frame| app.render(frame)).unwrap();
                term.backend_mut().assert_cursor_position((x + 1, 1));
                key(&mut app, KeyCode::Char('A'));
                let mut expected = source[..target].to_vec();
                expected.push(0x5a);
                assert_eq!(bytes(&mut app), expected);
                assert_eq!(app.editor.document().len(), expected.len() as u64);
                key(&mut app, KeyCode::Esc);
                assert_unchanged(&mut app, &source);
            }
        }
    }
}

#[test]
fn h25_character_entry_writes_one_whole_word_per_cell_at_each_alignment() {
    for odd in [false, true] {
        let start = usize::from(odd);
        let source = b"A\x04A\x04A\x04A";
        let source = &source[..start + 6];
        for (width, column) in [(80, 54), (142, 94), (160, 94)] {
            let mut app = unicode_hex(source, odd);
            let mut term = Terminal::new(TestBackend::new(width, 25)).unwrap();
            term.draw(|frame| app.render(frame)).unwrap();
            key(&mut app, KeyCode::F(3));
            key(&mut app, KeyCode::Tab);
            let mut expected = source.to_vec();
            for (i, ch) in ['X', 'Y'].into_iter().enumerate() {
                let position = start + i * 2;
                key(&mut app, KeyCode::Char(ch));
                expected[position..position + 2].copy_from_slice(&[ch as u8, 0]);
                assert_eq!(bytes(&mut app), expected);
                assert_eq!(app.editor.cursor().get(), (position + 2) as u64);
                term.draw(|frame| app.render(frame)).unwrap();
                term.backend_mut()
                    .assert_cursor_position((column + i as u16 + 1, 1));
                assert_eq!(
                    term.backend().buffer()[(column + i as u16, 1)].symbol(),
                    ch.to_string()
                );
            }
            control(&mut app, KeyCode::Char('z'));
            assert_eq!(
                bytes(&mut app)[start..],
                [
                    b'X',
                    0,
                    source[start + 2],
                    source[start + 3],
                    source[start + 4],
                    source[start + 5]
                ]
            );
            control(&mut app, KeyCode::Char('y'));
            assert_eq!(bytes(&mut app), expected);
            key(&mut app, KeyCode::Esc);
            assert_unchanged(&mut app, source);
        }
    }
}

#[test]
fn h25_word_arrows_and_restoration_follow_the_character_under_the_caret() {
    let source = b"A\x04A\x04A\x04";
    let mut app = unicode_hex(source, false);
    app.dispatch(Command::Goto(FileOffset::new(1)));
    key(&mut app, KeyCode::F(3));
    key(&mut app, KeyCode::Tab);
    key(&mut app, KeyCode::Char('X'));
    assert_eq!(bytes(&mut app), b"X\0A\x04A\x04");
    key(&mut app, KeyCode::Right);
    assert_eq!(app.editor.cursor().get(), 4);
    key(&mut app, KeyCode::Left);
    key(&mut app, KeyCode::Char('Y'));
    assert_eq!(bytes(&mut app), b"X\0Y\0A\x04");
    key(&mut app, KeyCode::Backspace);
    assert_eq!(bytes(&mut app), b"X\0A\x04A\x04");
    assert_eq!(app.editor.cursor().get(), 2);
    control(&mut app, KeyCode::Char('z'));
    assert_eq!(bytes(&mut app), b"X\0Y\0A\x04");
    control(&mut app, KeyCode::Char('y'));
    key(&mut app, KeyCode::Home);
    key(&mut app, KeyCode::F(3));
    assert_unchanged_editing(&mut app, source);
    assert_eq!(app.editor.cursor().get(), 2);
    key(&mut app, KeyCode::Tab);
    assert_edit_cell(&mut app, 2, 20, 1, "4");
    key(&mut app, KeyCode::Char('5'));
    key(&mut app, KeyCode::Char('A'));
    assert_eq!(bytes(&mut app), b"A\x04Z\x04A\x04");
    key(&mut app, KeyCode::Esc);
    assert_unchanged(&mut app, source);
}

#[test]
fn h25_character_end_distinguishes_a_partial_word_a_blank_cell_and_a_full_row() {
    for (width, stride) in [(80, 16), (160, 32)] {
        for len in [5, 6, stride] {
            let source = vec![b'A'; len];
            let mut app = unicode_hex(&source, false);
            let mut term = Terminal::new(TestBackend::new(width, 25)).unwrap();
            term.draw(|frame| app.render(frame)).unwrap();
            key(&mut app, KeyCode::F(3));
            key(&mut app, KeyCode::Tab);
            key(&mut app, KeyCode::End);
            key(&mut app, KeyCode::Char('X'));
            let target = if len == stride { stride - 2 } else { len & !1 };
            let mut expected = source[..target].to_vec();
            expected.push(b'X');
            if len % 2 == 0 {
                expected.push(0);
            }
            assert_eq!(bytes(&mut app), expected);
            assert_eq!(app.editor.document().len(), expected.len() as u64);
            assert_eq!(app.editor.cursor().get(), expected.len() as u64);
            control(&mut app, KeyCode::Char('z'));
            assert_unchanged_editing(&mut app, &source);
            control(&mut app, KeyCode::Char('y'));
            assert_eq!(bytes(&mut app), expected);
            key(&mut app, KeyCode::Esc);
            assert_unchanged(&mut app, &source);
        }
    }
}

#[test]
fn h25_restoring_the_last_character_only_retires_a_complete_typed_append() {
    for odd in [false, true] {
        let start = usize::from(odd);
        let source = &b"A\x04A\x04A\x04A"[..6 + start];
        let mut app = unicode_hex(source, odd);
        screen(&mut app, 80, 25);
        key(&mut app, KeyCode::F(3));
        key(&mut app, KeyCode::Tab);
        key(&mut app, KeyCode::End);
        type_text(&mut app, "XY");
        let first = [source, b"X\0"].concat();
        let both = [source, b"X\0Y\0"].concat();
        assert_eq!(bytes(&mut app), both);
        key(&mut app, KeyCode::Left);
        // Backspace here targets X, which has no source. The Y after
        // it must survive. F3 targets the last character, Y.
        key(&mut app, KeyCode::Backspace);
        assert_eq!(bytes(&mut app), both);
        assert_eq!(app.editor.cursor().get(), first.len() as u64);
        key(&mut app, KeyCode::F(3));
        assert_eq!(bytes(&mut app), first);
        assert_eq!(app.editor.cursor().get(), source.len() as u64);
        control(&mut app, KeyCode::Char('z'));
        assert_eq!(bytes(&mut app), both);
        control(&mut app, KeyCode::Char('y'));
        key(&mut app, KeyCode::End);
        key(&mut app, KeyCode::Backspace);
        assert_unchanged_editing(&mut app, source);
        assert_eq!(app.editor.cursor().get(), source.len() as u64);
    }
}

#[test]
fn h25_only_explicit_input_in_the_next_blank_cell_can_append_after_a_short_word() {
    let source = b"A\x04A\x04A";
    let mut app = unicode_hex(source, false);
    key(&mut app, KeyCode::F(3));
    key(&mut app, KeyCode::Tab);
    key(&mut app, KeyCode::End);
    key(&mut app, KeyCode::Char('X'));
    assert_eq!(bytes(&mut app), b"A\x04A\x04X");
    assert_edit_cell(&mut app, 5, 57, 1, " ");
    key(&mut app, KeyCode::Char('Y'));
    assert_eq!(bytes(&mut app), b"A\x04A\x04X\0Y\0");
    assert_edit_cell(&mut app, 8, 58, 1, " ");
    key(&mut app, KeyCode::Backspace);
    assert_eq!(bytes(&mut app), b"A\x04A\x04X");
    assert_edit_cell(&mut app, 5, 57, 1, " ");
    key(&mut app, KeyCode::Backspace);
    assert_unchanged_editing(&mut app, source);
    assert_edit_cell(&mut app, 4, 56, 1, "?");
}

#[test]
fn hex_end_backspace_restores_a_typed_append_in_either_column() {
    for ascii in [false, true] {
        let mut app = ui(b"ABCDEF");
        key(&mut app, KeyCode::F(3));
        key(&mut app, KeyCode::End);
        if ascii {
            key(&mut app, KeyCode::Tab);
        }
        type_text(&mut app, if ascii { "XY" } else { "5859" });
        assert_eq!(bytes(&mut app), b"ABCDEFXY");
        key(&mut app, KeyCode::Backspace);
        assert_eq!(bytes(&mut app), b"ABCDEFX");
        assert_eq!(app.editor.cursor().get(), 7);
        key(&mut app, KeyCode::Backspace);
        assert_unchanged_editing(&mut app, b"ABCDEF");
        assert_eq!(app.editor.cursor().get(), 6);
        control(&mut app, KeyCode::Char('z'));
        assert_eq!(bytes(&mut app), b"ABCDEFX");
        key(&mut app, KeyCode::Esc);
        assert_unchanged(&mut app, b"ABCDEF");
    }
}

#[test]
fn h25_vertical_character_motion_tracks_the_word_even_from_its_high_byte() {
    for odd in [false, true] {
        let start = usize::from(odd);
        for (width, stride, column) in [(80, 16, 54), (160, 32, 94)] {
            let source = vec![b'A'; start + stride + 1];
            let mut app = unicode_hex(&source, odd);
            app.dispatch(Command::Goto(FileOffset::new((start + 1) as u64)));
            let mut term = Terminal::new(TestBackend::new(width, 25)).unwrap();
            term.draw(|frame| app.render(frame)).unwrap();
            key(&mut app, KeyCode::F(3));
            key(&mut app, KeyCode::Tab);
            key(&mut app, KeyCode::Down);
            assert_eq!(app.editor.cursor().get(), (start + stride) as u64);
            term.draw(|frame| app.render(frame)).unwrap();
            term.backend_mut().assert_cursor_position((column, 2));
            key(&mut app, KeyCode::Char('X'));
            let mut expected = source.clone();
            expected[start + stride] = b'X';
            assert_eq!(bytes(&mut app), expected);
            key(&mut app, KeyCode::Up);
            term.draw(|frame| app.render(frame)).unwrap();
            term.backend_mut().assert_cursor_position((column + 1, 1));
            key(&mut app, KeyCode::Esc);
            assert_unchanged(&mut app, &source);
        }
    }
}

#[test]
fn h25_blank_character_cell_after_the_last_partial_word_stays_visible_on_resize() {
    for (width, stride, column) in [(80, 16, 54), (142, 32, 94)] {
        let source = vec![b'A'; 23 * stride - 1];
        let mut app = unicode_hex(&source, false);
        app.dispatch(Command::Goto(FileOffset::new((source.len() - 1) as u64)));
        let mut term = Terminal::new(TestBackend::new(width, 25)).unwrap();
        term.draw(|frame| app.render(frame)).unwrap();
        key(&mut app, KeyCode::F(3));
        key(&mut app, KeyCode::Tab);
        key(&mut app, KeyCode::Char('X'));
        term.draw(|frame| app.render(frame)).unwrap();
        term.backend_mut().assert_cursor_position((column, 23));
        assert_eq!(app.editor.cursor().get(), source.len() as u64);
        assert_eq!(app.top, stride as u64);
        assert_eq!(app.editor.document().len(), source.len() as u64);
        screen(&mut app, if width == 80 { 160 } else { 80 }, 25);
        key(&mut app, KeyCode::Char('Y'));
        assert_eq!(&bytes(&mut app)[source.len() - 1..], b"X\0Y\0");
        key(&mut app, KeyCode::Backspace);
        key(&mut app, KeyCode::Backspace);
        assert_unchanged_editing(&mut app, &source);
    }
}

#[test]
fn h25_character_entry_requires_a_round_trip_and_keeps_explicit_insert_byte_based() {
    let source = b"A\x04A\x04";
    let mut app = unicode_hex(source, false);
    key(&mut app, KeyCode::F(3));
    key(&mut app, KeyCode::Tab);
    for rejected in ['Ж', '🙂', '\u{0301}'] {
        key(&mut app, KeyCode::Char(rejected));
        assert_unchanged_editing(&mut app, source);
        assert_eq!(app.editor.cursor().get(), 0);
    }
    key(&mut app, KeyCode::Char('é'));
    assert_eq!(bytes(&mut app), b"\xe9\0A\x04");
    key(&mut app, KeyCode::Insert);
    key(&mut app, KeyCode::Char('X'));
    assert_eq!(bytes(&mut app), b"\xe9\0XA\x04");
    assert_eq!(app.editor.cursor().get(), 3);
    key(&mut app, KeyCode::Esc);
    assert_unchanged(&mut app, source);
}

#[test]
fn h25_first_edit_digit_points_to_the_low_byte_of_the_word() {
    let mut app = unicode_hex(WORDS, false);
    key(&mut app, KeyCode::F(3));
    assert_edit_cell(&mut app, 0, 15, 1, "4");
    assert!(screen(&mut app, 80, 25).contains("0041 00E9"));
    key(&mut app, KeyCode::Char('5'));
    assert_edit_cell(&mut app, 0, 16, 1, "1");
    assert!(screen(&mut app, 80, 25).contains("0051 00E9"));
    assert_eq!(bytes(&mut app), WORDS);
    assert!(!app.editor.document().is_dirty());
    key(&mut app, KeyCode::Char('2'));
    assert_edit_cell(&mut app, 1, 13, 1, "0");
    assert!(screen(&mut app, 80, 25).contains("0052 00E9"));
    let mut expected = WORDS.to_vec();
    expected[0] = 0x52;
    assert_eq!(bytes(&mut app), expected);
    assert!(app.editor.document().is_dirty());
    key(&mut app, KeyCode::Esc);
    assert_unchanged(&mut app, WORDS);
    assert_eq!(app.editor.cursor().get(), 0);
    assert!(!caret_visible(&mut app, 80, 25));
}

#[test]
fn h25_high_byte_edit_advances_to_the_next_physical_byte_at_either_alignment() {
    for odd in [false, true] {
        let mut app = unicode_hex(WORDS, odd);
        let start = 1 + u64::from(odd);
        app.dispatch(Command::Goto(FileOffset::new(start)));
        key(&mut app, KeyCode::F(3));
        assert_edit_cell(&mut app, start, 13, 1, if odd { "E" } else { "0" });
        key(&mut app, KeyCode::Char('3'));
        assert_edit_cell(&mut app, start, 14, 1, if odd { "9" } else { "0" });
        assert_eq!(bytes(&mut app), WORDS);
        key(&mut app, KeyCode::Char('7'));
        assert_edit_cell(&mut app, start + 1, 20, 1, if odd { "0" } else { "E" });
        let mut expected = WORDS.to_vec();
        expected[start as usize] = 0x37;
        assert_eq!(bytes(&mut app), expected);
        key(&mut app, KeyCode::Left);
        assert_edit_cell(&mut app, start, 14, 1, "7");
        key(&mut app, KeyCode::Esc);
        assert_unchanged(&mut app, WORDS);
        assert_eq!(app.editor.cursor().get(), start);
    }
}

/// Hiew 8.89 calls out Unicode mouse positions in Hex. In word display
/// the two numeric bytes appear in reverse order. A glyph hits the low
/// byte regardless of how many physical bytes fit across the window.
#[test]
fn h25_mouse_follows_the_last_word_and_each_digit_after_resizing() {
    use ratatui::crossterm::event::{MouseButton::Left, MouseEventKind::Down};

    for odd in [false, true] {
        let start = u64::from(odd);
        let mut data = vec![b'_'; usize::from(odd)];
        data.extend_from_slice(&b"A\0".repeat(32));
        let mut app = unicode_hex(&data, odd);
        for (width, digits, glyph, low) in [
            (80, 48, 61, 30),
            (142, 88, 109, 62),
            (141, 48, 61, 30),
            (335, 88, 109, 62),
        ] {
            let mut term = Terminal::new(TestBackend::new(width, 25)).unwrap();
            term.draw(|frame| app.render(frame)).unwrap();
            assert_eq!(term.backend().buffer()[(glyph, 2)].symbol(), "A");
            pointer(&mut app, Down(Left), glyph, 2).unwrap();
            assert_eq!(app.editor.cursor().get(), start + low);
            key(&mut app, KeyCode::F(3));
            for (step, byte, symbol) in [(0, 1, "0"), (1, 1, "0"), (2, 0, "4"), (3, 0, "1")] {
                let x = digits + step;
                pointer(&mut app, Down(Left), x, 2).unwrap();
                term.draw(|frame| app.render(frame)).unwrap();
                assert_eq!(app.editor.cursor().get(), start + low + byte);
                assert_eq!(app.entry_column, EntryColumn::Hex);
                term.backend_mut().assert_cursor_position((x, 2));
                assert_eq!(term.backend().buffer()[(x, 2)].symbol(), symbol);
            }
            assert_eq!(pointer(&mut app, Down(Left), digits + 4, 2), None);
            pointer(&mut app, Down(Left), glyph, 2).unwrap();
            term.draw(|frame| app.render(frame)).unwrap();
            term.backend_mut().assert_cursor_position((glyph, 2));
            assert_eq!(app.entry_column, EntryColumn::Ascii);
            assert_eq!(app.editor.cursor().get(), start + low);
            assert!(!app.editor.document().is_dirty());
            key(&mut app, KeyCode::Esc);
            assert_unchanged(&mut app, &data);
        }
    }
}

#[test]
fn h25_resizing_at_the_last_word_keeps_the_digit_and_never_extends_a_partial_word() {
    use ratatui::crossterm::event::{MouseButton::Left, MouseEventKind::Down};

    let mut source = b"A\0".repeat(16);
    source.push(b'F');
    let mut app = unicode_hex(&source, false);
    let cell = |app: &mut Ui<MemorySource>, width, offset, x, y, digit: &str| {
        let mut term = Terminal::new(TestBackend::new(width, 25)).unwrap();
        term.draw(|frame| app.render(frame)).unwrap();
        assert_eq!(app.editor.cursor().get(), offset);
        assert!(term.backend().cursor_visible());
        term.backend_mut().assert_cursor_position((x, y));
        assert_eq!(term.backend().buffer()[(x, y)].symbol(), digit);
    };
    screen(&mut app, 160, 25);
    app.dispatch(Command::Goto(FileOffset::new(30)));
    key(&mut app, KeyCode::F(3));
    cell(&mut app, 160, 30, 90, 1, "4");
    key(&mut app, KeyCode::Char('5'));
    cell(&mut app, 142, 30, 91, 1, "1");
    cell(&mut app, 141, 30, 51, 2, "1");
    cell(&mut app, 300, 30, 91, 1, "1");
    assert_unchanged_editing(&mut app, &source);
    key(&mut app, KeyCode::Char('A'));
    cell(&mut app, 160, 31, 88, 1, "0");
    let mut first = source.clone();
    first[30] = b'Z';
    assert_eq!(bytes(&mut app), first);
    key(&mut app, KeyCode::Esc);
    assert_unchanged(&mut app, &source);

    app.dispatch(Command::Goto(FileOffset::new(32)));
    key(&mut app, KeyCode::F(3));
    cell(&mut app, 142, 32, 15, 2, "4");
    key(&mut app, KeyCode::Char('5'));
    for (width, y) in [(142, 2), (141, 3), (240, 2)] {
        cell(&mut app, width, 32, 16, y, "6");
        for x in [13, 14] {
            assert_eq!(pointer(&mut app, Down(Left), x, y), None);
        }
    }
    key(&mut app, KeyCode::Char('A'));
    let mut expected = source.clone();
    expected[32] = b'Z';
    assert_eq!(app.editor.document().len(), 33);
    assert_eq!(bytes(&mut app), expected);
    assert!(screen(&mut app, 160, 25).contains("00000020:  005A"));
    key(&mut app, KeyCode::Esc);
    assert_unchanged(&mut app, &source);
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
fn h25_utf8_cross_row_edit_updates_the_lead_cell_and_cancels_without_shifting_bytes() {
    for (width, stride, first_character) in [(80, 16, 62), (142, 32, 110)] {
        check_utf8_row_boundary(width, stride, first_character);
    }
}

fn check_utf8_row_boundary(width: u16, stride: usize, first_character: usize) {
    for (scalar, display) in [('é', "é"), ('€', "€"), ('🙂', "?")] {
        let mut encoded = [0; 4];
        let seq = scalar.encode_utf8(&mut encoded).as_bytes();
        for split in 1..seq.len() {
            let mut data = vec![b'a'; stride - split];
            data.extend_from_slice(seq);
            data.push(b'Z');
            let mut app = ui(&data);
            app.key(KeyEvent::new(KeyCode::F(8), KeyModifiers::ALT));
            key(&mut app, KeyCode::End);
            key(&mut app, KeyCode::Enter);
            let rows = |app: &mut Ui<MemorySource>| {
                let view = screen(app, width, 25);
                let mut lines = view.lines().skip(1);
                let mut cells = || {
                    lines
                        .next()
                        .unwrap()
                        .chars()
                        .skip(first_character)
                        .collect::<String>()
                };
                (cells(), cells())
            };
            let lead = "a".repeat(stride - split);
            let tail = ".".repeat(seq.len() - split) + "Z";
            let original = (
                format!("{lead}{display}{}", ".".repeat(split - 1)),
                tail.clone(),
            );
            assert_eq!(rows(&mut app), original);

            app.dispatch(Command::Goto(FileOffset::new(stride as u64)));
            key(&mut app, KeyCode::F(3));
            key(&mut app, KeyCode::Char('4'));
            // Staging a non-continuation redraws the lead in the preceding
            // row. The address, encoded bytes and following cells stay put.
            let preview = rows(&mut app);
            assert_eq!(preview.0, lead.clone() + &".".repeat(split));
            assert_eq!(preview.1[1..], tail[1..]);
            assert_unchanged_editing(&mut app, &data);
            key(&mut app, KeyCode::Char('2'));
            assert_eq!(rows(&mut app).1, "B".to_owned() + &tail[1..]);
            let mut expected = data.clone();
            expected[stride] = b'B';
            assert_eq!(bytes(&mut app), expected);
            key(&mut app, KeyCode::Esc);
            assert_eq!(rows(&mut app), original);
            assert_unchanged(&mut app, &data);
        }
    }
}

#[test]
fn h03_selecting_xlt_during_edit_returns_to_the_active_transaction() {
    let mut app = hex_with_fixture_table(b"ABCD");
    key(&mut app, KeyCode::F(3));
    app.key(KeyEvent::new(KeyCode::F(8), KeyModifiers::ALT));
    key(&mut app, KeyCode::Down);
    key(&mut app, KeyCode::Enter);
    assert!(app.dialog.is_none());
    assert_unchanged_editing(&mut app, b"ABCD");
    assert_edit_cell(&mut app, 0, 13, 1, "4");
    assert!(
        screen(&mut app, 80, 25)
            .lines()
            .nth(1)
            .unwrap()
            .ends_with("xyCD")
    );
    key(&mut app, KeyCode::Tab);
    assert_edit_cell(&mut app, 0, 62, 1, "x");
    key(&mut app, KeyCode::Char('q'));
    assert_edit_cell(&mut app, 1, 63, 1, "y");
    assert!(
        screen(&mut app, 80, 25)
            .lines()
            .nth(1)
            .unwrap()
            .ends_with("yyCD")
    );
    assert_eq!(bytes(&mut app), b"BBCD");
    assert!(app.editor.document().is_dirty());
    assert_eq!(key(&mut app, KeyCode::F(9)), UiAction::Save);
    key(&mut app, KeyCode::Esc);
    assert_unchanged(&mut app, b"ABCD");
    assert!(
        screen(&mut app, 80, 25)
            .lines()
            .nth(1)
            .unwrap()
            .ends_with("xyCD")
    );
}

#[test]
fn h03_edit_chooser_cancel_keeps_the_map_and_confirm_changes_only_future_input() {
    let mut app = hex_with_fixture_table(b"ABCD");
    let choose = KeyEvent::new(KeyCode::F(8), KeyModifiers::ALT);
    key(&mut app, KeyCode::F(3));
    app.key(choose);
    key(&mut app, KeyCode::Down);
    key(&mut app, KeyCode::Esc);
    assert_unchanged_editing(&mut app, b"ABCD");
    key(&mut app, KeyCode::Tab);
    key(&mut app, KeyCode::Char('q'));
    assert_eq!(bytes(&mut app), b"qBCD");
    app.key(choose);
    key(&mut app, KeyCode::Down);
    key(&mut app, KeyCode::Enter);
    assert_edit_cell(&mut app, 1, 63, 1, "y");
    assert_eq!(bytes(&mut app), b"qBCD");
    key(&mut app, KeyCode::Char('q'));
    key(&mut app, KeyCode::Char('q'));
    assert_eq!(bytes(&mut app), b"qBBD");
    app.key(choose);
    key(&mut app, KeyCode::Home);
    key(&mut app, KeyCode::Enter);
    assert_edit_cell(&mut app, 3, 65, 1, "D");
    key(&mut app, KeyCode::Char('q'));
    assert_eq!(bytes(&mut app), b"qBBq");
    key(&mut app, KeyCode::Esc);
    assert_unchanged(&mut app, b"ABCD");
}

#[test]
fn h07_switching_xlt_keeps_the_selected_hit_and_repeats_the_original_bytes() {
    let data = b"!\x80-\x80";
    let mut app = text_at_first_xlt_hit(data, [false, false]);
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

#[test]
fn h07_switching_xlt_preserves_the_hit_and_original_case_map_until_a_new_search() {
    let data = b"!\x80-\x81";
    for fold_z in [true, false] {
        let mut app = text_at_first_xlt_hit(data, [true, fold_z]);
        let revision = app.editor.document().revision().unwrap();
        assert!(screen(&mut app, 80, 25).contains("!Q-q"));
        key(&mut app, KeyCode::F(8));
        key(&mut app, KeyCode::Down);
        key(&mut app, KeyCode::Enter);
        let switched = screen(&mut app, 80, 25);
        assert!(switched.contains("!Z-z"));
        assert!(switched.lines().next().unwrap().contains("00000001│"));
        assert_eq!(app.editor.cursor().get(), 1);
        assert_eq!(app.editor.last_search_hit(), Some(FileOffset::new(1)));

        // A miss at the final byte has the same title offset as a hit.
        // Require an accepted match and the absence of the miss dialog.
        let repeat = KeyEvent::new(KeyCode::F(7), KeyModifiers::SHIFT);
        app.key(repeat);
        app.advance_search();
        assert!(app.dialog.is_none());
        assert_eq!(app.editor.cursor().get(), 3);
        assert_eq!(app.editor.last_search_hit(), Some(FileOffset::new(3)));
        assert_eq!(app.editor.last_search_match().unwrap().len, 1);

        control(&mut app, KeyCode::Home);
        key(&mut app, KeyCode::F(7));
        type_text(&mut app, "Z");
        key(&mut app, KeyCode::Enter);
        app.advance_search();
        assert_eq!(app.editor.cursor().get(), 1);
        app.key(repeat);
        app.advance_search();
        if fold_z {
            assert!(app.dialog.is_none());
            assert_eq!(app.editor.last_search_hit(), Some(FileOffset::new(3)));
        } else {
            assert!(matches!(app.dialog, Some(Dialog::SearchMiss(_))));
            key(&mut app, KeyCode::Esc);
        }
        assert!(revision.matches(app.editor.document()));
        assert_unchanged(&mut app, data);
    }
}
