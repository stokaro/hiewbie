//! Example hiewbie plugin that draws a resident map, plugin ABI 2.
//!
//! Shows the open document as rows of characters that fill the view. An `L`
//! record gives each character a range of its own, so the arrow keys and the
//! mouse select it, and Enter goes there. ABI 2 context gives the module the
//! resident region size and selection. Context updates redraw the map while
//! the editor remains usable, and `+` enlarges the selected part.
//!
//! Build with `examples/plugins/build.sh`; the script refreshes the module
//! and the SHA-256 in the manifest.

#![no_std]

use core::ptr::{addr_of, addr_of_mut};

#[link(wasm_import_module = "hiewbie")]
unsafe extern "C" {
    fn document_len() -> i64;
    /// Copy document bytes to `to` and return how many, at most 64 KiB.
    fn read(offset: i64, to: *mut u8, len: i32) -> i32;
    /// Read one ABI 2 context field.
    fn context(kind: i32) -> i64;
    /// The selected column of a legacy F11 result-view event.
    fn view_column() -> i32;
}

const MAX_OUTPUT: usize = 256 * 1024;
const MAX_COLUMNS: u64 = 120;
/// More rows with a range for each character could exceed the report.
const MAX_ROWS: u64 = 44;
/// The bytes at the start of a part that decide its character.
const SAMPLE: usize = 256;
const CONTEXT_VIEW_COLUMNS: i32 = 7;
const CONTEXT_VIEW_ROWS: i32 = 8;
const CONTEXT_VIEW_ROW: i32 = 9;
const CONTEXT_VIEW_COLUMN: i32 = 10;
const CONTEXT_ACTION: i32 = 11;
const EVENT_ACTION: i32 = 1 << 7;

static mut OUTPUT: [u8; MAX_OUTPUT] = [0; MAX_OUTPUT];
/// The part of the file that the map shows.
static mut SHOWN: Window = Window { start: 0, len: 0 };

#[derive(Clone, Copy)]
struct Window {
    start: u64,
    len: u64,
}

#[unsafe(no_mangle)]
pub extern "C" fn hiewbie_abi() -> i32 {
    2
}

#[unsafe(no_mangle)]
pub extern "C" fn hiewbie_output() -> *const u8 {
    addr_of!(OUTPUT).cast()
}

#[unsafe(no_mangle)]
pub extern "C" fn hiewbie_analyze(_len: i32) -> i32 {
    // SAFETY: the host calls one export at a time, on one thread.
    let len = unsafe { document_len() } as u64;
    draw(Window { start: 0, len })
}

/// Preserve the original interactive F11 result while the integrated command
/// opens a resident view. A resize has key zero and only redraws the map.
#[unsafe(no_mangle)]
pub extern "C" fn hiewbie_event(row: i32, key: i32) -> i32 {
    // SAFETY: the host calls one export at a time, on one thread.
    let (file, shown, column) = unsafe {
        (
            document_len() as u64,
            *addr_of!(SHOWN),
            view_column().max(0) as u64,
        )
    };
    zoom(file, shown, row.max(0) as u64, column, i64::from(key))
}

/// Replace the resident view after context changes. An action update zooms
/// around the host-owned row and column; all other updates redraw in place.
#[unsafe(no_mangle)]
pub extern "C" fn hiewbie_update(events: i32) -> i32 {
    // SAFETY: as above.
    let (file, shown) = unsafe { (document_len() as u64, *addr_of!(SHOWN)) };
    let shown = Window {
        len: shown.len.min(file),
        start: shown.start.min(file.saturating_sub(shown.len.min(file))),
    };
    if events & EVENT_ACTION == 0 {
        return draw(shown);
    }
    // SAFETY: context is a read-only host import.
    let (row, column, key) = unsafe {
        (
            context(CONTEXT_VIEW_ROW).max(0) as u64,
            context(CONTEXT_VIEW_COLUMN).max(0) as u64,
            context(CONTEXT_ACTION),
        )
    };
    zoom(file, shown, row, column, key)
}

fn zoom(file: u64, shown: Window, row: u64, column: u64, key: i64) -> i32 {
    let map = Map::new(shown);
    let selected = shown.start + (row * map.columns + column.min(map.columns - 1)) * map.part;
    let len = match key as u8 {
        b'+' => shown.len.div_ceil(4).max(map.columns),
        b'-' => shown.len.saturating_mul(4),
        b'0' => file,
        _ => return draw(shown),
    };
    let len = len.min(file);
    let start = selected.saturating_sub(len / 2).min(file - len);
    draw(Window { start, len })
}

struct Map {
    columns: u64,
    rows: u64,
    /// Bytes for one character.
    part: u64,
}

impl Map {
    fn new(shown: Window) -> Self {
        // SAFETY: context is a read-only host import.
        let (columns, rows) = unsafe {
            (
                context(CONTEXT_VIEW_COLUMNS),
                context(CONTEXT_VIEW_ROWS),
            )
        };
        let columns = (columns as u64).clamp(1, MAX_COLUMNS);
        let rows = (rows as u64).clamp(1, MAX_ROWS);
        Self {
            columns,
            rows,
            part: shown.len.div_ceil(columns * rows).max(1),
        }
    }
}

