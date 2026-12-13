//! Example hiewbie analysis plugin, plugin ABI 1.
//!
//! Reads the `TimeDateStamp` field of a PE file. One row names
//! `file.set-modified` with that time, another one `link.open` with the
//! description of the field. The manifest declares both with `writes=` and
//! `link=`, and the editor asks before it carries out such a row.
//! Its version 3 manifest contributes the command that opens these rows through
//! the ordinary command index.
//!
//! Build with `examples/plugins/build.sh`; the script refreshes the module
//! and the SHA-256 in the manifest.

#![no_std]

use core::ptr::{addr_of, addr_of_mut};

const MAX_OUTPUT: usize = 1024;
/// Where the DOS header keeps the offset of the PE signature.
const PE_POINTER: u64 = 0x3c;
/// The signature and the fields of the COFF header up to the time.
const PE_START: usize = 12;

#[link(wasm_import_module = "hiewbie")]
unsafe extern "C" {
    /// Copy up to `len` document bytes from `offset` to `to` and return the
    /// number of copied bytes.
    fn read(offset: i64, to: *mut u8, len: i32) -> i32;
}

static mut OUTPUT: [u8; MAX_OUTPUT] = [0; MAX_OUTPUT];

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
    // SAFETY: the host calls one export at a time, on one thread, and does
    // not touch guest memory during a call.
    let mut report = Writer {
        bytes: unsafe { &mut *addr_of_mut!(OUTPUT) },
        len: 0,
    };
    let Some((offset, seconds)) = link_time() else {
        report.text(b"V This file has no PE header\nM No PE header\n");
        return report.len as i32;
    };
    let mut date = [0; 19];
    write_date(u64::from(seconds), &mut date);
    report.text(b"G ");
    report.number(offset);
    report.text(b" 4 Linked ");
    report.text(&date);
    report.text(b" UTC\n");
    report.text(b"C - - file.set-modified=");
    report.number(u64::from(seconds));
    report.text(b"   Give the file this modification time\n");
    report.text(b"C - - link.open=https://learn.microsoft.com/windows/win32/debug/pe-format");
    report.text(b"   What the field means\nM Linked ");
    report.text(&date);
    report.text(b" UTC\n");
    report.len as i32
}

/// The offset and the value of `TimeDateStamp`.
fn link_time() -> Option<(u64, u32)> {
    let mut pointer = [0; 4];
    copy(PE_POINTER, &mut pointer)?;
    let start = u64::from(u32::from_le_bytes(pointer));
    let mut header = [0; PE_START];
    copy(start, &mut header)?;
    let (signature, fields) = header.split_at(8);
    let time = u32::from_le_bytes(fields.try_into().ok()?);
    signature.starts_with(b"PE\0\0").then_some((start + 8, time))
}

fn copy(offset: u64, to: &mut [u8]) -> Option<()> {
    let len = to.len() as i32;
    // SAFETY: the host writes up to `len` bytes to `to`.
    let copied = unsafe { read(offset as i64, to.as_mut_ptr(), len) };
    (copied == len).then_some(())
}

/// Write `YYYY-MM-DD hh:mm:ss` for the seconds since 1970, without leap
/// seconds, as the systems count them.
fn write_date(seconds: u64, out: &mut [u8; 19]) {
    let (mut days, rest) = (seconds / 86_400, seconds % 86_400);
    let leap = |year: u64| year % 4 == 0 && (year % 100 != 0 || year % 400 == 0);
    let mut year = 1970;
    while days >= 365 + u64::from(leap(year)) {
        days -= 365 + u64::from(leap(year));
        year += 1;
    }
    let mut month = 0;
    for length in [31, 28 + u64::from(leap(year)), 31, 30, 31, 30, 31, 31, 30, 31, 30, 31] {
        month += 1;
        if days < length {
            break;
        }
        days -= length;
    }
    out.copy_from_slice(b"0000-00-00 00:00:00");
    for (at, digits, mut value) in [
        (0, 4, year),
        (5, 2, month),
        (8, 2, days + 1),
        (11, 2, rest / 3600),
        (14, 2, rest / 60 % 60),
        (17, 2, rest % 60),
    ] {
        for digit in out[at..at + digits].iter_mut().rev() {
            *digit = b'0' + (value % 10) as u8;
            value /= 10;
        }
    }
}

/// Text that stops at the end of its buffer.
struct Writer<'a> {
    bytes: &'a mut [u8],
    len: usize,
}

impl Writer<'_> {
    fn text(&mut self, text: &[u8]) {
        for &byte in text {
            if let Some(slot) = self.bytes.get_mut(self.len) {
                *slot = byte;
                self.len += 1;
            }
        }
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
}

#[panic_handler]
fn panic(_: &core::panic::PanicInfo<'_>) -> ! {
    core::arch::wasm32::unreachable()
}
