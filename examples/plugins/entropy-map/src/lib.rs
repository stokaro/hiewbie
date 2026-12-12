//! Example hiewbie plugin that draws a resident entropy map, plugin ABI 2.
//!
//! Splits the file into as many equal parts as fit in the view and shows the
//! entropy of each one. Text has about 4 to 5 bits per byte, machine code 5 to
//! 6.5, and compressed or encrypted data almost 8, so a packed section or an
//! embedded archive stands out. Enter on a row goes to its part. ABI 2 size
//! and revision updates redraw the map without closing the editor.
//!
//! A large file takes longer than the usual limits allow. The manifest
//! declares `run=long`, and the module says with `hiewbie.progress` how far
//! it is. With `hiewbie.show` each part appears as soon as it is done.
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
    /// Tell the user how far the analysis is, in at most 40 characters.
    fn progress(from: *const u8, len: i32);
    /// Show a report of what is done so far.
    fn show(from: *const u8, len: i32);
    /// Read one ABI 2 context field.
    fn context(kind: i32) -> i64;
    /// Copy the invocation identity, or only report its UTF-8 length.
    fn invocation(to: *mut u8, len: i32) -> i32;
}

const CHUNK: usize = 64 * 1024;
const MAX_OUTPUT: usize = 16 * 1024;
const MAX_PARTS: u64 = 128;
/// A smaller part has too few bytes for its entropy to mean anything.
const MIN_PART: u64 = 256;
/// Characters of a bar for 8 bits per byte.
const BAR: u64 = 32;
/// Parts with more hundredths of a bit than this count as packed.
const PACKED: u64 = 750;
const CONTEXT_VIEW_ROWS: i32 = 8;

static mut BYTES: [u8; CHUNK] = [0; CHUNK];
static mut OUTPUT: [u8; MAX_OUTPUT] = [0; MAX_OUTPUT];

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
    draw(true)
}

/// Replace the resident view after the document or its geometry changes.
#[unsafe(no_mangle)]
pub extern "C" fn hiewbie_update(_events: i32) -> i32 {
    draw(false)
}

fn draw(show_early: bool) -> i32 {
    // SAFETY: the host calls one export at a time, on one thread, and touches
    // guest memory during a call only for the imports below.
    let (bytes, output) = unsafe { (&mut *addr_of_mut!(BYTES), &mut *addr_of_mut!(OUTPUT)) };
    // SAFETY: the function takes no pointers.
    let len = unsafe { document_len() } as u64;
    let mut report = Text { buffer: output, len: 0 };
    // F11 keeps the original 128-part report. An integrated invocation names
    // the resident view and adapts it to the host-owned region.
    // SAFETY: both imports are read-only and a zero-sized copy needs no buffer.
    let rows = unsafe {
        if invocation(core::ptr::null_mut(), 0) > 0 {
            context(CONTEXT_VIEW_ROWS).clamp(1, MAX_PARTS as i64) as u64
        } else {
            MAX_PARTS
        }
    };
    let part = len.div_ceil(rows).next_multiple_of(MIN_PART);
    let (mut start, mut packed, mut parts) = (0, 0, 0);
    let mut said = 0;
    say(0, len);
    while start < len {
        let end = len.min(start + part);
        let mut counts = [0; 256];
        let mut offset = start;
        while offset < end {
            let size = (end - offset).min(CHUNK as u64) as i32;
            // SAFETY: `size` is at most the length of `BYTES`.
            let count = unsafe { read(offset as i64, bytes.as_mut_ptr(), size) };
            if count <= 0 {
                return 0;
            }
            for &byte in &bytes[..(count as usize).min(CHUNK)] {
                counts[usize::from(byte)] += 1;
            }
            offset += count as u64;
            if offset >> 20 > said {
                said = offset >> 20;
                say(said, len);
            }
        }
        let entropy = entropy(&counts, end - start);
        packed += u64::from(entropy > PACKED);
        parts += 1;
        report.row(start, end - start, entropy);
        if show_early {
            // SAFETY: the pointer and length describe the written part of
            // `OUTPUT`. Early reports belong only to the initial long run;
            // resident updates replace the prior map atomically when done.
            unsafe { show(report.buffer.as_ptr(), report.len as i32) };
        }
        start = end;
    }
    report.put(b"M ");
    report.number(packed);
    report.put(b" of ");
    report.number(parts);
    report.put(b" parts have more than 7.50 bits per byte\n");
    report.len as i32
}

