//! Example hiewbie resize plugin, plugin ABI 1.
//!
//! Replaces a marked block of hexadecimal text with the bytes it spells, so
//! the file gets shorter. The manifest declares `capability=resize`, which lets
//! the module call `hiewbie.replace`. The host shows the change, and nothing
//! happens before the user accepts it. Its version 3 manifest contributes the
//! selection-aware command that starts this review.
//!
//! Build with `examples/plugins/build.sh`; the script refreshes the module
//! and the SHA-256 in the manifest.

#![no_std]

use core::ptr::{addr_of, addr_of_mut};

const MAX_INPUT: usize = 64 * 1024;
const MAX_REPORT: usize = 128;

static mut INPUT: [u8; MAX_INPUT] = [0; MAX_INPUT];
static mut REPORT: [u8; MAX_REPORT] = [0; MAX_REPORT];

#[link(wasm_import_module = "hiewbie")]
unsafe extern "C" {
    /// Propose `len` bytes at `from` in place of `removed` input bytes at
    /// `offset`.
    fn replace(offset: i64, removed: i64, from: *const u8, len: i32);
}

#[unsafe(no_mangle)]
pub extern "C" fn hiewbie_abi() -> i32 {
    1
}

#[unsafe(no_mangle)]
pub extern "C" fn hiewbie_input(_len: i32) -> *mut u8 {
    addr_of_mut!(INPUT).cast()
}

#[unsafe(no_mangle)]
pub extern "C" fn hiewbie_output() -> *const u8 {
    addr_of!(REPORT).cast()
}

#[unsafe(no_mangle)]
pub extern "C" fn hiewbie_analyze(len: i32) -> i32 {
    let len = usize::try_from(len).unwrap_or(0).min(MAX_INPUT);
    // SAFETY: the host calls one export at a time, on one thread, and does
    // not touch guest memory during a call.
    let (input, report) = unsafe { (&mut *addr_of_mut!(INPUT), &mut *addr_of_mut!(REPORT)) };
    let input = &mut input[..len];
    let mut report = Report {
        output: report,
        len: 0,
    };
    match decode(input) {
        Ok(bytes) => {
            // SAFETY: `decode` wrote that many bytes at the start of `input`.
            unsafe { replace(0, len as i64, input.as_ptr(), bytes as i32) };
            report.text(b"M ");
            report.number(len);
            report.text(b" characters spell ");
            report.number(bytes);
            report.text(b" bytes\n");
        }
        Err(Problem::Character(offset)) => {
            report.text(b"F ");
            report.number(offset);
            report.text(b" 1 not a hexadecimal digit\nM The block is not hexadecimal text\n");
        }
        Err(Problem::Odd) => report.text(b"M The last byte has only one digit\n"),
        Err(Problem::Empty) => report.text(b"M The block has no digits\n"),
    }
    report.len as i32
}

enum Problem {
    Character(usize),
    Odd,
    Empty,
}

/// Write the bytes over the text they come from, which is always longer.
fn decode(text: &mut [u8]) -> Result<usize, Problem> {
    let mut bytes = 0;
    let mut high = None;
    for index in 0..text.len() {
        let digit = match text[index] {
            byte @ b'0'..=b'9' => byte - b'0',
            byte @ (b'a'..=b'f' | b'A'..=b'F') => (byte | 0x20) - b'a' + 10,
            b' ' | b'\t' | b'\r' | b'\n' => continue,
            _ => return Err(Problem::Character(index)),
        };
        match high.take() {
            None => high = Some(digit),
            Some(high) => {
                text[bytes] = high << 4 | digit;
                bytes += 1;
            }
        }
    }
    match (high, bytes) {
        (Some(_), _) => Err(Problem::Odd),
        (None, 0) => Err(Problem::Empty),
        (None, _) => Ok(bytes),
    }
}

struct Report<'a> {
    output: &'a mut [u8],
    len: usize,
}

impl Report<'_> {
    fn text(&mut self, text: &[u8]) {
        if let Some(slot) = self.output.get_mut(self.len..self.len + text.len()) {
            slot.copy_from_slice(text);
            self.len += text.len();
        }
    }

    fn number(&mut self, mut value: usize) {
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
