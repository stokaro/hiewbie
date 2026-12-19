//! Native integer drafts and byte restores on generated H02–H05 inputs.
use super::*;

/// HIEW 8.63 draws a value in a cyan field (3Fh).
fn field(view: &mut Ui<MemorySource>, width: u16, text: &str, x: u16, digit: u16) {
    cells(view, width, text, x, digit, Color::Cyan);
}

/// HIEW 8.63 draws the bits on the gray panel (70h).
fn bits(view: &mut Ui<MemorySource>, width: u16, text: &str, x: u16, digit: u16) {
    cells(view, width, text, x, digit, Color::Gray);
}

fn cells(view: &mut Ui<MemorySource>, width: u16, text: &str, x: u16, digit: u16, bg: Color) {
    let height = if width == 80 { 25 } else { 35 };
    let x = x + (width - 80) / 2;
    let y = height / 2;
    let mut term = Terminal::new(TestBackend::new(width, height)).unwrap();
    term.draw(|frame| view.render(frame)).unwrap();
    term.backend_mut().assert_cursor_position((x + digit, y));
    let buffer = term.backend().buffer();
    for (column, ch) in text.chars().enumerate() {
        let cell = &buffer[(x + column as u16, y)];
        assert_eq!(cell.symbol(), ch.to_string());
        assert_eq!(cell.bg, bg);
    }
    assert!(view.has_input_caret());
}

#[test]
fn bit_keys_follow_the_selected_bit_and_advance_to_the_next_group() {
    let data: Vec<u8> = (0x40..=0x7f).collect();
    for width in [80, 100] {
        for (slot, x, suffix, size) in [
            (4, 44, "", 1),
            (5, 35, " 01000000", 2),
            (6, 17, " 01000010 01000001 01000000", 4),
        ] {
            let mut view = ui(&data);
            key(&mut view, KeyCode::F(3));
            key(&mut view, KeyCode::F(slot));
            let original = data[size - 1];
            let verify = |view: &mut Ui<MemorySource>, value: u8, digit| {
                bits(view, width, &format!("{value:08b}{suffix}"), x, digit);
                assert_eq!(bytes(view), data);
                assert!(!view.editor.document().is_dirty());
                assert_eq!(view.editor.cursor().get(), 0);
            };
            verify(&mut view, original, 0);
            for (code, mask, digit) in [
                (KeyCode::Backspace, 0, 0),
                (KeyCode::F(2), 0x80, 1),
                (KeyCode::F(3), 0x80, 2),
                (KeyCode::Char('2'), 0x80, 2),
                (KeyCode::Left, 0x80, 1),
                (KeyCode::Backspace, 0, 0),
                (KeyCode::F(2), 0x80, 1),
                (KeyCode::Left, 0x80, 0),
                (KeyCode::F(3), 0, 1),
            ] {
                key(&mut view, code);
                verify(&mut view, original ^ mask, digit);
            }
            key(&mut view, KeyCode::Home);
            for _ in 0..8 {
                key(&mut view, KeyCode::F(2));
            }
            verify(&mut view, !original, if size == 1 { 7 } else { 9 });
            key(&mut view, KeyCode::Esc);
            assert_eq!(view.editor.cursor().get(), 0);
            assert_eq!(bytes(&mut view), data);
            key(&mut view, KeyCode::F(slot));
            key(&mut view, KeyCode::End);
            for (code, last) in [(KeyCode::F(2), "1 ▌"), (KeyCode::F(3), "0 ▌")] {
                key(&mut view, code);
                bits(&mut view, width, last, 51, 0);
            }
            key(&mut view, KeyCode::Home);
            key(&mut view, KeyCode::F(2));
            key(&mut view, KeyCode::F(3));
            key(&mut view, KeyCode::F(9));
            let mut expected = data.clone();
            expected[size - 1] ^= 0x80;
            assert_eq!(bytes(&mut view), expected);
            assert_eq!(view.editor.cursor().get(), size as u64);
            assert!(view.editor.is_editing() && view.editor.document().is_dirty());
            control(&mut view, KeyCode::Char('z'));
            assert_eq!(bytes(&mut view), data);
            control(&mut view, KeyCode::Char('y'));
            assert_eq!(bytes(&mut view), expected);
        }
    }
}

