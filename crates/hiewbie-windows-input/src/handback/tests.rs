use windows_sys::Win32::System::Console::{
    INPUT_RECORD_0, KEY_EVENT, KEY_EVENT_RECORD, KEY_EVENT_RECORD_0, LEFT_ALT_PRESSED, NUMLOCK_ON,
    SHIFT_PRESSED, WINDOW_BUFFER_SIZE_EVENT, WINDOW_BUFFER_SIZE_RECORD,
};

use super::*;

/// A key record as the console gives it to a reader without VT input.
fn key(virtual_key: u16, scan_code: u16, unit: u16, pressed: bool, flags: u32) -> INPUT_RECORD {
    INPUT_RECORD {
        EventType: KEY_EVENT as u16,
        Event: INPUT_RECORD_0 {
            KeyEvent: KEY_EVENT_RECORD {
                bKeyDown: pressed.into(),
                wRepeatCount: 1,
                wVirtualKeyCode: virtual_key,
                wVirtualScanCode: scan_code,
                uChar: KEY_EVENT_RECORD_0 { UnicodeChar: unit },
                dwControlKeyState: flags,
            },
        },
    }
}

/// The records of `text`, as the console writes characters for a reader with
/// VT input.
fn characters(text: &str) -> Vec<INPUT_RECORD> {
    text.encode_utf16()
        .map(|unit| key(0, 0, unit, true, 0))
        .collect()
}

/// The win32-input-mode sequence of a key record.
fn encoded(virtual_key: u16, scan_code: u16, unit: u16, pressed: bool, flags: u32) -> String {
    let pressed = u8::from(pressed);
    format!("\x1b[{virtual_key};{scan_code};{unit};{pressed};{flags};1_")
}

fn resized() -> INPUT_RECORD {
    INPUT_RECORD {
        EventType: WINDOW_BUFFER_SIZE_EVENT as u16,
        Event: INPUT_RECORD_0 {
            WindowBufferSizeEvent: WINDOW_BUFFER_SIZE_RECORD::default(),
        },
    }
}

/// Event type, pressed, repeat, virtual key, scan code, unit and modifier state.
type Fields = (u16, i32, u16, u16, u16, u16, u32);

/// The fields that tell two records apart.
fn fields(records: &[INPUT_RECORD]) -> Vec<Fields> {
    records
        .iter()
        .map(|record| {
            if u32::from(record.EventType) != KEY_EVENT {
                return (record.EventType, 0, 0, 0, 0, 0, 0);
            }
            // SAFETY: EventType names the key event.
            let key = unsafe { record.Event.KeyEvent };
            (
                record.EventType,
                key.bKeyDown,
                key.wRepeatCount,
                key.wVirtualKeyCode,
                key.wVirtualScanCode,
                // SAFETY: both members of the union are 16-bit values.
                unsafe { key.uChar.UnicodeChar },
                key.dwControlKeyState,
            )
        })
        .collect()
}

fn after(started: &str, waiting: &[INPUT_RECORD]) -> Option<Vec<Fields>> {
    handed_back(started.as_bytes(), waiting).map(|queue| fields(&queue))
}

const F10: (u16, u16) = (0x79, 0x44);

#[test]
fn the_release_of_the_exit_key_stays_behind() {
    // As Windows Terminal 1.25 left it after F10 from SendKeys, with Num Lock on.
    let mut waiting = characters(&encoded(F10.0, F10.1, 0, false, NUMLOCK_ON));
    waiting.push(resized());
    assert_eq!(after("", &waiting), Some(fields(&[resized()])));
}

#[test]
fn keys_typed_after_the_exit_key_reach_the_shell_as_records() {
    let typed = [
        key(0x44, 0x20, u16::from(b'd'), true, NUMLOCK_ON),
        key(0x44, 0x20, u16::from(b'd'), false, NUMLOCK_ON),
        key(0x0d, 0x1c, 0x0d, true, 0),
        key(0x0d, 0x1c, 0x0d, false, 0),
    ];
    let mut text = encoded(F10.0, F10.1, 0, false, 0);
    text += &encoded(0x44, 0x20, u16::from(b'd'), true, NUMLOCK_ON);
    text += &encoded(0x44, 0x20, u16::from(b'd'), false, NUMLOCK_ON);
    text += &encoded(0x0d, 0x1c, 0x0d, true, 0);
    text += &encoded(0x0d, 0x1c, 0x0d, false, 0);
    assert_eq!(after("", &characters(&text)), Some(fields(&typed)));

    // The repeat count of a held key stays.
    let held = after("", &characters("\x1b[65;30;97;1;16;3_")).unwrap();
    assert_eq!(
        held,
        [(KEY_EVENT as u16, 1, 3, 0x41, 0x1e, 0x61, SHIFT_PRESSED)]
    );
}

