//! Example hiewbie pixels plugin, plugin ABI 2.
//!
//! The manifest line `contributes=pixels@1` and the view line of the kind
//! `pixels` draw the tiles of a PXT1 file, a toy format made up for this
//! example:
//!
//! ```text
//! offset 0   4 bytes   "PXT1"
//! offset 4   1 byte    count of 1-bit tiles
//! offset 5   1 byte    count of 2-bit tiles
//! offset 6   2 bytes   reserved
//! offset 8             the 1-bit tiles, 8 bytes each: one byte for each row,
//!                      bit 7 is the left pixel
//! then                 the 2-bit tiles, 16 bytes each: 8 bytes of low bits,
//!                      then 8 bytes of high bits, as in NES CHR
//! ```
//!
//! The command `tiles` opens the view. Its reply is a grid of palette indices
//! with the bytes behind each tile:
//!
//! ```text
//! Q 0 0f380f                 palette entry 0
//! Y 0 0330000003300000...    the first row, one hex digit per cell
//! Z 0 0 8 8 8 8              the tile at cell 0,0 is 8 bytes at offset 8
//! ```
//!
//! A digit on a cell sets that pixel. The reply proposes the changed bytes
//! with `E <offset> <hex bytes>` records and draws the tiles as they would be
//! after the change. The user reviews the proposal as one edit. Without an
//! invocation, as with `--run-extension`, the module lists the tiles as
//! rows.
//!
//! Build with `examples/plugins/build.sh`; the script packs the module and
//! `tile-pixels.manifest` into `tile-pixels.hxe`.

#![no_std]

use core::ptr::{addr_of, addr_of_mut};

#[link(wasm_import_module = "hiewbie")]
unsafe extern "C" {
    fn document_len() -> i64;
    /// Copy up to `len` document bytes from `offset` to `to` and return the
    /// number of copied bytes.
    fn read(offset: i64, to: *mut u8, len: i32) -> i32;
    /// Read one ABI 2 context field.
    fn context(kind: i32) -> i64;
    /// Copy the invocation to `to` and return its length.
    fn invocation(to: *mut u8, len: i32) -> i32;
}

const MAX_OUTPUT: usize = 64 * 1024;
const HEADER: usize = 8;
/// Tiles of each depth that the grid shows: 15 rows of tiles each, so that
/// both depths and the row between them fit into 256 rows.
const MAX_TILES: usize = 60;
const DATA: usize = HEADER + MAX_TILES * 8 + MAX_TILES * 16;
/// Tiles in a row of the grid.
const ACROSS: usize = 4;
const WIDTH: usize = ACROSS * 8;
const MAX_ROWS: usize = 256;
/// Rows between the 1-bit and the 2-bit tiles.
const GAP: usize = 2;
const CONTEXT_VIEW_ROW: i32 = 9;
const CONTEXT_VIEW_COLUMN: i32 = 10;
const CONTEXT_ACTION: i32 = 11;
const EVENT_ACTION: i32 = 1 << 7;
/// Four shades of green for the pixel values, and a gray between tiles.
const PALETTE: [&[u8]; 5] = [b"0f380f", b"306230", b"8bac0f", b"9bbc0f", b"5a5a5a"];
const BACKGROUND: u8 = 4;

static mut OUTPUT: [u8; MAX_OUTPUT] = [0; MAX_OUTPUT];
/// The header and the tiles that the grid shows.
static mut BYTES: [u8; DATA] = [0; DATA];
static mut CELLS: [u8; WIDTH * MAX_ROWS] = [0; WIDTH * MAX_ROWS];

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
    // SAFETY: a zero-sized copy needs no destination buffer.
    let viewing = unsafe { invocation(core::ptr::null_mut(), 0) } > 0;
    let Some(mut file) = File::read() else {
        return Report::new().text(b"M Not a PXT1 file\n").finish();
    };
    if viewing {
        file.draw(None)
    } else {
        file.list()
    }
}

