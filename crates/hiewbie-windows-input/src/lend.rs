//! Lend the console to a HEM module that draws on it and reads its keys, as
//! a module does in HIEW's own process.
//!
//! While the console is lent the editor neither draws nor reads input. The
//! module gets the classic input mode, because a module asks for virtual-key
//! codes and VT input would give it escape sequences instead. When the editor
//! takes the console back for one of the module's questions, it keeps the
//! module's modes and screen and puts them back when it lends the console
//! again, as HIEW restores what its dialogs covered.

use std::{
    fs::{File, OpenOptions},
    io,
    os::windows::io::AsRawHandle,
    time::{Duration, Instant},
};

use windows_sys::Win32::System::Console::{
    CHAR_INFO, CONSOLE_CURSOR_INFO, CONSOLE_SCREEN_BUFFER_INFO, COORD,
    ENABLE_VIRTUAL_TERMINAL_INPUT, GetConsoleCursorInfo, GetConsoleMode,
    GetConsoleScreenBufferInfo, GetNumberOfConsoleInputEvents, INPUT_RECORD, INPUT_RECORD_0,
    KEY_EVENT, KEY_EVENT_RECORD, KEY_EVENT_RECORD_0, PeekConsoleInputW, ReadConsoleInputW,
    ReadConsoleOutputCharacterW, ReadConsoleOutputW, SMALL_RECT, SetConsoleCursorInfo,
    SetConsoleMode, WriteConsoleInputW, WriteConsoleOutputW,
};

use crate::state::status;

const VK_ESCAPE: u16 = 0x1B;
/// The input records searched for an Escape key.
const PEEKED: usize = 64;
/// The largest screen that is kept while the editor shows a dialog.
const MAX_CELLS: usize = 1 << 16;
/// Older consoles refuse a screen transfer of 64 KiB or more.
const BAND_CELLS: usize = 12 << 10;

#[derive(Clone, Copy)]
struct Modes {
    input: u32,
    output: u32,
    cursor: CONSOLE_CURSOR_INFO,
}

struct Screen {
    window: SMALL_RECT,
    cells: Vec<CHAR_INFO>,
}

/// The console while a module may use it.
pub struct LentConsole {
    input: File,
    output: File,
    editor: Modes,
    module: Option<(Modes, Option<Screen>)>,
    lent: bool,
    escape: Option<(Instant, u32)>,
}

impl LentConsole {
    /// Lends the console: keeps the editor's modes and turns VT input off.
    pub fn lend() -> io::Result<Self> {
        let open = |name| OpenOptions::new().read(true).write(true).open(name);
        let input = open("CONIN$")?;
        let output = open("CONOUT$")?;
        let editor = modes(&input, &output)?;
        let console = Self {
            input,
            output,
            editor,
            module: None,
            lent: true,
            escape: None,
        };
        console.set_input_mode(editor.input & !ENABLE_VIRTUAL_TERMINAL_INPUT)?;
        Ok(console)
    }

    /// Whether the module has the console now.
    pub fn is_lent(&self) -> bool {
        self.lent
    }

    /// Takes the console back for the editor: keeps the module's modes and
    /// screen, then restores the editor's modes. The editor redraws all of
    /// its screen afterwards.
    pub fn reclaim(&mut self) -> io::Result<()> {
        if !self.lent {
            return Ok(());
        }
        let module = modes(&self.input, &self.output)?;
        let screen = self.read_screen().ok().flatten();
        self.module = Some((module, screen));
        self.lent = false;
        self.escape = None;
        self.restore(self.editor)
    }

    /// Lends the console again with the modes and screen the module had.
    pub fn lend_again(&mut self) -> io::Result<()> {
        if self.lent {
            return Ok(());
        }
        self.lent = true;
        match self.module.take() {
            Some((modes, screen)) => {
                self.restore(modes)?;
                if let Some(screen) = screen {
                    self.write_screen(&screen)?;
                }
                Ok(())
            }
            None => self.set_input_mode(self.editor.input & !ENABLE_VIRTUAL_TERMINAL_INPUT),
        }
    }