#[test]
fn value_fields_replace_the_prefill_then_overwrite_digits_and_skip_invalid_input() {
    let data: Vec<u8> = (0x40..=0x7f).collect();
    for width in [80, 100] {
        for (slot, x, initial, size) in [(3, 34, "43424140", 4), (4, 29, "4746454443424140", 8)] {
            let mut view = ui(&data);
            key(&mut view, KeyCode::F(3));
            alt(&mut view, KeyCode::F(slot));
            field(&mut view, width, initial, x, initial.len() as u16);
            for (code, value, digit) in [
                (KeyCode::Char('1'), "1", 1),
                (KeyCode::Char('2'), "12", 2),
                (KeyCode::Left, "12", 1),
                (KeyCode::Char('3'), "13", 2),
                (KeyCode::Backspace, "1", 1),
                (KeyCode::Char('G'), "1", 1),
            ] {
                key(&mut view, code);
                field(&mut view, width, value, x, digit);
                assert_eq!(view.editor.cursor().get(), 0);
                assert_eq!(bytes(&mut view), data);
                assert!(!view.editor.document().is_dirty());
            }
            key(&mut view, KeyCode::Esc);
            assert_eq!(bytes(&mut view), data);
            assert_eq!(view.editor.cursor().get(), 0);
            alt(&mut view, KeyCode::F(slot));
            type_text(&mut view, "81");
            key(&mut view, KeyCode::Enter);
            let mut expected = data.clone();
            expected[..size].fill(0);
            expected[0] = 0x81;
            assert_eq!(bytes(&mut view), expected);
            assert_eq!(view.editor.cursor().get(), size as u64);
            control(&mut view, KeyCode::Char('z'));
            assert_eq!(bytes(&mut view), data);
        }
    }
}

#[test]
fn integer_panels_include_the_pending_digit_and_cancel_without_writing_it() {
    let data = [0x40, 0x41, 0x42, 0x43, 0x44, 0x45, 0x46, 0x47];
    for (slot, modified, size) in [
        (4, false, 1),
        (5, false, 2),
        (6, false, 4),
        (3, true, 4),
        (4, true, 8),
    ] {
        let mut view = ui(&data);
        key(&mut view, KeyCode::F(3));
        type_text(&mut view, "A");
        let open = |view: &mut Ui<MemorySource>| {
            if modified {
                alt(view, KeyCode::F(slot));
            } else {
                key(view, KeyCode::F(slot));
            }
        };
        open(&mut view);
        let mut expected = data;
        expected[0] = 0xa0;
        let number = match size {
            1 => "10100000 ▌ A0",
            2 => "01000001 10100000 ▌ 41A0",
            4 => "434241A0",
            8 => "47464544434241A0",
            _ => unreachable!(),
        };
        assert!(screen(&mut view, 80, 25).contains(number));
        key(&mut view, KeyCode::Esc);
        assert_eq!(bytes(&mut view), data);
        assert_eq!(view.pending_nibble, Some(10));
        open(&mut view);
        if !modified {
            key(&mut view, KeyCode::F(2));
            expected[size - 1] ^= 0x80;
        }
        key(&mut view, KeyCode::Enter);
        assert!(view.dialog.is_none());
        assert_eq!(bytes(&mut view), expected);
        assert_eq!(view.pending_nibble, None);
        assert_eq!(view.editor.cursor().get(), size as u64);
        assert!(view.hex_caret_on_low_digit());
        control(&mut view, KeyCode::Char('z'));
        assert_eq!(bytes(&mut view), data);
        assert!(!view.editor.document().is_dirty());
    }
}

