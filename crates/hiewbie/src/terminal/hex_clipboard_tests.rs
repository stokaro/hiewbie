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

const DUMP: &str = "00000100  de ad be ef                                       |....|\n00000104\n";

fn open_review(app: &mut Ui<MemorySource>, numbers: bool, text: &str) {
    app.open_paste_review(numbers, |limit| {
        assert!(limit >= text.len());
        Ok(text.to_owned())
    });
}

#[test]
fn a_dump_is_reviewed_before_its_bytes_are_written() {
    let source = [0x11; 8];
    let mut app = ui(&source);
    let shift_f5 = KeyEvent::new(KeyCode::F(5), KeyModifiers::SHIFT);
    // Only Hex edit has the two commands.
    for control in [ViewControl::PasteDump, ViewControl::PasteNumbers] {
        app.dispatch(Command::ViewControl(control));
        assert!(app.dialog.is_none());
        assert_eq!(app.message, "Available in Hex edit");
    }
    key(&mut app, KeyCode::F(3));
    assert!(screen(&mut app, 80, 25).lines().count() == 25);
    key(&mut app, KeyCode::Right);
    key(&mut app, KeyCode::Right);
    open_review(&mut app, false, DUMP);
    let window = screen(&mut app, 80, 25);
    for line in [
        " Paste hex dump ",
        "Layout   hexdump -C",
        "Rows     1 from address 00000100",
        "Bytes    00000100  DE AD BE EF",
        "Place    4 bytes at 00000001 to 00000004",
        "Enter writes the bytes, Esc cancels",
    ] {
        assert!(window.contains(line), "{line}\n{window}");
    }
    assert!(!window.contains("grows"), "{window}");
    assert_eq!(color_of(&mut app, "Layout"), (Color::Blue, Color::Cyan));
    assert_eq!(bytes(&mut app), source);
    key(&mut app, KeyCode::Esc);
    assert!(app.dialog.is_none() && !app.editor.document().is_dirty());
    assert_eq!(app.editor.cursor().get(), 1);

    open_review(&mut app, false, DUMP);
    key(&mut app, KeyCode::Enter);
    assert!(app.dialog.is_none());
    assert_eq!(
        bytes(&mut app),
        [0x11, 0xDE, 0xAD, 0xBE, 0xEF, 0x11, 0x11, 0x11]
    );
    ui_undo(&mut app);
    assert_eq!(bytes(&mut app), source);

    // The ordinary paste still refuses a dump.
    app.paste(DUMP);
    assert_eq!(bytes(&mut app), source);
    // The key opens the window also when the clipboard gives nothing.
    app.key(shift_f5);
    assert!(matches!(app.dialog, Some(Dialog::PasteReview(_))));
}

const REFUSED: (Color, Color) = (Color::LightYellow, Color::Red);

/// The colors of the first place on the screen that has this text.
fn color_of(app: &mut Ui<MemorySource>, text: &str) -> (Color, Color) {
    let buffer = screen_cells(app, 80, 25);
    for y in 0..25 {
        let row: Vec<&str> = (0..80).map(|x| buffer[(x, y)].symbol()).collect();
        for x in 0..80 {
            if row[x..].concat().starts_with(text) {
                let cell = &buffer[(x as u16, y)];
                return (cell.fg, cell.bg);
            }
        }
    }
    panic!("{text} is not on the screen");
}

/// One Ctrl+Z.
fn ui_undo(app: &mut Ui<MemorySource>) {
    app.key(KeyEvent::new(KeyCode::Char('z'), KeyModifiers::CONTROL));
}

#[test]
fn a_dump_that_does_not_fit_names_its_line_and_changes_nothing() {
    let source = [0x11; 8];
    let mut app = ui(&source);
    key(&mut app, KeyCode::F(3));
    open_review(&mut app, false, &format!("{DUMP}00000200  00\n"));
    let window = screen(&mut app, 80, 25);
    assert!(window.contains("Nothing to paste:"), "{window}");
    assert!(window.contains("═ Esc cancels ═"), "{window}");
    assert!(!window.contains("Enter writes"), "{window}");
    for text in ["Nothing to paste:", "Paste hex dump", "line 3:"] {
        assert_eq!(color_of(&mut app, text), REFUSED, "{text}");
    }
    assert!(
        window.contains("line 3: not a row of hiewbie, HIEW, xxd or hexdump -C"),
        "{window}"
    );
    key(&mut app, KeyCode::Enter);
    assert!(matches!(app.dialog, Some(Dialog::PasteReview(_))));
    assert_eq!(bytes(&mut app), source);

    // Another text can be pasted into the window.
    app.paste("00000000: 2233 \n");
    assert!(screen(&mut app, 80, 25).contains("Layout   xxd"));
    app.paste("00000000: 22\u{1b}[A33");
    assert!(screen(&mut app, 80, 25).contains("the text has control characters"));
    key(&mut app, KeyCode::Enter);
    assert_eq!(bytes(&mut app), source);
    app.paste("00000000: 2233");
    key(&mut app, KeyCode::Enter);
    assert_eq!(bytes(&mut app)[..3], [0x22, 0x33, 0x11]);

    // No clipboard: the window asks for the text.
    app.open_paste_review(false, |_| Err("the clipboard is unavailable".into()));
    let window = screen(&mut app, 80, 25);
    assert!(
        window.contains("the clipboard is unavailable. Paste the text into this window"),
        "{window}"
    );
}

