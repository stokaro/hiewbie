//! Example hiewbie plugin that colors fields, plugin ABI 1.
//!
//! Lists the chunks of a PNG image and checks their CRC. The length, the type
//! and the CRC of each chunk are findings with a color: a `K` record gives the
//! finding before it one of the four colors of the editor. F3 shows them in
//! the views. The manifest has a `format=` line, so F8 opens the list, and
//! `run=long`, because the CRC of a large image takes a while.
//! The version 3 manifest also contributes an ordinary command for explicit
//! use when format recognition is not the desired route.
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
    /// Show a short text while the analysis runs.
    fn progress(from: *const u8, len: i32);
}

const SIGNATURE: &[u8; 8] = b"\x89PNG\r\n\x1a\n";
const MAX_OUTPUT: usize = 256 * 1024;
/// Three findings for each chunk: a report holds 4,096.
const MAX_CHUNKS: u64 = 1000;
/// The records of one chunk and the message at the end, at most.
const CHUNK_TEXT: usize = 256;
const MESSAGE: usize = 128;
/// The data whose CRC one run computes.
const MAX_CHECKED: u64 = 256 * 1024 * 1024;
const BUFFER: usize = 64 * 1024;
/// The length, the type and the CRC around the data.
const FRAME: u64 = 12;

static mut OUTPUT: [u8; MAX_OUTPUT] = [0; MAX_OUTPUT];
static mut DATA: [u8; BUFFER] = [0; BUFFER];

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
    // SAFETY: the host calls one export at a time, on one thread, and writes
    // guest memory only where a `read` call asks it to.
    let (output, data, end) = unsafe {
        (
            &mut *addr_of_mut!(OUTPUT),
            &mut *addr_of_mut!(DATA),
            document_len() as u64,
        )
    };
    let mut report = Text { buffer: output, len: 0 };
    let mut start = [0; 8];
    if !fill(0, &mut start) || start != *SIGNATURE {
        report.put(b"M not a PNG image\n");
        return report.len as i32;
    }
    let table = crc_table();
    let mut offset = SIGNATURE.len() as u64;
    let (mut chunks, mut wrong, mut unchecked) = (0, 0, 0);
    let mut budget = MAX_CHECKED;
    let rest = loop {
        let mut head = [0; 8];
        if offset == end {
            break "; no IEND at the end";
        }
        if !fill(offset, &mut head) {
            break "; the last chunk is cut off";
        }
        let len = u64::from(number(&head[..4]));
        let kind = &head[4..];
        let mut stored = [0; 4];
        if !kind.iter().all(u8::is_ascii_alphabetic) {
            break "; then bytes that are not a chunk";
        }
        if !fill(offset + 8 + len, &mut stored) {
            break "; the last chunk is cut off";
        }
        if chunks == MAX_CHUNKS || report.len + CHUNK_TEXT + MESSAGE > MAX_OUTPUT {
            break " and more";
        }
        show(chunks + 1);
        let matches = (len <= budget).then(|| {
            budget -= len;
            let crc = crc(&table, crc_of(&table, !0, kind), offset + 8, len, data);
            !crc == number(&stored)
        });
        report.chunk(offset, len, kind, matches);
        chunks += 1;
        wrong += u64::from(matches == Some(false));
        unchecked += u64::from(matches.is_none());
        offset += FRAME + len;
        if kind == b"IEND" {
            break if offset == end { "" } else { "; more bytes after IEND" };
        }
    };
    report.put(b"M ");
    report.decimal(chunks, 0);
    report.put(if chunks == 1 { b" chunk" } else { b" chunks" as &[u8] });
    report.put(rest.as_bytes());
    for (count, text) in [(wrong, " wrong CRC"), (unchecked, " CRC not checked")] {
        if count > 0 {
            report.put(b"; ");
            report.decimal(count, 0);
            report.put(text.as_bytes());
        }
    }
    report.put(b"\n");
    report.len as i32
}

/// Say which chunk the module is at.
fn show(chunk: u64) {
    let mut buffer = [0; 32];
    let mut text = Text { buffer: &mut buffer, len: 0 };
    text.put(b"chunk ");
    text.decimal(chunk, 0);
    // SAFETY: the pointer and the length describe `buffer`, which the host
    // copies before the call returns.
    unsafe { progress(text.buffer.as_ptr(), text.len as i32) };
}

/// Fill `to` from the document. False if it ends before.
fn fill(offset: u64, to: &mut [u8]) -> bool {
    let Ok(offset) = i64::try_from(offset) else {
        return false;
    };
    // SAFETY: the pointer and the length describe `to`.
    let count = unsafe { read(offset, to.as_mut_ptr(), to.len() as i32) };
    count == to.len() as i32
}

/// The CRC of `len` bytes of the document after the ones in `crc`.
fn crc(table: &[u32; 256], mut crc: u32, mut offset: u64, mut len: u64, data: &mut [u8]) -> u32 {
    while len > 0 {
        let part = &mut data[..len.min(BUFFER as u64) as usize];
        if !fill(offset, part) {
            break;
        }
        crc = crc_of(table, crc, part);
        offset += part.len() as u64;
        len -= part.len() as u64;
    }
    crc
}

fn crc_of(table: &[u32; 256], crc: u32, bytes: &[u8]) -> u32 {
    bytes.iter().fold(crc, |crc, &byte| {
        crc >> 8 ^ table[usize::from(crc as u8 ^ byte)]
    })
}

fn crc_table() -> [u32; 256] {
    core::array::from_fn(|index| {
        (0..8).fold(index as u32, |value, _| {
            value >> 1 ^ (0xedb8_8320 & (value & 1).wrapping_neg())
        })
    })
}

/// Four bytes, most significant first.
fn number(bytes: &[u8]) -> u32 {
    bytes.iter().fold(0, |value, &byte| value << 8 | u32::from(byte))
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

    /// A row for the chunk, and its fields as findings.
    fn chunk(&mut self, offset: u64, len: u64, kind: &[u8], matches: Option<bool>) {
        self.put(b"G ");
        self.decimal(offset, 0);
        self.put(b" ");
        self.decimal(FRAME + len, 0);
        self.put(b" ");
        self.put(kind);
        self.decimal(len, 11);
        self.put(match matches {
            Some(true) => b"\n" as &[u8],
            Some(false) => b"  wrong CRC\nS 17 9 error\n",
            None => b"  CRC not checked\nS 17 15 dim\n",
        });
        self.field(offset, b"length\nK yellow\n");
        self.field(offset + 4, kind);
        self.put(b"\nK cyan\n");
        self.field(
            offset + 8 + len,
            match matches {
                Some(true) => b"CRC\nK green\n" as &[u8],
                Some(false) => b"wrong CRC\nK magenta\n",
                None => b"CRC, not checked\n",
            },
        );
    }

    /// The start of a finding over four bytes.
    fn field(&mut self, offset: u64, label: &[u8]) {
        self.put(b"F ");
        self.decimal(offset, 0);
        self.put(b" 4 ");
        self.put(label);
    }
}

#[panic_handler]
fn panic(_: &core::panic::PanicInfo<'_>) -> ! {
    core::arch::wasm32::unreachable()
}
