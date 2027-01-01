//! Paste and copy in Hex (#1789). The cases of HIEW 8.63 are in
//! docs/reference/hiew-8.63.md.

use super::*;
use crate::clipboard::Copied;
use hiewbie_core::MAX_EDIT_BYTES;

fn hex_edit(source: &[u8]) -> Ui<MemorySource> {
    let mut app = ui(source);
    key(&mut app, KeyCode::F(3));
    app
}

/// The cases and their bytes are those of HIEW 8.63, except for `0x`, whose
/// zero it takes for a digit (CLIP-01).
#[test]
fn hex_paste_writes_the_bytes_of_hiew_as_one_undo_step() {
    let source: Vec<u8> = (0..32).collect();
    for (before, text, at, pasted) in [
        ("", "DE AD be-EF", 0, &[0xDE, 0xAD, 0xBE, 0xEF][..]),
        // A typed high digit and a cursor on the low digit do not split
        // the pasted bytes.
        ("A", "AABBCC", 0, &[0xAA, 0xBB, 0xCC]),
        (">", "AABB", 0, &[0xAA, 0xBB]),
        (">>", "AA\r\nBB", 1, &[0xAA, 0xBB]),
        ("", "0xDE, 0xAD", 0, &[0xDE, 0xAD]),
        ("", "0x1, 0x2", 0, &[1, 2]),
        ("", "0x1, 0x23, 0x4", 0, &[0x01, 0x23, 0x04]),
    ] {
        let mut app = hex_edit(&source);
        for character in before.chars() {
            key(
                &mut app,
                if character == '>' {
                    KeyCode::Right
                } else {
                    KeyCode::Char(character)
                },
            );
        }
        app.paste(text);
        let mut expected = source.clone();
        expected[at..at + pasted.len()].copy_from_slice(pasted);
        assert_eq!(bytes(&mut app), expected, "{text}");
        assert_eq!(app.editor.cursor().get(), (at + pasted.len()) as u64);
        let count = format!("Pasted {} bytes", pasted.len());
        assert!(app.message.contains(&count), "{}", app.message);
        control(&mut app, KeyCode::Char('z'));
        assert_eq!(bytes(&mut app), source, "one step: {text}");
        control(&mut app, KeyCode::Char('y'));
        assert_eq!(bytes(&mut app), expected);
        key(&mut app, KeyCode::Esc);
        assert_eq!(bytes(&mut app), source);
    }
}

#[test]
fn hex_paste_past_the_end_makes_the_file_longer() {
    let mut app = hex_edit(&[1, 2, 3, 4]);
    app.editor
        .dispatch(Command::Goto(FileOffset::new(2)))
        .unwrap();
    app.paste("A1 A2 A3 A4");
    assert_eq!(bytes(&mut app), [1, 2, 0xA1, 0xA2, 0xA3, 0xA4]);
    assert_eq!(app.editor.cursor().get(), 6);
    app.paste("FF");
    assert_eq!(bytes(&mut app), [1, 2, 0xA1, 0xA2, 0xA3, 0xA4, 0xFF]);
    control(&mut app, KeyCode::Char('z'));
    control(&mut app, KeyCode::Char('z'));
    assert_eq!(bytes(&mut app), [1, 2, 3, 4]);
}

#[test]
fn hex_paste_inserts_while_the_edit_inserts() {
    let mut app = ui(&[1, 2, 3]);
    key(&mut app, KeyCode::F(3));
    key(&mut app, KeyCode::Insert);
    key(&mut app, KeyCode::Right);
    app.paste("AA BB");
    assert_eq!(bytes(&mut app), [1, 0xAA, 0xBB, 2, 3]);
    assert_eq!(app.editor.cursor().get(), 3);
}

#[test]
fn character_paste_takes_all_characters_or_none() {
    let mut app = hex_edit(&[0; 8]);
    key(&mut app, KeyCode::Tab);
    app.paste("Hi\r\n☺");
    assert_eq!(bytes(&mut app), [b'H', b'i', 13, 10, 1, 0, 0, 0]);
    let before = bytes(&mut app);
    for refused in ["ab漢", "a\u{1b}[20~", ""] {
        app.paste(refused);
        assert_eq!(bytes(&mut app), before, "{refused:?}");
        assert!(app.editor.is_editing());
    }
}