#[test]
fn numbers_take_their_size_and_byte_order_from_the_window() {
    let source = [0; 8];
    let mut app = ui(&source);
    key(&mut app, KeyCode::F(3));
    open_review(&mut app, true, "{ 0xDEAD, 0x1, 2, 3 }");
    let window = screen(&mut app, 80, 25);
    for line in [
        " Paste numbers ",
        "Size     4 bytes, low byte first",
        "Digits   hexadecimal without 0x",
        "Numbers  4",
        "0000DEAD -> AD DE 00 00",
        "00000003 -> 03 00 00 00",
        "Place    16 bytes at 00000000 to 0000000F, the file grows by 8",
        "═ Enter writes the bytes, Esc cancels ═",
        "2Size",
        "3Order",
        "4Digits",
    ] {
        assert!(window.contains(line), "{line}\n{window}");
    }
    // 8 bytes, 1 byte, 2 bytes.
    key(&mut app, KeyCode::F(2));
    assert!(screen(&mut app, 80, 25).contains("000000000000DEAD -> AD DE 00 00 00 00 00 00"));
    key(&mut app, KeyCode::F(2));
    let window = screen(&mut app, 80, 25);
    assert!(window.contains("0xDEAD does not fit 1 byte"), "{window}");
    // The choice that the function keys change stays on the screen.
    assert!(window.contains("Size     1 byte "), "{window}");
    assert!(
        window.contains("Digits   hexadecimal without 0x"),
        "{window}"
    );
    assert_eq!(color_of(&mut app, "Size     1 byte"), REFUSED);
    key(&mut app, KeyCode::Enter);
    assert_eq!(bytes(&mut app), source);
    key(&mut app, KeyCode::F(2));
    key(&mut app, KeyCode::F(3));
    assert!(screen(&mut app, 80, 25).contains("Size     2 bytes, high byte first"));
    key(&mut app, KeyCode::Enter);
    assert_eq!(bytes(&mut app), [0xDE, 0xAD, 0, 1, 0, 2, 0, 3]);
    ui_undo(&mut app);
    assert_eq!(bytes(&mut app), source);

    // The next window keeps the choice, and decimal numbers are a choice too.
    key(&mut app, KeyCode::Home);
    open_review(&mut app, true, "1000 0x10");
    assert!(screen(&mut app, 80, 25).contains("1000 -> 10 00"));
    key(&mut app, KeyCode::F(4));
    let window = screen(&mut app, 80, 25);
    assert!(window.contains("Digits   decimal without 0x"), "{window}");
    assert!(window.contains("03E8 -> 03 E8"), "{window}");
    key(&mut app, KeyCode::F(1));
    assert!(screen(&mut app, 80, 25).contains("[Paste]"));
    key(&mut app, KeyCode::Esc);
    key(&mut app, KeyCode::Enter);
    assert_eq!(bytes(&mut app), [0x03, 0xE8, 0, 0x10, 0, 0, 0, 0]);
}

#[test]
fn a_reviewed_paste_past_the_end_grows_the_file_and_undo_takes_all_back() {
    let mut app = ui(&[1, 2]);
    key(&mut app, KeyCode::F(3));
    key(&mut app, KeyCode::Right);
    key(&mut app, KeyCode::Right);
    open_review(&mut app, false, "00000000: 0a0b 0c0d");
    assert!(screen(&mut app, 80, 25).contains("the file grows by 3"));
    key(&mut app, KeyCode::Enter);
    assert_eq!(bytes(&mut app), [1, 0x0A, 0x0B, 0x0C, 0x0D]);
    ui_undo(&mut app);
    assert_eq!(bytes(&mut app), [1, 2]);
}

#[test]
fn a_long_paste_scrolls_between_its_labels() {
    let mut app = ui(&[0; 8]);
    key(&mut app, KeyCode::F(3));
    let numbers: Vec<String> = (0..100).map(|number| format!("0x{number:X}")).collect();
    open_review(&mut app, true, &numbers.join(", "));
    let labels = [
        "Size     4 bytes",
        "Digits   ",
        "Numbers  100",
        "Place    400 bytes",
    ];
    for (pressed, first, hidden, more) in [
        (None, "00000000 ->", "00000063 ->", true),
        (Some(KeyCode::Down), "00000001 ->", "00000000 ->", true),
        (Some(KeyCode::End), "00000063 ->", "00000001 ->", false),
        (Some(KeyCode::Down), "00000063 ->", "00000001 ->", false),
        (Some(KeyCode::Home), "00000000 ->", "00000063 ->", true),
    ] {
        if let Some(pressed) = pressed {
            key(&mut app, pressed);
        }
        let window = screen(&mut app, 80, 25);
        assert!(window.contains(first), "{pressed:?}\n{window}");
        assert!(!window.contains(hidden), "{pressed:?}\n{window}");
        assert_eq!(window.contains('…'), more, "{pressed:?}\n{window}");
        for label in labels {
            assert!(window.contains(label), "{pressed:?}: {label}\n{window}");
        }
    }
    // Enter writes all numbers, also those outside the window.
    key(&mut app, KeyCode::Enter);
    assert_eq!(bytes(&mut app).len(), 400);

    // Every row of a dump has its address, and the label stays on the first one.
    let dump: String = (0..40_u32)
        .map(|row| {
            format!(
                "{:08x}: 0011 2233 4455 6677 8899 aabb ccdd eeff\n",
                row * 16
            )
        })
        .collect();
    open_review(&mut app, false, &dump);
    key(&mut app, KeyCode::PageDown);
    let window = screen(&mut app, 80, 25);
    assert!(
        window.contains("Rows     40 from address 00000000"),
        "{window}"
    );
    assert!(!window.contains("Bytes    00000000"), "{window}");
    assert!(window.contains("Bytes    000000"), "{window}");
}