fn draw(shown: Window) -> i32 {
    // SAFETY: as above, and the host reads `OUTPUT` only after the call.
    let output = unsafe {
        *addr_of_mut!(SHOWN) = shown;
        &mut *addr_of_mut!(OUTPUT)
    };
    let map = Map::new(shown);
    let mut report = Text {
        buffer: output,
        len: 0,
    };
    let end = shown.start + shown.len;
    let mut offset = shown.start;
    for _ in 0..map.rows {
        if offset >= end {
            break;
        }
        let mut kinds = [Kind::Zeros; MAX_COLUMNS as usize];
        let mut columns = 0;
        let mut at = offset;
        while columns < map.columns as usize && at < end {
            kinds[columns] = classify(at, map.part.min(end - at));
            columns += 1;
            at += map.part;
        }
        report.row(offset, at.min(end) - offset, &kinds[..columns]);
        for column in 0..columns as u64 {
            let start = offset + column * map.part;
            report.put(b"L ");
            report.decimal(column);
            report.put(b" 1 ");
            report.decimal(start);
            report.put(b" ");
            report.decimal(map.part.min(end - start));
            report.put(b"\n");
        }
        offset = at;
    }
    report.put(b"M ");
    report.decimal(map.part);
    report.put(match map.part {
        1 => b" byte",
        _ => b" bytes",
    });
    report.put(b" in a character; + and - zoom, 0 shows the file\n");
    report.len as i32
}

#[derive(Clone, Copy, PartialEq)]
enum Kind {
    Zeros,
    Ones,
    Text,
    Data,
    Dense,
}

impl Kind {
    fn character(self) -> u8 {
        match self {
            Self::Zeros => b'.',
            Self::Ones => b'f',
            Self::Text => b't',
            Self::Data => b':',
            Self::Dense => b'#',
        }
    }

    fn style(self) -> Option<&'static [u8]> {
        match self {
            Self::Zeros | Self::Ones => Some(b"dim"),
            Self::Text => Some(b"good"),
            Self::Data => None,
            Self::Dense => Some(b"warning"),
        }
    }
}

/// What the first bytes of a part look like.
fn classify(offset: u64, len: u64) -> Kind {
    let mut bytes = [0; SAMPLE];
    let wanted = len.min(SAMPLE as u64) as i32;
    // SAFETY: the pointer and the length describe `bytes`.
    let count = unsafe { read(offset as i64, bytes.as_mut_ptr(), wanted) };
    let bytes = &bytes[..count.max(0) as usize];
    let mut seen = [false; 256];
    let (mut distinct, mut printable) = (0, 0);
    for byte in bytes {
        if !seen[usize::from(*byte)] {
            seen[usize::from(*byte)] = true;
            distinct += 1;
        }
        if matches!(byte, b' '..=b'~' | b'\t' | b'\r' | b'\n') {
            printable += 1;
        }
    }
    if distinct <= 1 {
        match bytes.first() {
            None | Some(0) => return Kind::Zeros,
            Some(0xff) => return Kind::Ones,
            _ => {}
        }
    }
    if printable == bytes.len() {
        Kind::Text
    } else if bytes.len() >= 64 && distinct * 2 > bytes.len() {
        // 256 random bytes have about 160 different values, and the same
        // amount of machine code has fewer than 100.
        Kind::Dense
    } else {
        Kind::Data
    }
}

struct Text<'a> {
    buffer: &'a mut [u8],
    len: usize,
}

impl Text<'_> {
    fn put(&mut self, bytes: &[u8]) {
        if let Some(slot) = self.buffer.get_mut(self.len..self.len + bytes.len()) {
            slot.copy_from_slice(bytes);
            self.len += bytes.len();
        }
    }

    fn decimal(&mut self, mut value: u64) {
        let mut digits = [0; 20];
        let mut first = digits.len();
        loop {
            first -= 1;
            digits[first] = b'0' + (value % 10) as u8;
            value /= 10;
            if value == 0 {
                break;
            }
        }
        self.put(&digits[first..]);
    }

    /// A row that goes to its range, with a style for each run of characters.
    fn row(&mut self, offset: u64, len: u64, kinds: &[Kind]) {
        self.put(b"G ");
        self.decimal(offset);
        self.put(b" ");
        self.decimal(len);
        self.put(b" ");
        for kind in kinds {
            self.put(&[kind.character()]);
        }
        self.put(b"\n");
        let mut column = 0;
        for run in kinds.chunk_by(|a, b| a == b) {
            if let Some(style) = run[0].style() {
                self.put(b"S ");
                self.decimal(column);
                self.put(b" ");
                self.decimal(run.len() as u64);
                self.put(b" ");
                self.put(style);
                self.put(b"\n");
            }
            column += run.len() as u64;
        }
    }
}

#[panic_handler]
fn panic(_: &core::panic::PanicInfo<'_>) -> ! {
    core::arch::wasm32::unreachable()
}
