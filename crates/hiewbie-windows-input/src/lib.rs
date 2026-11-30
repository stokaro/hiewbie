//! Read Windows console modifier transitions and explicit clipboard text.

#![cfg(windows)]

mod clipboard;

pub use clipboard::{ClipboardError, read_clipboard_text};

use std::{fs::File, io, os::windows::io::AsRawHandle, time::Duration};

use windows_sys::Win32::{
    Foundation::{WAIT_FAILED, WAIT_OBJECT_0},
    System::{
        Console::{
            INPUT_RECORD, KEY_EVENT, KEY_EVENT_RECORD, LEFT_ALT_PRESSED, LEFT_CTRL_PRESSED,
            PeekConsoleInputW, RIGHT_ALT_PRESSED, RIGHT_CTRL_PRESSED, ReadConsoleInputW,
            SHIFT_PRESSED,
        },
        Threading::WaitForSingleObject,
    },
};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Modifiers {
    pub shift: bool,
    pub control: bool,
    pub alt: bool,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Transition {
    pub held: Modifiers,
    pub pressed: bool,
}

pub struct ConsoleInput(File);

impl ConsoleInput {
    pub fn open() -> io::Result<Self> {
        File::open("CONIN$").map(Self)
    }

    pub fn wait(&self, timeout: Duration) -> io::Result<bool> {
        let millis = timeout.as_millis().min(u128::from(u32::MAX - 1)) as u32;
        // SAFETY: The owned file keeps the input handle live throughout the wait.
        match unsafe { WaitForSingleObject(self.0.as_raw_handle(), millis) } {
            WAIT_FAILED => Err(io::Error::last_os_error()),
            status => Ok(status == WAIT_OBJECT_0),
        }
    }

    /// Consume at most one pending modifier record. The caller owns input
    /// consumption and delegates other records to its normal event decoder.
    pub fn take_modifier(&self) -> io::Result<Option<Transition>> {
        let mut record = INPUT_RECORD::default();
        let mut count = 0;
        let handle = self.0.as_raw_handle();
        // SAFETY: Both out-pointers refer to writable storage for one record.
        if unsafe { PeekConsoleInputW(handle, &mut record, 1, &mut count) } == 0 {
            return Err(io::Error::last_os_error());
        }
        if count == 0 || modifier_record(record).is_none() {
            return Ok(None);
        }
        // SAFETY: Same live handle and out-pointers as above. The caller is
        // the console's reader, so the peeked record is still at the head.
        if unsafe { ReadConsoleInputW(handle, &mut record, 1, &mut count) } == 0 {
            return Err(io::Error::last_os_error());
        }
        Ok(modifier_record(record))
    }
}

fn modifier_record(record: INPUT_RECORD) -> Option<Transition> {
    if u32::from(record.EventType) != KEY_EVENT {
        return None;
    }
    // SAFETY: EventType identifies the initialized key-event union field.
    transition(unsafe { record.Event.KeyEvent })
}

fn transition(key: KEY_EVENT_RECORD) -> Option<Transition> {
    // Alt+numeric keypad can deliver a Unicode character on Alt release.
    // SAFETY: The Unicode console APIs populate UnicodeChar for key records.
    if unsafe { key.uChar.UnicodeChar } != 0 {
        return None;
    }
    match key.wVirtualKeyCode {
        0x10..=0x12 | 0xa0..=0xa5 => {}
        _ => return None,
    }
    let flags = key.dwControlKeyState;
    let left_alt = flags & LEFT_ALT_PRESSED != 0;
    let right_alt = flags & RIGHT_ALT_PRESSED != 0;
    let left_control = flags & LEFT_CTRL_PRESSED != 0;
    let right_control = flags & RIGHT_CTRL_PRESSED != 0;
    // AltGr can report right Alt plus an emulated left Ctrl.
    let alt_gr = right_alt && left_control && !left_alt && !right_control;
    Some(Transition {
        held: Modifiers {
            shift: flags & SHIFT_PRESSED != 0,
            control: (left_control || right_control) && !alt_gr,
            alt: (left_alt || right_alt) && !alt_gr,
        },
        pressed: key.bKeyDown != 0,
    })
}

#[cfg(test)]
mod tests;
