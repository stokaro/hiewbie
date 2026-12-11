//! Example hiewbie analysis plugin with arguments, plugin ABI 1.
//!
//! Reports every little-endian 32-bit value between two numbers, for example
//! the addresses that point into one section. The manifest declares the two
//! numbers with `argument=` lines. The host asks the user for them, checks
//! them and hands over eight bytes for each through `hiewbie.argument`.
//!
//! Build with `examples/plugins/build.sh`; the script refreshes the module
//! and the SHA-256 in the manifest.

#![no_std]

use core::ptr::{addr_of, addr_of_mut};

const MAX_INPUT: usize = 64 * 1024;
const MAX_REPORT: usize = 16 * 1024;
/// The most findings a report may hold.
const MAX_FINDINGS: usize = 256;

static mut INPUT: [u8; MAX_INPUT] = [0; MAX_INPUT];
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
    let (input, report) = unsafe { (&*addr_of!(INPUT), &mut *addr_of_mut!(REPORT)) };
    let (low, high) = (number(0), number(1));
    let mut report = Writer {
        buffer: report,
        len: 0,
    };
    let mut found = 0;
    for (offset, value) in input[..len].windows(4).enumerate() {
        let value = u32::from_le_bytes([value[0], value[1], value[2], value[3]]);
        if !(low..=high).contains(&u64::from(value)) {
            continue;
        }
        found += 1;
        if found <= MAX_FINDINGS {
            report.put(b"F ");
            report.decimal(offset);
            report.put(b" 4 dword ");
            report.hex(value);
            report.put(b"\n");
        }
    }
    report.put(b"M ");
    if low > high {
        report.put(b"The lowest value is above the highest");
    } else {
        report.decimal(found);
        report.put(b" dwords in the range");
        if found > MAX_FINDINGS {
            report.put(b"; the list has the first 256");
        }
    }
    report.put(b"\n");
    report.len as i32
}

/// A `number` argument: eight bytes, least significant first.
fn number(index: i32) -> u64 {
    let mut bytes = [0; 8];
    // SAFETY: the host writes at most the given length.
    unsafe { argument(index, bytes.as_mut_ptr(), bytes.len() as i32) };
    u64::from_le_bytes(bytes)
}

struct Writer<'a> {
    buffer: &'a mut [u8],
    len: usize,
}

impl Writer<'_> {
    fn put(&mut self, text: &[u8]) {
        if let Some(slot) = self.buffer.get_mut(self.len..self.len + text.len()) {
            slot.copy_from_slice(text);
            self.len += text.len();
        }
    }

    fn decimal(&mut self, mut value: usize) {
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

    fn hex(&mut self, value: u32) {
        let mut digits = [0; 8];
        for (index, digit) in digits.iter_mut().enumerate() {
            let nibble = (value >> (28 - 4 * index)) & 15;
            *digit = b"0123456789ABCDEF"[nibble as usize];
        }
        self.put(&digits);
    }
}

#[panic_handler]
fn panic(_: &core::panic::PanicInfo<'_>) -> ! {
    core::arch::wasm32::unreachable()
}