#[test]
fn a_paste_never_runs_keys_and_refuses_what_it_cannot_write() {
    let mut app = hex_edit(&[0x90; 4]);
    for (refused, reason) in [
        ("\r\x1b[20~\x1b", "control characters"),
        ("xyz", "'x' is not a hex digit; Tab moves to the characters"),
        ("7", "7 has an odd number of digits"),
        // HIEW writes DE AD here and leaves the last digit out.
        ("DE AD B", "B has an odd number of digits"),
        ("0xDEAD", "the byte order of 0xDEAD is not known"),
        ("00000000: DE AD", "00000000: looks like an address"),
    ] {
        app.paste(refused);
        assert_eq!(bytes(&mut app), [0x90; 4], "{refused:?}");
        assert!(app.editor.is_editing() && app.dialog.is_none());
        assert!(!app.editor.document().is_dirty());
        assert_eq!(app.editor.cursor(), FileOffset::new(0));
        assert!(screen(&mut app, 80, 25).contains(reason), "{}", app.message);
    }
    app.paste(&"00".repeat(MAX_EDIT_BYTES + 1));
    assert!(app.message.contains("64 KiB"), "{}", app.message);
    assert!(!app.editor.document().is_dirty());
    key(&mut app, KeyCode::Esc);
    app.paste("DEAD");
    assert!(app.message.contains("Hex edit"), "{}", app.message);
    assert_eq!(bytes(&mut app), [0x90; 4]);
}

#[test]
fn a_marked_block_goes_out_as_digits_or_characters_and_back() {
    // HIEW 8.63 copies these bytes as `A`, `Ç`, `α` and a line feed.
    let mut app = ui(&[0x41, 0x80, 0xE0, 0x0A, 0x42]);
    key(&mut app, KeyCode::Char('*'));
    for _ in 0..3 {
        key(&mut app, KeyCode::Right);
    }
    let copied = |app: &mut Ui<MemorySource>, as_text| {
        let mut copy = None;
        app.copy_block_with(as_text, |text| {
            copy = Some(text.to_owned());
            Ok(Copied::Clipboard)
        });
        copy
    };
    assert_eq!(copied(&mut app, false), None, "the block is not finished");
    key(&mut app, KeyCode::Char('*'));
    assert_eq!(copied(&mut app, true).as_deref(), Some("AÇα\n"));
    assert!(screen(&mut app, 80, 25).contains("Copied 4 bytes as characters"));
    let digits = copied(&mut app, false).unwrap();
    assert_eq!(digits, "41 80 E0 0A");
    app.copy_block_with(false, |_| Err(std::io::Error::other("no display")));
    assert!(app.message.contains("no display"));

    // HIEW ends the text at the zero byte.
    let mut zero = ui(&[0x41, 0x00, 0x42]);
    key(&mut zero, KeyCode::Char('*'));
    key(&mut zero, KeyCode::Right);
    key(&mut zero, KeyCode::Right);
    key(&mut zero, KeyCode::Char('*'));
    assert_eq!(copied(&mut zero, true).as_deref(), Some("A B"));
    assert_eq!(copied(&mut zero, false).as_deref(), Some("41 00 42"));

    let mut target = hex_edit(&[0; 5]);
    target.paste(&digits);
    assert_eq!(bytes(&mut target), [0x41, 0x80, 0xE0, 0x0A, 0]);
}

