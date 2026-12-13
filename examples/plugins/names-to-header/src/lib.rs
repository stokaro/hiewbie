//! Example hiewbie plugin that reads names, plugin ABI 1.
//!
//! Contributes the `extension.names-to-header.export` command. It writes the
//! user's names as a C header with one `#define` each. The manifest declares
//! `reads=names`, which lets the module call `hiewbie.names`, and `output=text`
//! for what it writes.
//!
//! Build with `examples/plugins/build.sh`; the script refreshes the module
//! and the SHA-256 in the manifest.

#![no_std]

use core::ptr::{addr_of, addr_of_mut};
use core::slice::Iter;

/// More than 16,384 annotations of 160 bytes with their numbers need.
const MAX_NAMES: usize = 4 * 1024 * 1024;
const MAX_REPORT: usize = 128;
/// Text collected before one `emit` call.
const CHUNK: usize = 4096;

static mut NAMES: [u8; MAX_NAMES] = [0; MAX_NAMES];
static mut REPORT: [u8; MAX_REPORT] = [0; MAX_REPORT];
static mut TEXT: [u8; CHUNK] = [0; CHUNK];

#[link(wasm_import_module = "hiewbie")]
unsafe extern "C" {
    fn document_len() -> i64;
    /// Copy up to `len` bytes of the list from `from` on to `to`, and return
    /// the length of the whole list.
    fn names(from: i32, to: *mut u8, len: i32) -> i32;
    /// Append `len` bytes at `from` to the output of this run.
    fn emit(from: *const u8, len: i32);
}

#[unsafe(no_mangle)]
pub extern "C" fn hiewbie_abi() -> i32 {
    1
}

#[unsafe(no_mangle)]
pub extern "C" fn hiewbie_output() -> *const u8 {
    addr_of!(REPORT).cast()
}

#[unsafe(no_mangle)]
pub extern "C" fn hiewbie_analyze(_len: i32) -> i32 {
    // SAFETY: the host calls one export at a time, on one thread, and writes
    // guest memory only during these calls, inside the buffers they name.
    let (list, report, text, size) = unsafe {
        let list = &mut *addr_of_mut!(NAMES);
        let len = names(0, list.as_mut_ptr(), MAX_NAMES as i32);
        let len = usize::try_from(len).unwrap_or(0).min(MAX_NAMES);
        (
            &list[..len],
            &mut *addr_of_mut!(REPORT),
            &mut *addr_of_mut!(TEXT),
            document_len(),
        )
    };
    let mut text = Writer {
        buffer: text,
        len: 0,
    };
    let mut written = 0;
    let mut rest = list.iter();
    while let Some(kind) = rest.next() {
        // `N <offset> <virtual address or -> <name>`; `C` lines are comments.
        // A long list has millions of characters, so each is read only once.
        if *kind != b'N' {
            rest.find(|&&byte| byte == b'\n');
            continue;
        }
        rest.next();
        let offset = number(&mut rest);
        let address = number(&mut rest);
        if written == 0 {
            text.put(b"/* Names from hiewbie, for a file of ");
            text.number(size as u64);
            text.put(b" bytes. */\n");
        }
        text.put(b"#define ");
        identifier(&mut rest, &mut text);
        text.put(b" 0x");
        text.hexadecimal(address.or(offset).unwrap_or(0));
        text.put(if address.is_some() {
            b"\n"
        } else {
            b" /* file offset */\n"
        });
        written += 1;
        // A name has at most 160 bytes.
        if text.len > CHUNK - 256 {
            text.emit();
        }
    }
    text.emit();

    let mut report = Writer {
        buffer: report,
        len: 0,
    };
    report.put(b"M ");
    if written == 0 {
        report.put(b"The file has no names; add one with Shift+F12 in Hex");
    } else {
        report.number(written);
        report.put(if written == 1 { b" name" } else { b" names" });
        report.put(b" as a C header");
    }
    report.put(b"\n");
    report.len as i32
}

/// Write the rest of the line as a C identifier: other characters become `_`.
fn identifier(rest: &mut Iter<'_, u8>, text: &mut Writer<'_>) {
    if rest.as_slice().first().is_none_or(|&byte| !starts(byte)) {
        text.put(b"_");
    }
    let mut len = text.len;
    for &byte in rest {
        if byte == b'\n' {
            break;
        }
        // Count a character of several bytes once.
        if byte & 0xc0 != 0x80
            && let Some(to) = text.buffer.get_mut(len)
        {
            *to = if byte.is_ascii_alphanumeric() { byte } else { b'_' };
            len += 1;
        }
    }
    text.len = len;
}

/// Whether an identifier needs nothing before this character.
fn starts(byte: u8) -> bool {
    byte != b'\n' && !byte.is_ascii_digit()
}

/// A decimal number up to the next space, or `None` for `-`.
fn number(rest: &mut Iter<'_, u8>) -> Option<u64> {
    let mut value = None;
    for &byte in rest {
        match byte {
            b'0'..=b'9' => {
                let digits: u64 = value.unwrap_or(0);
                value = Some(digits.wrapping_mul(10).wrapping_add(u64::from(byte - b'0')));
            }
            b' ' => break,
            _ => {}
        }
    }
    value
}

struct Writer<'a> {
    buffer: &'a mut [u8],
    len: usize,
}

impl Writer<'_> {
    fn put(&mut self, bytes: &[u8]) {
        if let Some(slot) = self.buffer.get_mut(self.len..self.len + bytes.len()) {
            slot.copy_from_slice(bytes);
            self.len += bytes.len();
        }
    }

    fn number(&mut self, value: u64) {
        self.digits(value, 10);
    }

    fn hexadecimal(&mut self, value: u64) {
        self.digits(value, 16);
    }

    fn digits(&mut self, mut value: u64, base: u64) {
        let mut digits = [0; 20];
        let mut first = digits.len();
        loop {
            first -= 1;
            digits[first] = b"0123456789abcdef"[(value % base) as usize];
            value /= base;
            if value == 0 {
                break;
            }
        }
        self.put(&digits[first..]);
    }

    fn emit(&mut self) {
        // SAFETY: the range lies in this buffer, and the host copies it
        // before the call returns.
        unsafe { emit(self.buffer.as_ptr(), self.len as i32) };
        self.len = 0;
    }
}

#[panic_handler]
fn panic(_: &core::panic::PanicInfo<'_>) -> ! {
    core::arch::wasm32::unreachable()
}
