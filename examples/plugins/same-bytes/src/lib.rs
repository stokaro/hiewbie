//! Example hiewbie resident plugin, plugin ABI 2.
//!
//! Finds copies of the four bytes at the cursor within 32 KiB on either side.
//! A repeated pointer, constant or record tag then stands out. The module
//! reads around the cursor with `hiewbie.read`. ABI 2 cursor and revision
//! updates replace its resident list while the ordinary editor stays usable.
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
    /// Copy the invocation identity, or only report its UTF-8 length.
    fn invocation(to: *mut u8, len: i32) -> i32;
}

const MAX_OUTPUT: usize = 16 * 1024;
/// Bytes compared. Two are too common, and eight miss most constants.
const WIDTH: usize = 4;
const REACH: usize = 32 * 1024;
/// Copies reported on each side, so that one side cannot hide the other.
const MAX_SIDE: usize = 128;
const CONTEXT_CURSOR: i32 = 2;

static mut BYTES: [u8; 2 * REACH] = [0; 2 * REACH];
static mut OUTPUT: [u8; MAX_OUTPUT] = [0; MAX_OUTPUT];

#[unsafe(no_mangle)]
pub extern "C" fn hiewbie_abi() -> i32 {
    2
}

/// A module with `input=document` receives no bytes here.
#[unsafe(no_mangle)]
pub extern "C" fn hiewbie_input(_len: i32) -> *mut u8 {
    addr_of_mut!(BYTES).cast()
}

#[unsafe(no_mangle)]
pub extern "C" fn hiewbie_output() -> *const u8 {
    addr_of!(OUTPUT).cast()
}

#[unsafe(no_mangle)]
pub extern "C" fn hiewbie_analyze(_len: i32) -> i32 {
    draw()
}

/// Replace the resident list after the cursor or document changes.
#[unsafe(no_mangle)]
pub extern "C" fn hiewbie_update(_events: i32) -> i32 {
    draw()
}

fn draw() -> i32 {
    // SAFETY: the host calls one export at a time, on one thread, and touches
    // guest memory during a call only for the reads below.
    let (bytes, output) = unsafe { (&mut *addr_of_mut!(BYTES), &mut *addr_of_mut!(OUTPUT)) };
    // SAFETY: both functions take no pointers and context is read-only.
    let (len, cursor) = unsafe {
        (
            document_len() as u64,
            context(CONTEXT_CURSOR).max(0) as u64,
        )
    };
    // F11 keeps its original findings. An integrated invocation emits linked
    // resident rows instead. A zero-sized copy needs no destination buffer.
    let resident = unsafe { invocation(core::ptr::null_mut(), 0) > 0 };
    let mut report = Report {
        output,
        len: 0,
        resident,
    };
    let start = cursor.saturating_sub(REACH as u64);
    let end = len.min(cursor + REACH as u64);
    let size = end.saturating_sub(start) as usize;
    // SAFETY: `size` is at most the length of `BYTES`.
    let count = unsafe { read(start as i64, bytes.as_mut_ptr(), size as i32) };
    let bytes = &bytes[..usize::try_from(count).unwrap_or(0).min(size)];
    let at = (cursor - start) as usize;
    let Some(wanted) = bytes.get(at..at + WIDTH) else {
        report.text(b"M Place the cursor on four bytes\n");
        return report.len as i32;
    };

    let mut total = 0;
    let mut index = at + WIDTH;
    let mut side = 0;
    while index + WIDTH <= bytes.len() && side < MAX_SIDE {
        if &bytes[index..index + WIDTH] == wanted {
            report.finding(start + index as u64);
            side += 1;
            index += WIDTH;
        } else {
            index += 1;
        }
    }
    total += side;
    side = 0;
    let mut index = at;
    while index >= WIDTH && side < MAX_SIDE {
        if &bytes[index - WIDTH..index] == wanted {
            report.finding(start + (index - WIDTH) as u64);
            side += 1;
            index -= WIDTH;
        } else {
            index -= 1;
        }
    }
    total += side;
    report.text(b"M ");
    report.number(total as u64);
    report.text(if total == 1 {
        b" copy of the 4 bytes at the cursor within 32 KiB\n"
    } else {
        b" copies of the 4 bytes at the cursor within 32 KiB\n"
    });
    report.len as i32
}

struct Report<'a> {
    output: &'a mut [u8],
    len: usize,
    resident: bool,
}

impl Report<'_> {
    fn finding(&mut self, offset: u64) {
        self.text(if self.resident { b"G " } else { b"F " });
        self.number(offset);
        self.text(b" ");
        self.number(WIDTH as u64);
        if self.resident {
            self.text(b" ");
            for shift in (0..8).rev() {
                let digit = (offset >> (shift * 4) & 15) as usize;
                self.text(&b"0123456789ABCDEF"[digit..=digit]);
            }
            self.text(b"  same as the cursor\n");
        } else {
            self.text(b" same as the cursor\n");
        }
    }

    fn text(&mut self, text: &[u8]) {
        if let Some(slot) = self.output.get_mut(self.len..self.len + text.len()) {
            slot.copy_from_slice(text);
            self.len += text.len();
        }
    }

    fn number(&mut self, mut value: u64) {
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
        self.text(&digits[first..]);
    }
}

#[panic_handler]
fn panic(_: &core::panic::PanicInfo<'_>) -> ! {
    core::arch::wasm32::unreachable()
}
