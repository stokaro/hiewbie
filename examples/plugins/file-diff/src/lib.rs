//! Example hiewbie plugin that uses a large second file, plugin ABI 1.
//!
//! Contributes the `extension.file-diff.compare` command, which compares the
//! open document with a file that the user names. A `large-file` argument can
//! have 64 MiB, four times the memory of a module, so the module reads it in
//! parts with `hiewbie.read_argument`. Each difference is a row and a finding;
//! F3 colors them in the views.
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
    /// Copy up to `len` bytes of an argument to `to`, and return its length.
    fn argument(index: i32, to: *mut u8, len: i32) -> i32;
    /// Copy bytes of an argument from `offset` on, and return how many, at
    /// most 64 KiB.
    fn read_argument(index: i32, offset: i64, to: *mut u8, len: i32) -> i32;
    /// Show a short text while the analysis runs.
    fn progress(from: *const u8, len: i32);
}

const MAX_OUTPUT: usize = 192 * 1024;
/// A row and a finding take less than 160 bytes.
const MAX_DIFFERENCES: u64 = 1000;
/// Equal bytes that do not end a difference.
const MAX_GAP: u64 = 3;
/// The bytes of a difference that a row shows.
const SHOWN: usize = 8;
const PART: usize = 64 * 1024;

static mut OUTPUT: [u8; MAX_OUTPUT] = [0; MAX_OUTPUT];
static mut HERE: [u8; PART] = [0; PART];
static mut THERE: [u8; PART] = [0; PART];

#[unsafe(no_mangle)]
pub extern "C" fn hiewbie_abi() -> i32 {
    1
}

#[unsafe(no_mangle)]
pub extern "C" fn hiewbie_output() -> *const u8 {
    addr_of!(OUTPUT).cast()
}

#[unsafe(no_mangle)]
pub extern "C" fn hiewbie_analyze(_len: i32) -> i32 {
    // SAFETY: the host calls one export at a time, on one thread, and touches
    // guest memory during a call only for the imports above.
    let (output, here, there) = unsafe {
        (
            &mut *addr_of_mut!(OUTPUT),
            &mut *addr_of_mut!(HERE),
            &mut *addr_of_mut!(THERE),
        )
    };
    // SAFETY: a length of zero copies nothing.
    let (own, other) = unsafe {
        (
            document_len() as u64,
            argument(0, there.as_mut_ptr(), 0) as u64,
        )
    };
    let common = own.min(other);
    let mut report = Text {
        buffer: output,
        len: 0,
    };
    let mut found = 0;
    let mut open: Option<Difference> = None;
    let mut offset = 0;
    while offset < common && found < MAX_DIFFERENCES {
        show(offset, common);
        let wanted = (common - offset).min(PART as u64) as i32;
        // SAFETY: the pointers and the lengths describe `HERE` and `THERE`.
        let count = unsafe {
            read(offset as i64, here.as_mut_ptr(), wanted).min(read_argument(
                0,
                offset as i64,
                there.as_mut_ptr(),
                wanted,
            ))
        };
        if count <= 0 {
            break;
        }
        let count = count as usize;
        for (at, (a, b)) in here[..count].iter().zip(&there[..count]).enumerate() {
            let place = offset + at as u64;
            if a == b {
                if open
                    .as_ref()
                    .is_some_and(|open| place - open.end >= MAX_GAP)
                    && let Some(done) = open.take()
                {
                    report.difference(&done);
                    found += 1;
                    if found == MAX_DIFFERENCES {
                        break;
                    }
                }
                if let Some(open) = &mut open {
                    open.take(place, *a, *b);
                }
                continue;
            }
            let difference = open.get_or_insert(Difference {
                start: place,
                end: place,
                here: [0; SHOWN],
                there: [0; SHOWN],
            });
            difference.take(place, *a, *b);
            difference.end = place + 1;
        }
        offset += count as u64;
    }
    if let Some(done) = open.filter(|_| found < MAX_DIFFERENCES) {
        report.difference(&done);
        found += 1;
    }
    report.put(b"M ");
    if found == 0 && own == other {
        report.put(b"The files are equal");
    } else if found == MAX_DIFFERENCES {
        report.put(b"The first ");
        report.decimal(found, 0);
        report.put(b" differences");
    } else {
        report.decimal(found, 0);
        report.put(if found == 1 {
            b" difference"
        } else {
            b" differences" as &[u8]
        });
    }
    if own != other {
        report.put(if own < other {
            b"; the other file has "
        } else {
            b"; this file has " as &[u8]
        });
        report.decimal(own.abs_diff(other), 0);
        report.put(b" more bytes");
    }
    report.put(b"\n");
    report.len as i32
}

/// Show how much of the files is done.
fn show(done: u64, all: u64) {
    let mut buffer = [0; 32];
    let mut text = Text {
        buffer: &mut buffer,
        len: 0,
    };
    text.decimal(done * 100 / all, 0);
    text.put(b"% compared");
    // SAFETY: the pointer and the length describe `buffer`, which the host
    // copies before the call returns.
    unsafe { progress(text.buffer.as_ptr(), text.len as i32) };
}

struct Difference {
    start: u64,
    end: u64,
    here: [u8; SHOWN],
    there: [u8; SHOWN],
}

impl Difference {
    /// Keep the bytes at `place` if a row shows them.
    fn take(&mut self, place: u64, here: u8, there: u8) {
        let at = (place - self.start) as usize;
        if at < SHOWN {
            self.here[at] = here;
            self.there[at] = there;
        }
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

    /// Right-aligned in `width` characters.
    fn decimal(&mut self, mut value: u64, width: usize) {
        let mut digits = [b' '; 20];
        let mut first = digits.len();
        loop {
            first -= 1;
            digits[first] = b'0' + (value % 10) as u8;
            value /= 10;
            if value == 0 {
                break;
            }
        }
        self.put(&digits[first.min(digits.len() - width)..]);
    }

    fn hex(&mut self, byte: u8) {
        const DIGITS: &[u8; 16] = b"0123456789ABCDEF";
        self.put(&[
            DIGITS[usize::from(byte >> 4)],
            DIGITS[usize::from(byte & 15)],
        ]);
    }

    /// The bytes with a space between them, and dots if there are more.
    fn bytes(&mut self, bytes: &[u8; SHOWN], len: usize) {
        for (index, byte) in bytes.iter().take(len).enumerate() {
            if index > 0 {
                self.put(b" ");
            }
            self.hex(*byte);
        }
        if len > SHOWN {
            self.put(b" ..");
        }
    }

    /// A row with the bytes on both sides, and a finding with the other ones.
    fn difference(&mut self, difference: &Difference) {
        let len = (difference.end - difference.start) as usize;
        self.put(b"G ");
        self.decimal(difference.start, 0);
        self.put(b" ");
        self.decimal(len as u64, 0);
        self.put(b" ");
        for byte in (difference.start as u32).to_be_bytes() {
            self.hex(byte);
        }
        self.decimal(len as u64, 7);
        self.put(b"  ");
        let start = self.len;
        self.bytes(&difference.here, len);
        // A column wide enough for the longest text.
        while self.len < start + 3 * SHOWN + 4 {
            self.put(b" ");
        }
        self.bytes(&difference.there, len);
        self.put(b"\nF ");
        self.decimal(difference.start, 0);
        self.put(b" ");
        self.decimal(len as u64, 0);
        self.put(b" other: ");
        self.bytes(&difference.there, len);
        self.put(b"\nK magenta\n");
    }
}

#[panic_handler]
fn panic(_: &core::panic::PanicInfo<'_>) -> ! {
    core::arch::wasm32::unreachable()
}