#[test]
fn a_release_goes_back_only_after_its_press() {
    let shift = |pressed, flags| key(0x10, 0x2a, 0, pressed, flags);
    let capital = |pressed| key(0x41, 0x1e, u16::from(b'A'), pressed, SHIFT_PRESSED);
    let mut text = encoded(0x10, 0x2a, 0, false, 0);
    text += &encoded(0x10, 0x2a, 0, true, SHIFT_PRESSED);
    text += &encoded(0x41, 0x1e, u16::from(b'A'), true, SHIFT_PRESSED);
    text += &encoded(0x41, 0x1e, u16::from(b'A'), false, SHIFT_PRESSED);
    text += &encoded(0x10, 0x2a, 0, false, 0);
    assert_eq!(
        after("", &characters(&text)),
        Some(fields(&[
            shift(true, SHIFT_PRESSED),
            capital(true),
            capital(false),
            shift(false, 0)
        ]))
    );

    // Alt with digits on the numeric keypad enters the character on release.
    let mut text = encoded(0x12, 0x38, 0, true, LEFT_ALT_PRESSED);
    text += &encoded(0x62, 0x50, 0, true, LEFT_ALT_PRESSED);
    text += &encoded(0x62, 0x50, 0, false, LEFT_ALT_PRESSED);
    text += &encoded(0x12, 0x38, 0xe9, false, 0);
    let entered = after("", &characters(&text)).unwrap();
    assert_eq!(entered.len(), 4);
    assert_eq!(entered[3], (KEY_EVENT as u16, 0, 1, 0x12, 0x38, 0xe9, 0));
}

#[test]
fn the_rest_of_a_sequence_that_the_editor_began_stays_behind() {
    let mut waiting = characters("1;68;0;0;0;1_");
    waiting.extend(characters(&encoded(0x58, 0x2d, u16::from(b'x'), true, 0)));
    assert_eq!(
        after("\x1b[12", &waiting),
        Some(fields(&[key(0x58, 0x2d, u16::from(b'x'), true, 0)]))
    );

    // A press that the editor began to read still reaches the shell.
    assert_eq!(
        after("\x1b[8", &characters("8;45;120;1;0;1_")),
        Some(fields(&[key(0x58, 0x2d, u16::from(b'x'), true, 0)]))
    );

    // The rest alone, with nothing after it.
    assert_eq!(
        after("\x1b", &characters("[121;68;0;0;0;1_")),
        Some(Vec::new())
    );
    assert_eq!(after("\x1b[1", &characters("21;6")), Some(Vec::new()));
}

#[test]
fn records_after_the_restored_mode_keep_their_place() {
    let mut waiting = characters(&encoded(F10.0, F10.1, 0, false, 0));
    let typed = [
        key(0x49, 0x17, u16::from(b'i'), true, 0),
        key(0x49, 0x17, u16::from(b'i'), false, 0),
    ];
    waiting.extend(typed);
    assert_eq!(after("", &waiting), Some(fields(&typed)));

    // Characters that are no key record stay where they are.
    let mut waiting = characters("\x1b");
    waiting.extend(characters(&encoded(F10.0, F10.1, 0, false, 0)));
    waiting.extend(characters("ok\x1b[A"));
    waiting.extend(characters("\x1b[12"));
    let expected = [characters("\x1bok\x1b[A"), characters("\x1b[12")].concat();
    assert_eq!(after("", &waiting), Some(fields(&expected)));
}

#[test]
fn a_queue_without_key_records_stays_untouched() {
    let mut waiting = characters("dir\r\x1b[A\x1b[1;5A\x1bO");
    waiting.push(key(0x41, 0x1e, u16::from(b'a'), true, 0));
    waiting.push(resized());
    assert_eq!(after("", &waiting), None);
    assert_eq!(after("", &[]), None);

    // Alt with a letter, after the editor read the Esc.
    assert_eq!(after("\x1b", &characters("d")), None);
    // A sequence that the editor began but that is no key record.
    assert_eq!(after("\x1b[1;5", &characters("A")), None);
    assert_eq!(after("\x1bO", &characters("P")), None);
    // Too long for a key record.
    let long = format!("\x1b[{}_", "1".repeat(MAX_SEQUENCE));
    assert_eq!(after("", &characters(&long)), None);
}

#[test]
fn a_started_record_is_a_valid_beginning() {
    for started in ["\x1b", "\x1b[", "\x1b[121;68;0;0"] {
        assert!(is_started_record(started.as_bytes()), "{started:?}");
    }
    for started in ["", "[1", "\x1b[1_", "\x1bO", "\x1b[1;5A", "x"] {
        assert!(!is_started_record(started.as_bytes()), "{started:?}");
    }
}
