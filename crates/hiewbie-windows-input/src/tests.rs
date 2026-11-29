use std::fs::OpenOptions;

use windows_sys::Win32::System::Console::{INPUT_RECORD_0, WriteConsoleInputW};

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
        assert_eq!(console.take_modifier().unwrap(), modifier_record(*record));
    }
    assert_eq!(console.take_modifier().unwrap(), None);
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