/// Windows reads the clipboard for these keys. Elsewhere the terminal pastes,
/// and the message says so.
#[test]
fn the_paste_keys_reach_hex_edit_and_no_other_state() {
    for paste_key in [
        KeyEvent::new(KeyCode::Insert, KeyModifiers::SHIFT),
        KeyEvent::new(KeyCode::Char('v'), KeyModifiers::CONTROL),
    ] {
        let mut app = hex_edit(&[0x90; 4]);
        assert!(app.clipboard_key(paste_key, |_| Ok("DE AD".into())));
        assert_eq!(bytes(&mut app), [0xDE, 0xAD, 0x90, 0x90]);
        #[cfg(not(windows))]
        {
            app.key(paste_key);
            assert!(app.message.contains("bracketed paste"), "{}", app.message);
        }
        key(&mut app, KeyCode::Esc);
        assert!(!app.clipboard_key(paste_key, |_| panic!("a view reads no clipboard")));
        app.dispatch(Command::SetMode(ViewMode::Code));
        key(&mut app, KeyCode::F(3));
        assert!(!app.clipboard_key(paste_key, |_| panic!("Decode edit reads no clipboard")));
    }
}

#[test]
fn the_copy_keys_need_a_finished_block() {
    for (copy_key, view) in [
        (
            KeyEvent::new(KeyCode::Delete, KeyModifiers::SHIFT),
            ViewMode::Hex,
        ),
        (
            KeyEvent::new(KeyCode::Insert, KeyModifiers::CONTROL),
            ViewMode::Code,
        ),
    ] {
        let mut app = ui(&[0x90; 4]);
        app.dispatch(Command::SetMode(view));
        app.key(copy_key);
        assert!(app.message.contains("marking a block"), "{}", app.message);
        assert!(!app.editor.is_editing());
    }
}

/// Search, both parts of Ctrl+F3, a block fill and XOR string read a pasted
/// list of bytes as Hex edit does.
#[test]
fn every_hex_field_reads_a_pasted_list_of_bytes_the_same_way() {
    let replace = |app: &mut Ui<MemorySource>| {
        app.key(KeyEvent::new(KeyCode::F(3), KeyModifiers::CONTROL));
    };
    type Open<'a> = &'a dyn Fn(&mut Ui<MemorySource>);
    let forms: [(&str, Open); 5] = [
        ("Search", &|app| {
            key(app, KeyCode::F(7));
        }),
        ("Replace, search part", &replace),
        ("Replace, replacement part", &|app| {
            replace(app);
            type_text(app, "90");
            key(app, KeyCode::Enter);
        }),
        ("Fill", &|app| {
            app.dispatch(Command::SelectWholeBlock);
            app.key(KeyEvent::new(KeyCode::F(2), KeyModifiers::ALT));
        }),
        ("XOR string", &|app| {
            key(app, KeyCode::F(3));
            key(app, KeyCode::F(8));
            key(app, KeyCode::Tab);
        }),
    ];
    for (name, open) in forms {
        let mut app = ui(&[0x90; 8]);
        open(&mut app);
        for (refused, reason) in [
            ("DE AD B", "B has an odd number of digits"),
            ("0xDEAD", "the byte order of 0xDEAD is not known"),
            ("00000010: DE", "00000010: looks like an address"),
            ("DE\u{1b}", "control characters"),
        ] {
            app.paste(refused);
            let frame = screen(&mut app, 80, 25);
            assert!(!frame.contains("Hex: DE"), "{name}: {refused}");
            assert!(
                frame.contains(reason) || app.message.contains(reason),
                "{name}: {frame}"
            );
        }
        app.paste("{0x1, 0x23,\r\n\t0x4}");
        let frame = screen(&mut app, 80, 25);
        assert!(frame.contains("Hex: 01 23 04"), "{name}: {frame}");
        assert_eq!(bytes(&mut app), [0x90; 8], "{name}");
    }

    let mut app = ui(&[0x90; 8]);
    key(&mut app, KeyCode::F(7));
    app.paste("0x?, 4? ??");
    assert!(screen(&mut app, 80, 25).contains("Hex: 0? 4? ??"));
    key(&mut app, KeyCode::PageUp);
    type_text(&mut app, "4");
    app.paste("41 42");
    let frame = screen(&mut app, 80, 25);
    assert!(
        frame.contains("complete the byte before the caret"),
        "{frame}"
    );
    assert!(!frame.contains("41 42"), "{frame}");
}
