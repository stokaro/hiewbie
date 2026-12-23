use super::*;

fn key(code: u16, flags: u32, pressed: bool) -> INPUT_RECORD {
    INPUT_RECORD {
        EventType: KEY_EVENT as u16,
        Event: INPUT_RECORD_0 {
            KeyEvent: KEY_EVENT_RECORD {
                bKeyDown: pressed.into(),
                wVirtualKeyCode: code,
                dwControlKeyState: flags,
                ..Default::default()
            },
        },
    }
}

#[test]
fn altgr_and_alt_numpad_do_not_become_license_chords() {
    let alt_gr = modifier_record(key(0x12, RIGHT_ALT_PRESSED | LEFT_CTRL_PRESSED, true)).unwrap();
    assert!(!alt_gr.held.alt && !alt_gr.held.control);
    let mut character = key(0x12, 0, false);
    character.Event.KeyEvent.uChar.UnicodeChar = 0xe9;
    assert!(modifier_record(character).is_none());
}

#[test]
fn diagnostics_keep_key_metadata_and_omit_text_from_both_edges() {
    let mut function_key = key(0x76, SHIFT_PRESSED, true);
    function_key.Event.KeyEvent.wVirtualScanCode = 0x41;
    function_key.Event.KeyEvent.wRepeatCount = 3;
    assert_eq!(
        diagnostic_record(function_key),
        Some(DiagnosticKey::Physical {
            virtual_key: 0x76,
            scan_code: 0x41,
            repeat: 3,
            control_flags: SHIFT_PRESSED,
            pressed: true,
            control_unit: Some(0),
        })
    );
    for pressed in [true, false] {
        let mut ordinary = key(0x41, SHIFT_PRESSED, pressed);
        ordinary.Event.KeyEvent.uChar.UnicodeChar = 'A' as u16;
        assert_eq!(diagnostic_record(ordinary), Some(DiagnosticKey::Text));
        let mut altgr = key(0x45, RIGHT_ALT_PRESSED | LEFT_CTRL_PRESSED, pressed);
        altgr.Event.KeyEvent.uChar.UnicodeChar = 0x20ac;
        assert_eq!(diagnostic_record(altgr), Some(DiagnosticKey::Text));
        let mut composition = key(0xe7, LEFT_CTRL_PRESSED, pressed);
        composition.Event.KeyEvent.uChar.UnicodeChar = 0xd83d;
        assert_eq!(diagnostic_record(composition), Some(DiagnosticKey::Text));
        let alt_numpad = key(0x61, LEFT_ALT_PRESSED, pressed);
        assert_eq!(diagnostic_record(alt_numpad), Some(DiagnosticKey::Text));
    }
}

#[test]
fn encoded_records_keep_their_numbers_and_separate_text_from_chords() {
    let key = |text: &str| EncodedKey::parse(text.as_bytes()).unwrap();
    let held = key("\x1b[17;29;0;1;8;1_");
    assert_eq!(
        held.modifier(),
        Some(Transition {
            held: Modifiers {
                shift: false,
                control: true,
                alt: false
            },
            pressed: true,
        })
    );
    assert_eq!(held.text(), None);
    for (flags, shift, control, alt) in [
        (0, false, false, false),
        (0x10, true, false, false),
        (0x02, false, false, true),
        (0x0a, false, true, true),
        // AltGr, and the lock keys, which are not held.
        (0x09, false, false, false),
        (0xe0, false, false, false),
    ] {
        assert_eq!(
            key(&format!("\x1b[27;1;27;1;{flags};1_")).held(),
            Modifiers {
                shift,
                control,
                alt
            }
        );
    }

    // Vk, Sc and Uc; what the record enters as text; whether it is plain.
    for (sequence, text, plain) in [
        ("\x1b[65;30;97;1;0;1_", Some(0x61), true),
        ("\x1b[65;30;97;0;0;1_", None, true),
        ("\x1b[80;25;16;1;8;1_", Some(0x10), true),
        ("\x1b[80;25;16;1;24;1_", Some(0x10), false),
        ("\x1b[80;25;112;1;2;1_", Some(0x70), false),
        ("\x1b[106;55;42;1;8;1_", Some(0x2a), false),
        // AltGr is a right Alt with a left Ctrl.
        ("\x1b[81;16;64;1;9;1_", Some(0x40), true),
        // Alt+0233 on the numeric keypad.
        ("\x1b[18;56;233;0;0;1_", Some(0xe9), true),
        ("\x1b[27;1;27;1;0;1_", Some(0x1b), true),
        ("\x1b[27;1;27;1;16;1_", Some(0x1b), false),
        ("\x1b[13;28;13;1;0;1_", Some(0x0d), false),
        ("\x1b[114;61;0;1;0;1_", None, false),
    ] {
        assert_eq!(
            (key(sequence).text(), key(sequence).is_plain()),
            (text, plain),
            "{sequence:?}"
        );
    }

    let omitted = key("\x1b[112;;;1_").0;
    assert_eq!((omitted.wVirtualKeyCode, omitted.wRepeatCount), (112, 1));
    for wrong in [
        "\x1b[1;2;3;4;5;6;7_",
        "\x1b[65536_",
        "\x1b[1;x_",
        "\x1b[1;2",
        "1_",
    ] {
        assert!(EncodedKey::parse(wrong.as_bytes()).is_none(), "{wrong:?}");
    }
}