    /// Ends the loan when the module has ended: the editor's modes return.
    pub fn release(mut self) -> io::Result<()> {
        self.lent = false;
        self.restore(self.editor)
    }

    /// Whether an Escape key has waited in the queue for `after` while no
    /// one read the queue. Such a key is consumed, with the records before
    /// it: the module is not reading keys, and the editor treats it as its
    /// own Escape.
    pub fn stale_escape(&mut self, after: Duration) -> io::Result<bool> {
        let waiting = self.waiting()?;
        let Some(index) = self.escape_index()? else {
            self.escape = None;
            return Ok(false);
        };
        let now = Instant::now();
        match self.escape {
            Some((since, seen)) if waiting >= seen => {
                if now.duration_since(since) < after {
                    return Ok(false);
                }
                self.escape = None;
                self.consume(index + 1)?;
                Ok(true)
            }
            _ => {
                self.escape = Some((now, waiting));
                Ok(false)
            }
        }
    }

    /// Whether an Escape key waits in the queue. A module's IsKeyBreak sees
    /// it, as in HIEW.
    pub fn escape_waiting(&self) -> io::Result<bool> {
        Ok(self.escape_index()?.is_some())
    }

    /// Consumes the first waiting Escape key and the records before it.
    pub fn take_escape(&mut self) -> io::Result<()> {
        self.escape = None;
        match self.escape_index()? {
            Some(index) => self.consume(index + 1),
            None => Ok(()),
        }
    }

    fn set_input_mode(&self, mode: u32) -> io::Result<()> {
        // SAFETY: the owned file keeps the console input handle live.
        status(unsafe { SetConsoleMode(self.input.as_raw_handle(), mode) })
    }

    fn restore(&self, modes: Modes) -> io::Result<()> {
        // SAFETY: the owned files keep both handles live; the cursor
        // information is initialized.
        let results = unsafe {
            [
                SetConsoleMode(self.input.as_raw_handle(), modes.input),
                SetConsoleMode(self.output.as_raw_handle(), modes.output),
                SetConsoleCursorInfo(self.output.as_raw_handle(), &modes.cursor),
            ]
        };
        results.into_iter().try_for_each(status)
    }

    fn waiting(&self) -> io::Result<u32> {
        let mut count = 0;
        // SAFETY: the count is writable; the owned file keeps the handle live.
        status(unsafe { GetNumberOfConsoleInputEvents(self.input.as_raw_handle(), &mut count) })?;
        Ok(count)
    }

    fn escape_index(&self) -> io::Result<Option<usize>> {
        let mut records = [INPUT_RECORD::default(); PEEKED];
        let mut count = 0;
        // SAFETY: the buffer holds PEEKED records and the count is writable.
        status(unsafe {
            PeekConsoleInputW(
                self.input.as_raw_handle(),
                records.as_mut_ptr(),
                PEEKED as u32,
                &mut count,
            )
        })?;
        let count = (count as usize).min(PEEKED);
        Ok(records[..count].iter().position(is_escape_press))
    }

    fn consume(&self, mut left: usize) -> io::Result<()> {
        let mut records = [INPUT_RECORD::default(); PEEKED];
        while left > 0 {
            let wanted = left.min(PEEKED);
            let mut count = 0;
            // SAFETY: the buffer holds at least `wanted` records.
            status(unsafe {
                ReadConsoleInputW(
                    self.input.as_raw_handle(),
                    records.as_mut_ptr(),
                    wanted as u32,
                    &mut count,
                )
            })?;
            if count == 0 {
                break;
            }
            left = left.saturating_sub(count as usize);
        }
        Ok(())
    }