/// The view redraws after an edit, and a key on a cell sets its pixel.
#[unsafe(no_mangle)]
pub extern "C" fn hiewbie_update(events: i32) -> i32 {
    let Some(mut file) = File::read() else {
        return Report::new().text(b"M Not a PXT1 file\n").finish();
    };
    if events & EVENT_ACTION == 0 {
        return file.draw(None);
    }
    // SAFETY: imports without memory arguments.
    let (key, x, y) = unsafe {
        (
            context(CONTEXT_ACTION),
            context(CONTEXT_VIEW_COLUMN),
            context(CONTEXT_VIEW_ROW),
        )
    };
    file.set(key, x, y)
}

/// A tile: where its bytes are and how deep it is.
#[derive(Clone, Copy)]
struct Tile {
    /// Its index among the tiles of its depth.
    index: usize,
    offset: usize,
    deep: bool,
    /// The cell of its top left pixel.
    x: usize,
    y: usize,
}

impl Tile {
    fn len(self) -> usize {
        if self.deep { 16 } else { 8 }
    }

    fn pixel(self, bytes: &[u8], px: usize, py: usize) -> u8 {
        let bit = |byte: u8| (byte >> (7 - px)) & 1;
        let low = bit(bytes[self.offset + py]);
        if self.deep {
            low | bit(bytes[self.offset + 8 + py]) << 1
        } else {
            low
        }
    }

    /// The palette index of a pixel value.
    fn color(self, value: u8) -> u8 {
        if self.deep { value } else { value * 3 }
    }
}

struct File {
    /// The tiles of each depth that fit into the document and the grid.
    shallow: usize,
    deep: usize,
    /// What the header counts.
    counted: (usize, usize),
}

impl File {
    fn read() -> Option<Self> {
        // SAFETY: the host calls one export at a time, on one thread.
        let bytes = unsafe { &mut *addr_of_mut!(BYTES) };
        // SAFETY: an import without memory arguments.
        let length = usize::try_from(unsafe { document_len() }).ok()?;
        // SAFETY: the host writes at most `DATA` bytes to `bytes`.
        let copied = unsafe { read(0, bytes.as_mut_ptr(), DATA as i32) };
        let copied = usize::try_from(copied).ok()?.min(length);
        if copied < HEADER || &bytes[..4] != b"PXT1" {
            return None;
        }
        let counted = (usize::from(bytes[4]), usize::from(bytes[5]));
        let shallow = counted.0.min(MAX_TILES).min((copied - HEADER) / 8);
        let deep_start = HEADER + counted.0 * 8;
        let deep = counted
            .1
            .min(MAX_TILES)
            .min(copied.saturating_sub(deep_start) / 16);
        Some(Self {
            shallow,
            deep,
            counted,
        })
    }

    /// The tile `index` of all tiles, 1-bit ones first.
    fn tile(&self, index: usize) -> Tile {
        let deep = index >= self.shallow;
        let (local, top) = if deep {
            (index - self.shallow, self.deep_top())
        } else {
            (index, 0)
        };
        Tile {
            index: local,
            offset: if deep {
                HEADER + self.counted.0 * 8 + local * 16
            } else {
                HEADER + local * 8
            },
            deep,
            x: local % ACROSS * 8,
            y: top + local / ACROSS * 8,
        }
    }

    fn tiles(&self) -> usize {
        self.shallow + self.deep
    }

    /// The first row of the 2-bit tiles.
    fn deep_top(&self) -> usize {
        match self.shallow {
            0 => 0,
            count => count.div_ceil(ACROSS) * 8 + GAP,
        }
    }

    fn height(&self) -> usize {
        match self.deep {
            0 => self.shallow.div_ceil(ACROSS) * 8,
            count => self.deep_top() + count.div_ceil(ACROSS) * 8,
        }
    }

    /// The tile under a cell.
    fn tile_at(&self, x: usize, y: usize) -> Option<Tile> {
        (0..self.tiles())
            .map(|index| self.tile(index))
            .find(|tile| (tile.x..tile.x + 8).contains(&x) && (tile.y..tile.y + 8).contains(&y))
    }

