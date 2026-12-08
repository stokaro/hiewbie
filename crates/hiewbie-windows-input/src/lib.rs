//! Read Windows console modifier transitions and explicit clipboard text.

#![cfg(windows)]

mod clipboard;
mod control;
mod state;

pub use clipboard::{
    ClipboardError, read_clipboard_text, write_oem_clipboard_text, write_unicode_clipboard_text,
};
pub use control::{ConsoleControl, finish_console_session};
pub use state::ConsoleState;

use std::{fs::File, io, os::windows::io::AsRawHandle, time::Duration};

use windows_sys::Win32::{
    Foundation::{WAIT_FAILED, WAIT_OBJECT_0},
    Globalization::{GetACP, GetOEMCP},
    System::{
        Console::{
            INPUT_RECORD, KEY_EVENT, KEY_EVENT_RECORD, LEFT_ALT_PRESSED, LEFT_CTRL_PRESSED,
            PeekConsoleInputW, RIGHT_ALT_PRESSED, RIGHT_CTRL_PRESSED, ReadConsoleInputW,
            SHIFT_PRESSED,
        },
        Threading::WaitForSingleObject,
    },
};

pub struct SystemCodePages {
    pub ansi: u32,
    pub oem: u32,
}

/// Read the Windows system aliases independently of the attached console.
pub fn system_code_pages() -> SystemCodePages {
    // SAFETY: These queries take no pointers and do not change system state.
    unsafe {
        SystemCodePages {
            ansi: GetACP(),
            oem: GetOEMCP(),
        }
    }
}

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

/// A console key as delivered by Win32, with text removed before reporting.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum DiagnosticKey {
    Text,
    Physical {
        virtual_key: u16,
        scan_code: u16,
        repeat: u16,
        control_flags: u32,
        pressed: bool,
        control_unit: Option<u16>,
    },
}

#[derive(Default)]
pub struct ConsoleHead {
    pub modifier: Option<Transition>,
    pub diagnostic: Option<DiagnosticKey>,
    pub vt_unit: Option<u16>,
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

    /// Inspect the head of the console queue and consume it only if it is a
    /// modifier or a VT character packet. The caller decodes other records in order.
    pub fn inspect_head(&self, report: bool, vt_input: bool) -> io::Result<ConsoleHead> {
        let mut record = INPUT_RECORD::default();
        let mut count = 0;
        let handle = self.0.as_raw_handle();
        // SAFETY: Both out-pointers refer to writable storage for one record.
        if unsafe { PeekConsoleInputW(handle, &mut record, 1, &mut count) } == 0 {
            return Err(io::Error::last_os_error());
        }
        if count == 0 {
            return Ok(ConsoleHead::default());
        }
        let mut head = ConsoleHead {
            modifier: modifier_record(record),
            diagnostic: report.then(|| diagnostic_record(record)).flatten(),
            vt_unit: vt_input.then(|| vt_packet(record)).flatten(),
        };
        if head.modifier.is_none() && head.vt_unit.is_none() {
            return Ok(head);
        }
        // SAFETY: Same live handle and out-pointers as above. The caller is
        // the console's reader, so the peeked record is still at the head.
        if unsafe { ReadConsoleInputW(handle, &mut record, 1, &mut count) } == 0 {
            return Err(io::Error::last_os_error());
        }
        if count == 0 {
            return Ok(ConsoleHead::default());
        }
        head.modifier = modifier_record(record);
        head.vt_unit = vt_input.then(|| vt_packet(record)).flatten();
        Ok(head)
    }
}

fn key_record(record: INPUT_RECORD) -> Option<KEY_EVENT_RECORD> {
    if u32::from(record.EventType) != KEY_EVENT {
        return None;
    }
    // SAFETY: EventType identifies the initialized key-event union field.
    Some(unsafe { record.Event.KeyEvent })
}

fn vt_packet(record: INPUT_RECORD) -> Option<u16> {
    let key = key_record(record)?;
    if key.bKeyDown == 0 || key.wVirtualKeyCode != 0 || key.wVirtualScanCode != 0 {
        return None;
    }
    // SAFETY: ReadConsoleInputW supplies the Unicode union field.
    Some(unsafe { key.uChar.UnicodeChar })
}

fn modifier_record(record: INPUT_RECORD) -> Option<Transition> {
    key_record(record).and_then(transition)
}

fn diagnostic_record(record: INPUT_RECORD) -> Option<DiagnosticKey> {
    let key = key_record(record)?;
    let vk = key.wVirtualKeyCode;
    let flags = key.dwControlKeyState;
    // SAFETY: The Unicode console API populates UnicodeChar on a key record.
    let unit = unsafe { key.uChar.UnicodeChar };
    let control_unit = matches!(unit, 0..=0x1f | 0x7f..=0x9f).then_some(unit);
    let named_key = matches!(
        vk,
        0x08 | 0x09 | 0x0d | 0x10..=0x14 | 0x1b | 0x21..=0x2f | 0x5b..=0x5d
            | 0x70..=0x87 | 0x90..=0x91 | 0xa0..=0xa5
    );
    let alt = flags & (LEFT_ALT_PRESSED | RIGHT_ALT_PRESSED) != 0;
    let ctrl = flags & (LEFT_CTRL_PRESSED | RIGHT_CTRL_PRESSED) != 0;
    let chord = (alt || ctrl) && !is_alt_gr(flags);
    let composed = matches!(vk, 0 | 0xe5 | 0xe7)
        || matches!(unit, 0xd800..=0xdfff)
        || (alt && !ctrl && matches!(vk, 0x60..=0x69))
        || (matches!(vk, 0x12 | 0xa4 | 0xa5) && control_unit.is_none());
    let reportable = chord || (named_key && control_unit.is_some());
    if composed || !reportable {
        return Some(DiagnosticKey::Text);
    }
    Some(DiagnosticKey::Physical {
        virtual_key: vk,
        scan_code: key.wVirtualScanCode,
        repeat: key.wRepeatCount,
        control_flags: flags,
        pressed: key.bKeyDown != 0,
        control_unit,
    })
}

fn is_alt_gr(flags: u32) -> bool {
    flags & (LEFT_ALT_PRESSED | RIGHT_ALT_PRESSED | LEFT_CTRL_PRESSED | RIGHT_CTRL_PRESSED)
        == RIGHT_ALT_PRESSED | LEFT_CTRL_PRESSED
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
    let alt_gr = is_alt_gr(flags);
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
