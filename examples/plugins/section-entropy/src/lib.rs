//! Example hiewbie plugin that uses the sections of an executable, plugin ABI 1.
//!
//! Shows each section with its address, its size in the file and its entropy.
//! A section with more than 7.5 bits per byte is probably packed or encrypted
//! and becomes a finding. Enter on a row goes to the section.
//!
//! The module does not parse the headers. The manifest declares `reads=image`,
//! and `hiewbie.image` returns lines such as
//!
//! ```text
//! name program.exe
//! region 1024 512 4198400 512 r-x .text
//! section 1024 512 4198400 500 .text
//! ```
//!
//! The numbers are the offset and length in the file, the address, and the size
//! in memory. A file without a section table still has the ranges that the loader
//! maps. A module must skip lines it does not know.
//!
//! Its version 3 manifest contributes an ordinary command. If the editor has
//! not recognized an executable image, the report explains that there are no
//! sections to measure.
//!
//! Build with `examples/plugins/build.sh`; the script refreshes the module
//! and the SHA-256 in the manifest.

#![no_std]

use core::ptr::{addr_of, addr_of_mut};

#[link(wasm_import_module = "hiewbie")]
unsafe extern "C" {
    /// Copy the text about the file from `from` on to `to`, and return the
    /// length of the whole text.
    fn image(from: i32, to: *mut u8, len: i32) -> i32;
    /// Copy document bytes to `to` and return how many, at most 64 KiB.
    fn read(offset: i64, to: *mut u8, len: i32) -> i32;
    /// Tell the user how far the analysis is, in at most 40 characters.
    fn progress(from: *const u8, len: i32);
    /// Show a report of what is done so far.
    fn show(from: *const u8, len: i32);
}

const CHUNK: usize = 64 * 1024;
/// Room for thousands of sections. A longer text is cut.
const MAX_IMAGE: usize = 256 * 1024;
const MAX_OUTPUT: usize = 16 * 1024;
/// A report with more rows could get too long.
const MAX_ROWS: usize = 128;
const NAME: usize = 20;
/// Sections with more hundredths of a bit than this count as packed.
const PACKED: u64 = 750;

static mut IMAGE: [u8; MAX_IMAGE] = [0; MAX_IMAGE];
static mut BYTES: [u8; CHUNK] = [0; CHUNK];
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
    // SAFETY: the host calls one export at a time, on one thread, and touches
    // guest memory during a call only for the imports below.
    let (text, bytes, output) = unsafe {
        (
            &mut *addr_of_mut!(IMAGE),
            &mut *addr_of_mut!(BYTES),
            &mut *addr_of_mut!(OUTPUT),
        )
    };
    // SAFETY: the pointer and length describe `IMAGE`.
    let len = unsafe { image(0, text.as_mut_ptr(), MAX_IMAGE as i32) };
    let text = &text[..(len.max(0) as usize).min(MAX_IMAGE)];
    let mut report = Text { buffer: output, len: 0 };
    let word = [b"section " as &[u8], b"region "]
        .into_iter()
        .find(|word| parts(text, word).next().is_some());
    let Some(word) = word else {
        report.put(b"M The editor knows no sections of this file\n");
        return report.len as i32;
    };
    let (mut packed, mut count) = (0, 0);
    for part in parts(text, word) {
        count += 1;
        if count > MAX_ROWS {
            continue;
        }
        say(part.name);
        let mut counts = [0; 256];
        let mut done = 0;
        while done < part.len {
            let size = (part.len - done).min(CHUNK as u64) as i32;
            // SAFETY: `size` is at most the length of `BYTES`.
            let read = unsafe { read((part.offset + done) as i64, bytes.as_mut_ptr(), size) };
            if read <= 0 {
                break;
            }
            for &byte in &bytes[..(read as usize).min(CHUNK)] {
                counts[usize::from(byte)] += 1;
            }
            done += read as u64;
        }
        let entropy = entropy(&counts, done);
        packed += u64::from(entropy > PACKED);
        report.row(&part, entropy);
        // SAFETY: the pointer and length describe the written part of `OUTPUT`.
        unsafe { show(report.buffer.as_ptr(), report.len as i32) };
    }
    report.put(b"M ");
    report.number(packed);
    report.put(b" of ");
    report.number(count.min(MAX_ROWS) as u64);
    report.put(if word == b"section " {
        b" sections have more than 7.50 bits per byte"
    } else {
        b" mapped parts have more than 7.50 bits per byte" as &[u8]
    });
    let file = text
        .split(|&byte| byte == b'\n')
        .find_map(|line| line.strip_prefix(b"name "));
    if let Some(file) = file {
        report.put(b" in ");
        report.put(cut(file, 2 * NAME).0.trim_ascii_end());
    }
    if count > MAX_ROWS {
        report.put(b"; ");
        report.number((count - MAX_ROWS) as u64);
        report.put(b" not shown");
    }
    report.put(b"\n");
    report.len as i32
}