    fn summary(&self, report: &mut Report) {
        report.text(b"M PXT1: ");
        report.number(self.counted.0 as u64);
        report.text(b" 1-bit and ");
        report.number(self.counted.1 as u64);
        report.text(b" 2-bit tiles");
        if self.tiles() < self.counted.0 + self.counted.1 {
            report.text(b", ");
            report.number(self.tiles() as u64);
            report.text(b" shown");
        }
        report.text(b"\n");
    }

    /// The grid, with `patch` written over the document's bytes.
    fn draw(&mut self, patch: Option<Patch>) -> i32 {
        let mut report = Report::new();
        match patch {
            Some(patch) => patch.describe(&mut report),
            None => self.summary(&mut report),
        }
        if self.tiles() == 0 {
            return report.finish();
        }
        // SAFETY: the host calls one export at a time, on one thread.
        let (bytes, cells) = unsafe { (&mut *addr_of_mut!(BYTES), &mut *addr_of_mut!(CELLS)) };
        if let Some(patch) = patch {
            for (offset, byte) in patch.bytes.into_iter().flatten() {
                bytes[offset] = byte;
            }
        }
        let height = self.height();
        cells[..WIDTH * height].fill(BACKGROUND);
        for index in 0..self.tiles() {
            let tile = self.tile(index);
            for py in 0..8 {
                for px in 0..8 {
                    let cell = (tile.y + py) * WIDTH + tile.x + px;
                    cells[cell] = tile.color(tile.pixel(bytes, px, py));
                }
            }
        }
        for (index, color) in PALETTE.iter().enumerate() {
            report.text(b"Q ");
            report.number(index as u64);
            report.text(b" ");
            report.text(color);
            report.text(b"\n");
        }
        for (row, cells) in cells[..WIDTH * height].chunks(WIDTH).enumerate() {
            report.text(b"Y ");
            report.number(row as u64);
            report.text(b" ");
            for cell in cells {
                report.text(&[b"0123456789abcdef"[usize::from(*cell)]]);
            }
            report.text(b"\n");
        }
        for index in 0..self.tiles() {
            let tile = self.tile(index);
            report.text(b"Z ");
            for value in [tile.x, tile.y, 8, 8, tile.offset, tile.len()] {
                report.number(value as u64);
                report.text(b" ");
            }
            report.trim();
            report.text(b"\n");
        }
        if let Some(patch) = patch {
            for (offset, byte) in patch.bytes.into_iter().flatten() {
                report.text(b"E ");
                report.number(offset as u64);
                report.text(b" ");
                report.hex(byte);
                report.text(b"\n");
            }
        }
        report.finish()
    }

    /// Set the pixel at cell `x`, `y` to the value of the digit `key`.
    fn set(&mut self, key: i64, x: i64, y: i64) -> i32 {
        let (Ok(x), Ok(y)) = (usize::try_from(x), usize::try_from(y)) else {
            return self.say(b"M Select a pixel of a tile first\n");
        };
        let Some(tile) = self.tile_at(x, y) else {
            return self.say(b"M Select a pixel of a tile first\n");
        };
        let value = match u8::try_from(key) {
            Ok(digit @ b'0'..=b'3') => digit - b'0',
            _ => return self.say(b"M Keys 0 to 3 set the selected pixel\n"),
        };
        if !tile.deep && value > 1 {
            return self.say(b"M A 1-bit tile takes 0 or 1\n");
        }
        // SAFETY: the host calls one export at a time, on one thread.
        let bytes = unsafe { &*addr_of!(BYTES) };
        let (px, py) = (x - tile.x, y - tile.y);
        let old = tile.pixel(bytes, px, py);
        if old == value {
            return self.say(b"M The pixel already has this value\n");
        }
        let mask = 0x80 >> px;
        let plane = |offset: usize, bit: u8| {
            let byte = bytes[offset];
            let changed = if bit == 0 { byte & !mask } else { byte | mask };
            (changed != byte).then_some((offset, changed))
        };
        let low = tile.offset + py;
        let patch = Patch {
            tile,
            x: px,
            y: py,
            old,
            new: value,
            bytes: [
                plane(low, value & 1),
                if tile.deep {
                    plane(low + 8, value >> 1)
                } else {
                    None
                },
            ],
        };
        self.draw(Some(patch))
    }