#[test]
fn previous_and_current_byte_restore_keep_distinct_digit_and_undo_boundaries() {
    // At, before and after the first row and a source read window, through
    // the last byte of a short final row.
    let boundary = hiewbie_core::MAX_READ_BYTES;
    let data = vec![0x93; boundary + 3];
    for mode in [ViewMode::Hex, ViewMode::Code] {
        let mut view = ui(&data);
        view.dispatch(Command::SetMode(mode));
        for offset in [
            0,
            1,
            15,
            16,
            17,
            boundary - 1,
            boundary,
            boundary + 1,
            boundary + 2,
        ] {
            for low in [false, true] {
                view.dispatch(Command::Goto(FileOffset::new(offset as u64)));
                key(&mut view, KeyCode::F(3));
                let at = view.editor.cursor();
                if offset > 0 {
                    view.dispatch(Command::Move(-1));
                    type_text(&mut view, "AA");
                }
                assert_eq!(view.editor.cursor(), at);
                let mut before = data.clone();
                if offset > 0 {
                    before[offset - 1] = 0xaa;
                }
                if low {
                    type_text(&mut view, "F");
                }
                assert_eq!(view.pending_nibble, low.then_some(15));
                assert_eq!(view.editor.document().is_dirty(), offset > 0);
                assert_eq!(bytes(&mut view), before);
                key(&mut view, KeyCode::Backspace);
                let mut restored = data.clone();
                if low && offset > 0 {
                    restored[offset] = 0xf3;
                }
                assert_eq!(view.editor.cursor().get(), at.get().saturating_sub(1));
                assert_eq!(view.pending_nibble, (low && offset == 0).then_some(15));
                assert_eq!(view.hex_caret_on_low_digit(), low);
                assert_eq!(view.editor.document().is_dirty(), low && offset > 0);
                assert_eq!(bytes(&mut view), restored);
                if offset > 0 {
                    control(&mut view, KeyCode::Char('z'));
                    assert_eq!(bytes(&mut view), before);
                    assert!(view.editor.document().is_dirty());
                    control(&mut view, KeyCode::Char('y'));
                    assert_eq!(bytes(&mut view), restored);
                    view.dispatch(Command::Goto(at));
                    if low {
                        key(&mut view, KeyCode::Right);
                    }
                }
                key(&mut view, KeyCode::F(3));
                assert_eq!(view.pending_nibble, None);
                assert_eq!(view.editor.cursor().get(), at.get() + 1);
                assert_eq!(view.hex_caret_on_low_digit(), low && mode == ViewMode::Code);
                assert_eq!(bytes(&mut view), data);
                assert!(!view.editor.document().is_dirty());
                key(&mut view, KeyCode::Esc);
            }
        }
    }
}

#[test]
fn decode_eof_has_a_blank_caret_and_appends_without_replacing_the_last_byte() {
    let data = [0x93; 3];
    let mut view = ui(&data);
    view.dispatch(Command::SetMode(ViewMode::Code));
    view.dispatch(Command::Goto(FileOffset::new(2)));
    key(&mut view, KeyCode::F(3));
    type_text(&mut view, "F");
    key(&mut view, KeyCode::F(3));
    assert_eq!(view.editor.cursor().get(), 3);
    assert_eq!(bytes(&mut view), data);
    let mut term = Terminal::new(TestBackend::new(80, 25)).unwrap();
    term.draw(|frame| view.render(frame)).unwrap();
    term.backend_mut().assert_cursor_position((13, 4));
    key(&mut view, KeyCode::Right);
    key(&mut view, KeyCode::Left);
    key(&mut view, KeyCode::F(3));
    assert_eq!(view.editor.cursor().get(), 3);
    assert!(!view.hex_caret_on_low_digit());
    type_text(&mut view, "5");
    assert_eq!(bytes(&mut view), [0x93, 0x93, 0x93, 0x50]);
    type_text(&mut view, "7");
    assert_eq!(view.editor.cursor().get(), 4);
    assert_eq!(bytes(&mut view), [0x93, 0x93, 0x93, 0x57]);
    control(&mut view, KeyCode::Char('z'));
    assert_eq!(bytes(&mut view), [0x93, 0x93, 0x93, 0x50]);
    control(&mut view, KeyCode::Char('z'));
    assert_eq!(bytes(&mut view), data);
    key(&mut view, KeyCode::Esc);
    assert_unchanged(&mut view, &data);
}

#[test]
fn truncation_requires_confirmation_and_preserves_a_reversible_transaction() {
    let data = b"abcdefghij";
    for mode in [ViewMode::Hex, ViewMode::Code] {
        for at in [0, 5, 9] {
            let mut view = ui(data);
            view.dispatch(Command::SetMode(mode));
            view.dispatch(Command::Goto(FileOffset::new(at)));
            key(&mut view, KeyCode::F(3));
            key(&mut view, KeyCode::F(10));
            assert!(screen(&mut view, 80, 25).contains("Truncate file"));
            key(&mut view, KeyCode::Esc);
            assert_eq!(view.editor.cursor().get(), at);
            assert!(!view.editor.document().is_dirty());
            assert_eq!(bytes(&mut view), data);
            key(&mut view, KeyCode::F(10));
            key(&mut view, KeyCode::Char('y'));
            assert_eq!(bytes(&mut view), &data[..at as usize]);
            assert!(view.editor.document().is_dirty());
            control(&mut view, KeyCode::Char('z'));
            assert_eq!(bytes(&mut view), data);
            assert!(!view.editor.document().is_dirty());
            control(&mut view, KeyCode::Char('y'));
            assert_eq!(bytes(&mut view), &data[..at as usize]);
            key(&mut view, KeyCode::Esc);
            assert_unchanged(&mut view, data);
        }
        let mut view = Ui::new(
            Editor::new(Document::new(MemorySource::new(data.to_vec())), true),
            "readonly.bin".into(),
        );
        view.dispatch(Command::SetMode(mode));
        key(&mut view, KeyCode::F(3));
        assert!(view.editor.dispatch(Command::Truncate).is_err());
        assert_eq!(key(&mut view, KeyCode::F(10)), UiAction::ExitKeepTimestamp);
        assert_unchanged(&mut view, data);
    }
}