    fn read_screen(&self) -> io::Result<Option<Screen>> {
        let mut info = CONSOLE_SCREEN_BUFFER_INFO::default();
        // SAFETY: the information is writable; the owned file keeps the
        // handle live.
        status(unsafe { GetConsoleScreenBufferInfo(self.output.as_raw_handle(), &mut info) })?;
        let window = info.srWindow;
        let Some((width, height)) = size(window) else {
            return Ok(None);
        };
        if width * height > MAX_CELLS {
            return Ok(None);
        }
        let mut cells = vec![CHAR_INFO::default(); width * height];
        for (top, rows) in bands(window, width) {
            let mut region = band_region(window, top, rows);
            let start = (top - window.Top) as usize * width;
            // SAFETY: the band fits in the vector from `start`.
            status(unsafe {
                ReadConsoleOutputW(
                    self.output.as_raw_handle(),
                    cells[start..].as_mut_ptr(),
                    coord(width, rows),
                    COORD { X: 0, Y: 0 },
                    &mut region,
                )
            })?;
        }
        Ok(Some(Screen { window, cells }))
    }

    fn write_screen(&self, screen: &Screen) -> io::Result<()> {
        let window = screen.window;
        let Some((width, _)) = size(window) else {
            return Ok(());
        };
        for (top, rows) in bands(window, width) {
            let mut region = band_region(window, top, rows);
            let start = (top - window.Top) as usize * width;
            // SAFETY: the band was read into the vector from `start`.
            status(unsafe {
                WriteConsoleOutputW(
                    self.output.as_raw_handle(),
                    screen.cells[start..].as_ptr(),
                    coord(width, rows),
                    COORD { X: 0, Y: 0 },
                    &mut region,
                )
            })?;
        }
        Ok(())
    }
}

/// A key record that waited in the console input.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct WaitingKey {
    pub pressed: bool,
    pub repeat: u16,
    pub virtual_key: u16,
    pub scan_code: u16,
    /// The UTF-16 unit of the key's character, or 0.
    pub unit: u16,
    /// The control-key state, such as `LEFT_CTRL_PRESSED`.
    pub control: u32,
}

/// Takes up to `limit` records that wait in the console input and returns
/// the key records among them, or `None` when the process has no console.
/// A module that types keys for HIEW writes them there; a run without the
/// editor's screen takes them, so they do not reach the shell afterwards.
pub fn take_waiting_keys(limit: usize) -> io::Result<Option<Vec<WaitingKey>>> {
    let Ok(input) = OpenOptions::new().read(true).write(true).open("CONIN$") else {
        return Ok(None);
    };
    let mut count = 0;
    // SAFETY: the count is writable; the owned file keeps the handle live.
    status(unsafe { GetNumberOfConsoleInputEvents(input.as_raw_handle(), &mut count) })?;
    let mut left = (count as usize).min(limit);
    let mut keys = Vec::new();
    let mut records = [INPUT_RECORD::default(); PEEKED];
    while left > 0 {
        let wanted = left.min(PEEKED);
        let mut read = 0;
        // SAFETY: the buffer holds at least `wanted` records, and at least
        // that many wait, so the call does not block.
        status(unsafe {
            ReadConsoleInputW(
                input.as_raw_handle(),
                records.as_mut_ptr(),
                wanted as u32,
                &mut read,
            )
        })?;
        let read = (read as usize).min(wanted);
        if read == 0 {
            break;
        }
        for record in &records[..read] {
            if u32::from(record.EventType) != KEY_EVENT {
                continue;
            }
            // SAFETY: a KEY_EVENT record holds a key event.
            let key = unsafe { record.Event.KeyEvent };
            keys.push(WaitingKey {
                pressed: key.bKeyDown != 0,
                repeat: key.wRepeatCount,
                virtual_key: key.wVirtualKeyCode,
                scan_code: key.wVirtualScanCode,
                // SAFETY: both members of the union are 16-bit values.
                unit: unsafe { key.uChar.UnicodeChar },
                control: key.dwControlKeyState,
            });
        }
        left -= read;
    }
    Ok(Some(keys))
}