    /// Redraw the grid with a message instead of the summary.
    fn say(&mut self, message: &[u8]) -> i32 {
        let shown = self.draw(None);
        // SAFETY: the host calls one export at a time, on one thread.
        let output = unsafe { &mut *addr_of_mut!(OUTPUT) };
        let len = usize::try_from(shown).unwrap_or(0);
        // The summary is the first line; put the message in its place.
        let first = output[..len].iter().position(|byte| *byte == b'\n').map_or(0, |end| end + 1);
        let rest = len - first;
        if message.len() + rest > MAX_OUTPUT {
            return shown;
        }
        output.copy_within(first..len, message.len());
        output[..message.len()].copy_from_slice(message);
        (message.len() + rest) as i32
    }

    /// One row for each tile, for `--run-extension`.
    fn list(&mut self) -> i32 {
        let mut report = Report::new();
        self.summary(&mut report);
        for index in 0..self.tiles() {
            let tile = self.tile(index);
            report.text(b"G ");
            report.number(tile.offset as u64);
            report.text(b" ");
            report.number(tile.len() as u64);
            report.text(if tile.deep { b" 2-bit tile " } else { b" 1-bit tile " });
            report.number(tile.index as u64);
            report.text(b"\n");
        }
        report.finish()
    }
}

/// A changed pixel and the bytes that change with it.
#[derive(Clone, Copy)]
struct Patch {
    tile: Tile,
    x: usize,
    y: usize,
    old: u8,
    new: u8,
    /// The low plane, then the high plane of a 2-bit tile.
    bytes: [Option<(usize, u8)>; 2],
}

impl Patch {
    fn describe(self, report: &mut Report) {
        report.text(if self.tile.deep {
            b"M 2-bit tile "
        } else {
            b"M 1-bit tile "
        });
        report.number(self.tile.index as u64);
        report.text(b", pixel ");
        report.number(self.x as u64);
        report.text(b",");
        report.number(self.y as u64);
        report.text(b": ");
        report.number(u64::from(self.old));
        report.text(b" to ");
        report.number(u64::from(self.new));
        report.text(b"\n");
    }
}

struct Report {
    len: usize,
}

impl Report {
    fn new() -> Self {
        Self { len: 0 }
    }

    fn text(&mut self, text: &[u8]) -> &mut Self {
        // SAFETY: the host calls one export at a time, on one thread.
        let output = unsafe { &mut *addr_of_mut!(OUTPUT) };
        let end = (self.len + text.len()).min(MAX_OUTPUT);
        output[self.len..end].copy_from_slice(&text[..end - self.len]);
        self.len = end;
        self
    }

    fn number(&mut self, mut value: u64) {
        let mut digits = [0; 20];
        let mut start = digits.len();
        loop {
            start -= 1;
            digits[start] = b'0' + (value % 10) as u8;
            value /= 10;
            if value == 0 {
                break;
            }
        }
        self.text(&digits[start..]);
    }

    fn hex(&mut self, byte: u8) {
        const DIGITS: &[u8; 16] = b"0123456789ABCDEF";
        self.text(&[DIGITS[usize::from(byte >> 4)], DIGITS[usize::from(byte & 15)]]);
    }

    /// Drop a trailing space.
    fn trim(&mut self) {
        // SAFETY: the host calls one export at a time, on one thread.
        let output = unsafe { &*addr_of!(OUTPUT) };
        if self.len > 0 && output[self.len - 1] == b' ' {
            self.len -= 1;
        }
    }

    fn finish(&mut self) -> i32 {
        self.len as i32
    }
}

#[panic_handler]
fn panic(_: &core::panic::PanicInfo<'_>) -> ! {
    core::arch::wasm32::unreachable()
}
