//! Read Windows console modifier transitions and explicit clipboard text.

#![cfg(windows)]

mod clipboard;
mod control;
mod handback;
mod lend;
mod state;

pub use clipboard::{
    ClipboardError, read_clipboard_text, write_oem_clipboard_text, write_unicode_clipboard_text,
};
pub use control::{ConsoleControl, finish_console_session};
pub use lend::{LentConsole, WaitingKey, put_back_keys, screen_row, take_waiting_keys};
pub use state::{ConsoleState, enable_mouse_input};

use std::{
    fs::{File, OpenOptions},
    io,
    os::windows::io::AsRawHandle,
    time::Duration,
};

use windows_sys::Win32::{
    Foundation::{WAIT_FAILED, WAIT_OBJECT_0},
    Globalization::{GetACP, GetOEMCP},
    System::{
        Console::{
            GetNumberOfConsoleInputEvents, INPUT_RECORD, INPUT_RECORD_0, KEY_EVENT,
            KEY_EVENT_RECORD, KEY_EVENT_RECORD_0, LEFT_ALT_PRESSED, LEFT_CTRL_PRESSED,
            PeekConsoleInputW, RIGHT_ALT_PRESSED, RIGHT_CTRL_PRESSED, ReadConsoleInputW,
            SHIFT_PRESSED, WriteConsoleInputW,
        },
        Threading::WaitForSingleObject,
    },
    UI::Input::KeyboardAndMouse::{
        GetAsyncKeyState, MAPVK_VK_TO_VSC, MapVirtualKeyW, VK_CONTROL, VK_MENU, VK_SHIFT,
        VkKeyScanW,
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

/// What the keyboard of this computer says about the modifiers, whatever window
/// has the focus. Over SSH that is not the keyboard of the user.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct KeyboardModifiers {
    pub down: Modifiers,
    /// Down now, or pressed for a moment since the last look.
    pub used: Modifiers,
}

impl KeyboardModifiers {
    pub fn look() -> Self {
        // SAFETY: The call takes a key code and reads no memory of the caller.
        let states =
            [VK_SHIFT, VK_CONTROL, VK_MENU].map(|key| unsafe { GetAsyncKeyState(i32::from(key)) });
        let modifiers = |mask: i16| {
            let [shift, control, alt] = states.map(|state| state & mask != 0);
            Modifiers {
                shift,
                control,
                alt,
            }
        };
        Self {
            down: modifiers(i16::MIN),
            used: modifiers(i16::MIN | 1),
        }
    }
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

/// A console key record: one that arrived as a sequence because the console
/// is in win32-input-mode, or one read from the console input as it is.
#[derive(Clone, Copy)]
pub struct EncodedKey(KEY_EVENT_RECORD);

impl EncodedKey {
    /// A record from its fields, such as one that a HEM module returned.
    pub fn from_fields(
        pressed: bool,
        repeat: u16,
        virtual_key: u16,
        scan_code: u16,
        unit: u16,
        control_flags: u32,
    ) -> Self {
        Self(KEY_EVENT_RECORD {
            bKeyDown: pressed.into(),
            wRepeatCount: repeat,
            wVirtualKeyCode: virtual_key,
            wVirtualScanCode: scan_code,
            uChar: KEY_EVENT_RECORD_0 { UnicodeChar: unit },
            dwControlKeyState: control_flags,
        })
    }

    /// The press of the key that types a character on the current keyboard
    /// layout, for a character that a console with VT input sent as text.
    /// A character that no key types keeps no virtual key.
    pub fn typed(unit: u16) -> Self {
        // SAFETY: plain queries of the keyboard layout.
        let scan = unsafe { VkKeyScanW(unit) };
        let (virtual_key, shift) = if scan == -1 {
            (0, false)
        } else {
            ((scan & 0xff) as u16, scan & 0x100 != 0)
        };
        let scan_code = if virtual_key == 0 {
            0
        } else {
            // SAFETY: as above.
            unsafe { MapVirtualKeyW(u32::from(virtual_key), MAPVK_VK_TO_VSC) as u16 }
        };
        Self::from_fields(
            true,
            1,
            virtual_key,
            scan_code,
            unit,
            if shift { SHIFT_PRESSED } else { 0 },
        )
    }

    pub fn repeat(&self) -> u16 {
        self.0.wRepeatCount
    }

    /// Read `CSI Vk ; Sc ; Uc ; Kd ; Cs ; Rc _`. An omitted number counts as
    /// zero, and an omitted repeat count as one.
    pub fn parse(sequence: &[u8]) -> Option<Self> {
        let fields = sequence.strip_prefix(b"\x1b[")?.strip_suffix(b"_")?;
        let mut numbers = [0_u32, 0, 0, 0, 0, 1];
        for (index, field) in fields.split(|&byte| byte == b';').enumerate() {
            let number = numbers.get_mut(index)?;
            if !field.is_empty() {
                *number = std::str::from_utf8(field).ok()?.parse().ok()?;
            }
        }
        let [key, scan, unit, pressed, flags, repeat] = numbers;
        Some(Self(KEY_EVENT_RECORD {
            bKeyDown: (pressed != 0).into(),
            wRepeatCount: repeat.try_into().ok()?,
            wVirtualKeyCode: key.try_into().ok()?,
            wVirtualScanCode: scan.try_into().ok()?,
            uChar: KEY_EVENT_RECORD_0 {
                UnicodeChar: unit.try_into().ok()?,
            },
            dwControlKeyState: flags,
        }))
    }

    pub fn virtual_key(&self) -> u16 {
        self.0.wVirtualKeyCode
    }

    pub fn scan_code(&self) -> u16 {
        self.0.wVirtualScanCode
    }

    pub fn unit(&self) -> u16 {
        // SAFETY: every constructor sets this field.
        unsafe { self.0.uChar.UnicodeChar }
    }

    pub fn pressed(&self) -> bool {
        self.0.bKeyDown != 0
    }

    pub fn control_flags(&self) -> u32 {
        self.0.dwControlKeyState
    }

    pub fn modifier(&self) -> Option<Transition> {
        transition(self.0)
    }

    /// The modifiers held with this key.
    pub fn held(&self) -> Modifiers {
        held(self.control_flags())
    }

    pub fn diagnostic(&self) -> Option<DiagnosticKey> {
        Some(diagnostic_key(self.0))
    }

    /// The console input record of this key.
    fn record(&self) -> INPUT_RECORD {
        INPUT_RECORD {
            EventType: KEY_EVENT as u16,
            Event: INPUT_RECORD_0 { KeyEvent: self.0 },
        }
    }

    /// The UTF-16 unit that this record enters as text.
    pub fn text(&self) -> Option<u16> {
        const ALT: u16 = 0x12;
        // Alt with digits on the numeric keypad enters its character when Alt
        // is released.
        let entered = self.pressed() || self.virtual_key() == ALT;
        (entered && self.unit() != 0).then(|| self.unit())
    }

    /// Whether a terminal without this mode sends only the character: typed
    /// text, Ctrl with a letter, or Esc alone.
    pub fn is_plain(&self) -> bool {
        let flags = self.control_flags();
        let shift = flags & SHIFT_PRESSED != 0;
        let alt = flags & (LEFT_ALT_PRESSED | RIGHT_ALT_PRESSED) != 0;
        let control = flags & (LEFT_CTRL_PRESSED | RIGHT_CTRL_PRESSED) != 0;
        match self.unit() {
            0x1b => !(shift || alt || control),
            0x01..=0x1a => control && !alt && !shift && matches!(self.virtual_key(), 0x41..=0x5a),
            0 | 0x1c..=0x1f | 0x7f => false,
            _ => !self.pressed() || is_alt_gr(flags) || !(alt || control),
        }
    }
}

pub struct ConsoleInput(File);

impl ConsoleInput {
    pub fn open() -> io::Result<Self> {
        OpenOptions::new()
            .read(true)
            .write(true)
            .open("CONIN$")
            .map(Self)
    }

    /// Whether the console drops a modifier that is pressed without another
    /// key, as Windows Terminal 1.20 and later do while VT input is on.
    ///
    /// The release of a Shift key that is not held tells it. Other consoles keep
    /// this record in the queue, where it changes nothing.
    pub fn drops_modifiers(&self) -> io::Result<bool> {
        let record = INPUT_RECORD {
            EventType: KEY_EVENT as u16,
            Event: INPUT_RECORD_0 {
                KeyEvent: KEY_EVENT_RECORD {
                    wRepeatCount: 1,
                    wVirtualKeyCode: 0x10,
                    wVirtualScanCode: 0x2a,
                    ..Default::default()
                },
            },
        };
        let waiting = self.waiting_records()?;
        let mut written = 0;
        // SAFETY: The record is initialized, and the owned file keeps the handle live.
        state::status(unsafe {
            WriteConsoleInputW(self.0.as_raw_handle(), &record, 1, &mut written)
        })?;
        Ok(self.waiting_records()? == waiting)
    }

    /// Queues the press and release of a key, as typing would. Tests use it
    /// to give keys to a program that reads the console itself.
    pub fn push_key(&self, virtual_key: u16, unit: u16) -> io::Result<()> {
        let record = |down: bool| INPUT_RECORD {
            EventType: KEY_EVENT as u16,
            Event: INPUT_RECORD_0 {
                KeyEvent: KEY_EVENT_RECORD {
                    bKeyDown: i32::from(down),
                    wRepeatCount: 1,
                    wVirtualKeyCode: virtual_key,
                    uChar: KEY_EVENT_RECORD_0 { UnicodeChar: unit },
                    ..Default::default()
                },
            },
        };
        let records = [record(true), record(false)];
        let mut written = 0;
        // SAFETY: both records are initialized, and the owned file keeps the
        // handle live.
        state::status(unsafe {
            WriteConsoleInputW(self.0.as_raw_handle(), records.as_ptr(), 2, &mut written)
        })
    }

    /// Queues key records as they are, with their scan codes and modifier
    /// states. Tests use it to give the editor keys as a keyboard would.
    pub fn push_records(&self, keys: &[EncodedKey]) -> io::Result<()> {
        let records: Vec<INPUT_RECORD> = keys.iter().map(EncodedKey::record).collect();
        let length = u32::try_from(records.len()).map_err(io::Error::other)?;
        let mut written = 0;
        // SAFETY: every record is initialized, and the owned file keeps the
        // handle live.
        state::status(unsafe {
            WriteConsoleInputW(
                self.0.as_raw_handle(),
                records.as_ptr(),
                length,
                &mut written,
            )
        })
    }

    fn waiting_records(&self) -> io::Result<u32> {
        let mut count = 0;
        // SAFETY: The count is writable, and the owned file keeps the handle live.
        state::status(unsafe {
            GetNumberOfConsoleInputEvents(self.0.as_raw_handle(), &mut count)
        })?;
        Ok(count)
    }

    pub fn wait(&self, timeout: Duration) -> io::Result<bool> {
        let millis = timeout.as_millis().min(u128::from(u32::MAX - 1)) as u32;
        // SAFETY: The owned file keeps the input handle live throughout the wait.
        match unsafe { WaitForSingleObject(self.0.as_raw_handle(), millis) } {
            WAIT_FAILED => Err(io::Error::last_os_error()),
            status => Ok(status == WAIT_OBJECT_0),
        }
    }

    /// Takes the record at the head of the console queue when it is a key
    /// with a virtual key or a scan code, such as a modifier pressed alone.
    /// A VT character packet and any other record stay for the caller.
    pub fn take_key(&self) -> io::Result<Option<EncodedKey>> {
        let mut record = INPUT_RECORD::default();
        let mut count = 0;
        let handle = self.0.as_raw_handle();
        // SAFETY: Both out-pointers refer to writable storage for one record.
        if unsafe { PeekConsoleInputW(handle, &mut record, 1, &mut count) } == 0 {
            return Err(io::Error::last_os_error());
        }
        let Some(key) = key_record(record).filter(|_| count == 1) else {
            return Ok(None);
        };
        if key.wVirtualKeyCode == 0 && key.wVirtualScanCode == 0 {
            return Ok(None);
        }
        // SAFETY: Same live handle and out-pointers as above. The caller is
        // the console's reader, so the peeked record is still at the head.
        if unsafe { ReadConsoleInputW(handle, &mut record, 1, &mut count) } == 0 {
            return Err(io::Error::last_os_error());
        }
        Ok(key_record(record).filter(|_| count == 1).map(EncodedKey))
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
    key_record(record).map(diagnostic_key)
}

fn diagnostic_key(key: KEY_EVENT_RECORD) -> DiagnosticKey {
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
        return DiagnosticKey::Text;
    }
    DiagnosticKey::Physical {
        virtual_key: vk,
        scan_code: key.wVirtualScanCode,
        repeat: key.wRepeatCount,
        control_flags: flags,
        pressed: key.bKeyDown != 0,
        control_unit,
    }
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
    Some(Transition {
        held: held(key.dwControlKeyState),
        pressed: key.bKeyDown != 0,
    })
}

fn held(flags: u32) -> Modifiers {
    let left_alt = flags & LEFT_ALT_PRESSED != 0;
    let right_alt = flags & RIGHT_ALT_PRESSED != 0;
    let left_control = flags & LEFT_CTRL_PRESSED != 0;
    let right_control = flags & RIGHT_CTRL_PRESSED != 0;
    // AltGr can report right Alt plus an emulated left Ctrl.
    let alt_gr = is_alt_gr(flags);
    Modifiers {
        shift: flags & SHIFT_PRESSED != 0,
        control: (left_control || right_control) && !alt_gr,
        alt: (left_alt || right_alt) && !alt_gr,
    }
}

#[cfg(test)]
mod tests;