#[test]
fn empty_and_full_decode_pages_keep_the_eof_caret_visible() {
    for len in [0, 3, 32] {
        let data = vec![0x93; len];
        let mut view = ui(&data);
        view.dispatch(Command::SetMode(ViewMode::Code));
        key(&mut view, KeyCode::F(3));
        if len != 0 {
            view.dispatch(Command::Goto(FileOffset::new(len as u64 - 1)));
            key(&mut view, KeyCode::Right);
            key(&mut view, KeyCode::Right);
        }
        let mut term = Terminal::new(TestBackend::new(80, 5)).unwrap();
        term.draw(|frame| view.render(frame)).unwrap();
        let caret = term.get_cursor_position().unwrap();
        assert_eq!(caret.x, 12);
        assert!((1..=3).contains(&caret.y));
        assert_eq!(view.editor.cursor().get(), len as u64);
        assert!(!view.editor.document().is_dirty());
        if len > 0 {
            key(&mut view, KeyCode::Backspace);
            assert_eq!(view.editor.cursor().get(), len as u64 - 1);
            assert_eq!(bytes(&mut view), data);
            key(&mut view, KeyCode::F(3));
        }
        type_text(&mut view, "57");
        let mut expected = data.clone();
        expected.push(0x57);
        assert_eq!(view.editor.cursor().get(), len as u64 + 1);
        assert_eq!(bytes(&mut view), expected);
        key(&mut view, KeyCode::Esc);
        assert_unchanged(&mut view, &data);
    }
}

#[test]
fn accepting_unchanged_fields_moves_without_creating_an_undo_step() {
    for (slot, modified, size) in [
        (4, false, 1),
        (5, false, 2),
        (6, false, 4),
        (3, true, 4),
        (4, true, 8),
    ] {
        let data: Vec<_> = (0x40..=0x7f).collect();
        let mut view = ui(&data);
        key(&mut view, KeyCode::F(3));
        if modified {
            alt(&mut view, KeyCode::F(slot));
        } else {
            key(&mut view, KeyCode::F(slot));
        }
        let before = screen(&mut view, 80, 25);
        for modifier in [
            KeyModifiers::ALT,
            KeyModifiers::SHIFT,
            KeyModifiers::CONTROL,
        ] {
            for number in [2, 3, 9] {
                view.key(KeyEvent::new(KeyCode::F(number), modifier));
                assert_eq!(screen(&mut view, 80, 25), before);
            }
        }
        control(&mut view, KeyCode::Char('s'));
        assert!(view.dialog.is_none());
        assert_eq!(view.editor.cursor().get(), size);
        assert_eq!(bytes(&mut view), data);
        assert_eq!(view.editor.document().generation(), 0);
        assert!(!view.editor.document().is_dirty());
    }
}

#[test]
fn unchanged_integer_panel_preserves_a_separate_insert_draft() {
    let mut view = ui(b"AB");
    key(&mut view, KeyCode::F(3));
    control(&mut view, KeyCode::Char('b'));
    type_text(&mut view, "5");
    assert_eq!(view.pending_nibble, Some(5));
    key(&mut view, KeyCode::F(4));
    assert!(matches!(view.dialog, Some(Dialog::Integer(_))));
    key(&mut view, KeyCode::Enter);
    assert_eq!(view.pending_nibble, Some(5));
    assert_eq!(view.editor.cursor().get(), 0);
    assert!(!view.editor.document().is_dirty());
    type_text(&mut view, "8");
    assert_eq!(bytes(&mut view), b"XAB");
}