fn say(done: u64, len: u64) {
    let mut buffer = [0; 40];
    let mut text = Text {
        buffer: &mut buffer,
        len: 0,
    };
    text.number(done);
    text.put(b" of ");
    text.number(len.div_ceil(1 << 20));
    text.put(b" MiB");
    // SAFETY: the pointer and length describe `buffer`.
    unsafe { progress(text.buffer.as_ptr(), text.len as i32) };
}

/// Hundredths of a bit per byte: log2(n) minus the mean of log2(count).
fn entropy(counts: &[u64; 256], total: u64) -> u64 {
    let weighted: u128 = counts
        .iter()
        .filter(|&&count| count > 0)
        .map(|&count| u128::from(count) * u128::from(log2(count)))
        .sum();
    let mean = (weighted / u128::from(total)) as u64;
    (log2(total).saturating_sub(mean) * 100 + (1 << 15)) >> 16
}

/// The binary logarithm with 16 fractional bits.
fn log2(value: u64) -> u64 {
    let whole = value.ilog2();
    // The value between 1 and 2 with 31 fractional bits.
    let mut rest = if whole > 31 {
        value >> (whole - 31)
    } else {
        value << (31 - whole)
    };
    let mut result = u64::from(whole);
    for _ in 0..16 {
        rest = (rest * rest) >> 31;
        let bit = rest >> 32;
        rest >>= bit;
        result = result << 1 | bit;
    }
    result
}

struct Text<'a> {
    buffer: &'a mut [u8],
    len: usize,
}

impl Text<'_> {
    /// A view row that goes to its part of the file.
    fn row(&mut self, start: u64, len: u64, entropy: u64) {
        self.put(b"G ");
        self.number(start);
        self.put(b" ");
        self.number(len);
        self.put(b" ");
        let digits = if start >> 32 == 0 { 8 } else { 16 };
        for shift in (0..digits).rev() {
            let digit = (start >> (4 * shift) & 15) as usize;
            self.put(&b"0123456789ABCDEF"[digit..=digit]);
        }
        self.put(b" ");
        let filled = (entropy * BAR + 400) / 800;
        for column in 0..BAR {
            self.put(if column < filled { b"#" } else { b"." });
        }
        self.put(b" ");
        self.number(entropy / 100);
        self.put(b".");
        self.number(entropy / 10 % 10);
        self.number(entropy % 10);
        self.put(b"\n");
        if filled > 0 {
            self.style(digits + 1, filled, if entropy > PACKED { b"warning" } else { b"good" });
        }
        if filled < BAR {
            self.style(digits + 1 + filled, BAR - filled, b"dim");
        }
    }

    /// Give a part of the last row a style. The host chooses the color.
    fn style(&mut self, column: u64, len: u64, name: &[u8]) {
        self.put(b"S ");
        self.number(column);
        self.put(b" ");
        self.number(len);
        self.put(b" ");
        self.put(name);
        self.put(b"\n");
    }

    fn put(&mut self, bytes: &[u8]) {
        if let Some(slot) = self.buffer.get_mut(self.len..self.len + bytes.len()) {
            slot.copy_from_slice(bytes);
            self.len += bytes.len();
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
        self.put(&digits[first..]);
    }
}

#[panic_handler]
fn panic(_: &core::panic::PanicInfo<'_>) -> ! {
    core::arch::wasm32::unreachable()
}