struct Part<'a> {
    offset: u64,
    len: u64,
    /// None for a section that has no address, such as debug information.
    address: Option<u64>,
    name: &'a [u8],
}

/// The parts in lines that start with `word`.
fn parts<'a>(text: &'a [u8], word: &'a [u8]) -> impl Iterator<Item = Part<'a>> {
    text.split(|&byte| byte == b'\n').filter_map(move |line| {
        let is_region = word == b"region ";
        // A region also says whether it can be read, written and executed. The
        // name is the last field and may have spaces.
        let mut fields = line
            .strip_prefix(word)?
            .splitn(if is_region { 6 } else { 5 }, |&byte| byte == b' ');
        let offset = number(fields.next()?)?;
        let len = number(fields.next()?)?;
        let address = number(fields.next()?);
        Some(Part {
            offset,
            len,
            address,
            name: fields.last()?,
        })
    })
}

fn number(field: &[u8]) -> Option<u64> {
    if field.is_empty() {
        return None;
    }
    field.iter().try_fold(0_u64, |value, byte| {
        let digit = byte.wrapping_sub(b'0');
        if digit > 9 {
            return None;
        }
        value.checked_mul(10)?.checked_add(digit.into())
    })
}

/// At most `limit` characters of a UTF-8 text, and how many there are.
fn cut(text: &[u8], limit: usize) -> (&[u8], usize) {
    let mut count = 0;
    for (index, byte) in text.iter().enumerate() {
        if byte & 0xc0 != 0x80 {
            if count == limit {
                return (&text[..index], count);
            }
            count += 1;
        }
    }
    (text, count)
}

fn say(name: &[u8]) {
    let (name, _) = cut(name, NAME);
    // SAFETY: the pointer and length describe `name`.
    unsafe { progress(name.as_ptr(), name.len() as i32) };
}

/// Hundredths of a bit per byte: log2(n) minus the mean of log2(count).
fn entropy(counts: &[u64; 256], total: u64) -> u64 {
    if total == 0 {
        return 0;
    }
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
    /// The name, the address, the size in the file and the entropy.
    fn row(&mut self, part: &Part<'_>, entropy: u64) {
        let packed = entropy > PACKED;
        if part.len == 0 {
            // It only exists in memory, so there is no place to go to.
            self.put(b"V ");
        } else {
            self.put(b"G ");
            self.number(part.offset);
            self.put(b" ");
            self.number(part.len);
            self.put(b" ");
        }
        let (name, width) = cut(part.name, NAME);
        self.put(name);
        self.spaces(NAME + 1 - width);
        match part.address {
            Some(address) => self.hex(address, 16),
            None => self.spaces(16),
        }
        self.put(b" ");
        self.hex(part.len, 8);
        if part.len == 0 {
            self.put(b"\n");
            return;
        }
        self.put(b"  ");
        self.decimal(entropy);
        self.put(b"\nS ");
        // The size can have more than 8 digits.
        let digits = (u64::from((part.len | 1).ilog2()) / 4 + 1).max(8);
        self.number(NAME as u64 + 1 + 16 + 1 + digits + 2);
        self.put(if packed { b" 4 warning\n" } else { b" 4 good\n" });
        if packed {
            self.put(b"F ");
            self.number(part.offset);
            self.put(b" ");
            self.number(part.len);
            self.put(b" ");
            self.put(name);
            self.put(b" has ");
            self.decimal(entropy);
            self.put(b" bits per byte\n");
        }
    }

    fn put(&mut self, bytes: &[u8]) {
        if let Some(slot) = self.buffer.get_mut(self.len..self.len + bytes.len()) {
            slot.copy_from_slice(bytes);
            self.len += bytes.len();
        }
    }

    fn spaces(&mut self, count: usize) {
        for _ in 0..count {
            self.put(b" ");
        }
    }

    fn hex(&mut self, value: u64, digits: u32) {
        let digits = digits.max((value | 1).ilog2() / 4 + 1);
        for shift in (0..digits).rev() {
            let digit = (value >> (4 * shift) & 15) as usize;
            self.put(&b"0123456789ABCDEF"[digit..=digit]);
        }
    }

    /// Hundredths with a decimal point.
    fn decimal(&mut self, value: u64) {
        self.number(value / 100);
        self.put(b".");
        self.number(value / 10 % 10);
        self.number(value % 10);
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