#[test]
#[ignore = "requires an isolated attached Windows console"]
fn reads_only_modifier_records_in_console_order() {
    let console = ConsoleInput::open().unwrap();
    let writer = OpenOptions::new().write(true).open("CONIN$").unwrap();
    let records = [
        key(0x10, SHIFT_PRESSED, true),
        key(0x10, 0, false),
        key(0x11, LEFT_CTRL_PRESSED, true),
        key(0x12, LEFT_CTRL_PRESSED | LEFT_ALT_PRESSED, true),
        key(0x11, LEFT_ALT_PRESSED, false),
        key(0x12, 0, false),
        key(0x74, 0, true),
    ];
    let mut count = 0;
    // SAFETY: The records are initialized and the writer remains open.
    assert_ne!(
        unsafe {
            WriteConsoleInputW(
                writer.as_raw_handle(),
                records.as_ptr(),
                records.len() as u32,
                &mut count,
            )
        },
        0
    );
    assert_eq!(count as usize, records.len());
    for record in &records[..6] {
        assert!(console.wait(Duration::from_millis(100)).unwrap());
        let head = console.inspect_head(true, false).unwrap();
        assert_eq!(head.modifier, modifier_record(*record));
        assert_eq!(head.diagnostic, diagnostic_record(*record));
    }
    let ordinary = console.inspect_head(true, false).unwrap();
    assert_eq!(ordinary.modifier, None);
    assert_eq!(ordinary.diagnostic, diagnostic_record(records[6]));
    assert_eq!(console.inspect_head(false, false).unwrap().diagnostic, None);
    assert!(console.wait(Duration::ZERO).unwrap());
    let mut remaining = INPUT_RECORD::default();
    // SAFETY: The test owns this isolated queue and the record is writable.
    let result =
        unsafe { ReadConsoleInputW(console.0.as_raw_handle(), &mut remaining, 1, &mut count) };
    assert_ne!(result, 0);
    assert_eq!(count, 1);
    assert_eq!(u32::from(remaining.EventType), KEY_EVENT);
    // SAFETY: The preceding assertion validated the union tag.
    assert_eq!(unsafe { remaining.Event.KeyEvent.wVirtualKeyCode }, 0x74);
}

#[test]
#[ignore = "requires an isolated attached Windows console"]
fn keys_taken_from_the_console_go_back_in_order() {
    take_waiting_keys(1 << 16).unwrap();
    let typed = [
        WaitingKey {
            pressed: true,
            repeat: 1,
            virtual_key: 0x08,
            scan_code: 0x0E,
            unit: 0x7F,
            control: LEFT_CTRL_PRESSED,
        },
        WaitingKey {
            pressed: true,
            repeat: 1,
            virtual_key: 0x41,
            scan_code: 0x1E,
            unit: u16::from(b'a'),
            control: 0,
        },
    ];
    put_back_keys(&typed).unwrap();
    assert_eq!(take_waiting_keys(16).unwrap().unwrap(), typed);
    assert_eq!(take_waiting_keys(16).unwrap().unwrap(), []);
}
