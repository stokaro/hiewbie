//! Example hiewbie plugin that reads a file the user chose, plugin ABI 1.
//!
//! Finds the byte patterns of a text file in the bytes from the cursor. Each
//! line of that file has a name, a colon and hexadecimal bytes, where `??`
//! stands for any byte:
//!
//! ```text
//! # function starts
//! frame x86: 55 8B EC
//! frame x64: 55 48 89 E5
//! call and pop: E8 ?? ?? ?? ?? 59
//! ```
//!
//! The manifest declares the argument with the kind `file`. The host asks for
//! the path and gives the module the content.
//!
//! Build with `examples/plugins/build.sh`; the script refreshes the module
//! and the SHA-256 in the manifest.

#![no_std]

use core::ptr::{addr_of, addr_of_mut};

const MAX_INPUT: usize = 64 * 1024;
const MAX_FILE: usize = 1024 * 1024;
const MAX_REPORT: usize = 16 * 1024;
const MAX_FINDINGS: u32 = 200;
/// Bytes in one pattern. A longer line is skipped and counted.
const MAX_PATTERN: usize = 32;

static mut INPUT: [u8; MAX_INPUT] = [0; MAX_INPUT];
static mut FILE: [u8; MAX_FILE] = [0; MAX_FILE];
static mut REPORT: [u8; MAX_REPORT] = [0; MAX_REPORT];

#[link(wasm_import_module = "hiewbie")]
unsafe extern "C" {
    /// Copy up to `len` bytes of an argument to `to` and return its length.
    fn argument(index: i32, to: *mut u8, len: i32) -> i32;
}

#[unsafe(no_mangle)]
pub extern "C" fn hiewbie_abi() -> i32 {
    1
}

#[unsafe(no_mangle)]
pub extern "C" fn hiewbie_input(len: i32) -> *mut u8 {
    if len < 0 || len as usize > MAX_INPUT {
        return core::ptr::null_mut();
    }
    addr_of_mut!(INPUT).cast()
}

#[unsafe(no_mangle)]
pub extern "C" fn hiewbie_output() -> *const u8 {
    addr_of!(REPORT).cast()
}

/// A byte to match, or `None` for any.
type Pattern = [Option<u8>; MAX_PATTERN];

#[unsafe(no_mangle)]
pub extern "C" fn hiewbie_analyze(len: i32) -> i32 {
    // SAFETY: the host calls one export at a time, on one thread, and writes
    // guest memory only during these calls, inside the buffers they name.
    let (input, file, report) = unsafe {
        let input = &*addr_of!(INPUT);
        let file = &mut *addr_of_mut!(FILE);
        let length = argument(0, file.as_mut_ptr(), MAX_FILE as i32);
        let length = usize::try_from(length).unwrap_or(0).min(MAX_FILE);
        (
            &input[..(len as usize).min(MAX_INPUT)],
            &file[..length],
            &mut *addr_of_mut!(REPORT),
        )
    };
    let mut report = Writer {
        buffer: report,
        len: 0,
    };
    let (mut patterns, mut skipped, mut findings) = (0, 0, 0);
    for line in file.split(|&byte| byte == b'\n') {
        let line = line.trim_ascii();
        if line.is_empty() || line[0] == b'#' {
            continue;
        }
        let Some((name, pattern, length)) = parse(line) else {
            skipped += 1;
            continue;
        };
        patterns += 1;
        let pattern = &pattern[..length];
        for (offset, window) in input.windows(length).enumerate() {
            let found = pattern
                .iter()
                .zip(window)
                .all(|(wanted, byte)| wanted.is_none_or(|wanted| wanted == *byte));
            if found && findings < MAX_FINDINGS {
                findings += 1;
                report.put(b"F ");
                report.number(offset as u32);
                report.put(b" ");
                report.number(length as u32);
                report.put(b" ");
                report.put(name);
                report.put(b"\n");
            }
        }
    }
    report.put(if findings == MAX_FINDINGS { b"M First " } else { b"M " });
    report.number(findings);
    report.put(b" matches of ");
    report.number(patterns);
    report.put(b" patterns");
    if skipped > 0 {
        report.put(b"; ");
        report.number(skipped);
        report.put(b" lines not understood");
    }
    report.put(b"\n");
    report.len as i32
}

/// Read `name: 55 8B ??`. The name becomes a label, so it must be printable
/// ASCII and short enough.
fn parse(line: &[u8]) -> Option<(&[u8], Pattern, usize)> {
    let colon = line.iter().position(|&byte| byte == b':')?;
    let (name, bytes) = (line[..colon].trim_ascii(), &line[colon + 1..]);
    if name.is_empty() || name.len() > 48 || !name.iter().all(|byte| (b' '..=b'~').contains(byte)) {
        return None;
    }
    let mut pattern = [None; MAX_PATTERN];
    let mut length = 0;
    for token in bytes.split(u8::is_ascii_whitespace) {
        if token.is_empty() {
            continue;
        }
        *pattern.get_mut(length)? = match token {
            b"??" => None,
            [high, low] => Some(digit(*high)? << 4 | digit(*low)?),
            _ => return None,
        };
        length += 1;
    }
    // A pattern of wildcards alone would match everywhere.
    pattern[..length]
        .iter()
        .any(Option::is_some)
        .then_some((name, pattern, length))
}

fn digit(byte: u8) -> Option<u8> {
    char::from(byte).to_digit(16).map(|digit| digit as u8)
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
