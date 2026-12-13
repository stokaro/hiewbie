//! Example hiewbie plugin that calls another plugin, plugin ABI 1.
//!
//! Contributes the `extension.base64-text.inspect` command. It finds base64 in
//! the bytes from the cursor and shows the text it decodes to. The decoding
//! itself is the service `base64` version 1, which the `base64-decoder` example
//! provides. The manifest names the service with a `uses=` line, and the host
//! disables the command until that dependency is ready.
//!
//! Build with `examples/plugins/build.sh`; the script refreshes the module
//! and the SHA-256 in the manifest.

#![no_std]

use core::ptr::{addr_of, addr_of_mut};

const MAX_INPUT: usize = 64 * 1024;
const MAX_REPORT: usize = 16 * 1024;
const MAX_FINDINGS: u32 = 128;
/// A shorter run is more likely a word than base64.
const MIN_RUN: usize = 16;
/// Characters of the decoded text in a label.
const MAX_SHOWN: usize = 60;

static mut INPUT: [u8; MAX_INPUT] = [0; MAX_INPUT];
static mut DECODED: [u8; MAX_INPUT] = [0; MAX_INPUT];
static mut REPORT: [u8; MAX_REPORT] = [0; MAX_REPORT];

#[link(wasm_import_module = "hiewbie")]
unsafe extern "C" {
    /// Send a request to the service with this index among the `uses=` lines
    /// and return the length of its reply.
    fn call(service: i32, from: *const u8, len: i32) -> i32;
    /// Copy up to `len` bytes of the last reply to `to`.
    fn reply(to: *mut u8, len: i32) -> i32;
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
    // SAFETY: the host calls one export at a time, on one thread, and touches
    // guest memory during a call only for the two imports.
    let (input, decoded, buffer) = unsafe {
        (
            &*addr_of!(INPUT),
            &mut *addr_of_mut!(DECODED),
            &mut *addr_of_mut!(REPORT),
        )
    };
    let input = &input[..len];
    let mut report = Report { buffer, len: 0 };
    let (mut found, mut end) = (0, 0);
    while end < len && found < MAX_FINDINGS {
        let start = end;
        end += run(&input[start..]);
        if end == start {
            end += 1;
            continue;
        }
        // Padding ends whole groups of four. Without it the start counts.
        let extra = (end - start) % 4;
        let (from, to) = if input[end - 1] == b'=' {
            (start + extra, end)
        } else {
            (start, end - extra)
        };
        if to - from < MIN_RUN {
            continue;
        }
        let text = decode(&input[from..to], decoded);
        if text.iter().any(u8::is_ascii_graphic) && text.iter().all(|&byte| printable(byte)) {
            found += 1;
            report.put(b"F ");
            report.number(from as u32);
            report.put(b" ");
            report.number((to - from) as u32);
            report.put(b" ");
            for byte in text.iter().take(MAX_SHOWN) {
                // A label cannot start with a space or hold a line break.
                report.put(&[if *byte < b' ' { b'.' } else { *byte }]);
            }
            report.put(b"\n");
        }
    }
    report.put(if found == MAX_FINDINGS { b"M First " } else { b"M " });
    report.number(found);
    report.put(b" base64 texts\n");
    report.len as i32
}

/// The length of the base64 at the start of `bytes`, with its padding.
fn run(bytes: &[u8]) -> usize {
    let digits = bytes
        .iter()
        .take_while(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'+' | b'/'))
        .count();
    let padding = bytes[digits..]
        .iter()
        .take(2)
        .take_while(|&&byte| byte == b'=')
        .count();
    if digits == 0 { 0 } else { digits + padding }
}

fn decode<'a>(text: &[u8], to: &'a mut [u8]) -> &'a [u8] {
    // SAFETY: both calls get the pointer and length of a live buffer.
    let len = unsafe {
        call(0, text.as_ptr(), text.len() as i32);
        reply(to.as_mut_ptr(), to.len() as i32)
    };
    &to[..usize::try_from(len).unwrap_or(0).min(to.len())]
}

fn printable(byte: u8) -> bool {
    matches!(byte, b' '..=b'~' | b'\t' | b'\r' | b'\n')
}

struct Report<'a> {
    buffer: &'a mut [u8],
    len: usize,
}

impl Report<'_> {
    fn put(&mut self, bytes: &[u8]) {
        if let Some(slot) = self.buffer.get_mut(self.len..self.len + bytes.len()) {
            slot.copy_from_slice(bytes);
            self.len += bytes.len();
        }
    }

    fn number(&mut self, mut value: u32) {
        let mut digits = [0; 10];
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
}

#[panic_handler]
fn panic(_: &core::panic::PanicInfo<'_>) -> ! {
    core::arch::wasm32::unreachable()
}