/// Writes keys taken by [`take_waiting_keys`] back to the console input, in
/// order, so that whoever reads the console next gets them as typed.
pub fn put_back_keys(keys: &[WaitingKey]) -> io::Result<()> {
    if keys.is_empty() {
        return Ok(());
    }
    let input = OpenOptions::new().read(true).write(true).open("CONIN$")?;
    let records: Vec<INPUT_RECORD> = keys
        .iter()
        .map(|key| INPUT_RECORD {
            EventType: KEY_EVENT as u16,
            Event: INPUT_RECORD_0 {
                KeyEvent: KEY_EVENT_RECORD {
                    bKeyDown: i32::from(key.pressed),
                    wRepeatCount: key.repeat,
                    wVirtualKeyCode: key.virtual_key,
                    wVirtualScanCode: key.scan_code,
                    uChar: KEY_EVENT_RECORD_0 {
                        UnicodeChar: key.unit,
                    },
                    dwControlKeyState: key.control,
                },
            },
        })
        .collect();
    let mut written = 0;
    // SAFETY: the records are initialized key events; the owned file keeps
    // the handle live.
    status(unsafe {
        WriteConsoleInputW(
            input.as_raw_handle(),
            records.as_ptr(),
            records.len() as u32,
            &mut written,
        )
    })
}

/// The characters of one row of the active screen buffer. Tests use it to
/// see what a program that draws on the console has drawn.
pub fn screen_row(row: i16) -> io::Result<String> {
    let output = OpenOptions::new().read(true).write(true).open("CONOUT$")?;
    let mut info = CONSOLE_SCREEN_BUFFER_INFO::default();
    // SAFETY: the information is writable; the file keeps the handle live.
    status(unsafe { GetConsoleScreenBufferInfo(output.as_raw_handle(), &mut info) })?;
    let width = usize::try_from(info.dwSize.X).unwrap_or(0);
    let mut units = vec![0u16; width];
    let mut read = 0;
    // SAFETY: the buffer holds `width` units.
    status(unsafe {
        ReadConsoleOutputCharacterW(
            output.as_raw_handle(),
            units.as_mut_ptr(),
            width as u32,
            COORD { X: 0, Y: row },
            &mut read,
        )
    })?;
    units.truncate(read as usize);
    Ok(String::from_utf16_lossy(&units))
}

fn modes(input: &File, output: &File) -> io::Result<Modes> {
    let mut modes = Modes {
        input: 0,
        output: 0,
        cursor: CONSOLE_CURSOR_INFO::default(),
    };
    // SAFETY: the out-pointers are writable; the files keep the handles live.
    let results = unsafe {
        [
            GetConsoleMode(input.as_raw_handle(), &mut modes.input),
            GetConsoleMode(output.as_raw_handle(), &mut modes.output),
            GetConsoleCursorInfo(output.as_raw_handle(), &mut modes.cursor),
        ]
    };
    results.into_iter().try_for_each(status)?;
    Ok(modes)
}

fn is_escape_press(record: &INPUT_RECORD) -> bool {
    if u32::from(record.EventType) != KEY_EVENT {
        return false;
    }
    // SAFETY: EventType identifies the initialized key-event union field.
    let key = unsafe { record.Event.KeyEvent };
    key.bKeyDown != 0 && key.wVirtualKeyCode == VK_ESCAPE
}

fn size(window: SMALL_RECT) -> Option<(usize, usize)> {
    let width = usize::try_from(i32::from(window.Right) - i32::from(window.Left) + 1).ok()?;
    let height = usize::try_from(i32::from(window.Bottom) - i32::from(window.Top) + 1).ok()?;
    (width > 0 && height > 0).then_some((width, height))
}

/// The first row and row count of each transfer.
fn bands(window: SMALL_RECT, width: usize) -> impl Iterator<Item = (i16, usize)> {
    let per_band = (BAND_CELLS / width).max(1);
    let rows = i32::from(window.Bottom) - i32::from(window.Top) + 1;
    (0..rows).step_by(per_band).map(move |offset| {
        let count = (rows - offset).min(per_band as i32);
        (window.Top + offset as i16, count as usize)
    })
}

fn band_region(window: SMALL_RECT, top: i16, rows: usize) -> SMALL_RECT {
    SMALL_RECT {
        Left: window.Left,
        Top: top,
        Right: window.Right,
        Bottom: top + rows as i16 - 1,
    }
}

fn coord(width: usize, rows: usize) -> COORD {
    COORD {
        X: width as i16,
        Y: rows as i16,
    }
}
