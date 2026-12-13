//! Example hiewbie plugin that shows, marks and corrects a field, plugin ABI 1.
//!
//! Computes the checksum of a PE file and compares it with the `CheckSum`
//! field. A view row goes to the field, a finding marks it, and with the
//! action **Correct** the module proposes four other bytes. The manifest
//! declares `capability=resize`, because a module that reads the document
//! itself names the range that it changes, also when the length stays.
//! Its version 3 manifest contributes the command that opens the Show/Correct
//! form through the ordinary command index.
//!
//! Build with `examples/plugins/build.sh`; the script refreshes the module
//! and the SHA-256 in the manifest.

#![no_std]

use core::ptr::{addr_of, addr_of_mut};

const MAX_OUTPUT: usize = 1024;
/// Where the DOS header keeps the offset of the PE signature.
const PE_POINTER: u64 = 0x3c;
/// The signature, the COFF header, and the optional header up to `CheckSum`.
const PE_START: usize = 4 + 20 + 64;
/// One `read` returns at most this many bytes. It is even, so that each part
/// starts with a whole word.
const PART: usize = 64 * 1024;
const MIB: u64 = 1024 * 1024;

#[link(wasm_import_module = "hiewbie")]
unsafe extern "C" {
    fn document_len() -> i64;
    /// Copy up to `len` document bytes from `offset` to `to` and return the
    /// number of copied bytes.
    fn read(offset: i64, to: *mut u8, len: i32) -> i32;
    /// Copy up to `len` bytes of an argument to `to`, and return its length.
    fn argument(index: i32, to: *mut u8, len: i32) -> i32;
    /// Propose `len` bytes at `from` in place of `removed` bytes at `offset`.
    fn replace(offset: i64, removed: i64, from: *const u8, len: i32);
    /// Show a short text while the analysis runs.
    fn progress(from: *const u8, len: i32);
}

static mut OUTPUT: [u8; MAX_OUTPUT] = [0; MAX_OUTPUT];
static mut DATA: [u8; PART] = [0; PART];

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
    // guest memory only where a call asks it to.
    let (output, data) = unsafe { (&mut *addr_of_mut!(OUTPUT), &mut *addr_of_mut!(DATA)) };
    let mut report = Writer { bytes: output, len: 0 };
    let Some((start, stored)) = find_field() else {
        report.text(b"V This file has no PE header\nM No PE header\n");
        return report.len as i32;
    };
    let field = start + PE_START as u64;
    let Some(computed) = checksum(field, data) else {
        report.text(b"M The file ended early\n");
        return report.len as i32;
    };
    let matches = stored == computed;
    report.range(b"G ", start);
    report.text(b"PE signature\n");
    report.range(b"G ", field);
    report.text(b"CheckSum  ");
    report.hexadecimal(stored);
    report.text(if matches { b"  correct\n" } else { b"  must be " });
    if !matches {
        report.hexadecimal(computed);
        report.text(b"\n");
    }
    report.range(b"F ", start);
    report.text(b"PE signature\nK cyan\n");
    report.range(b"F ", field);
    report.text(match (matches, stored) {
        (true, _) => b"PE checksum, correct\nK green\nM The checksum is correct\n" as &[u8],
        // Windows checks the field only for drivers and a few system files.
        (false, 0) => b"PE checksum, not set\nK yellow\nM The checksum is not set\n",
        (false, _) => b"PE checksum, wrong\nK magenta\nM The checksum is wrong\n",
    });
    if !matches && wants_correction() {
        let bytes = computed.to_le_bytes();
        // SAFETY: the pointer and the length describe `bytes`, which the host
        // copies before the call returns.
        unsafe { replace(field as i64, 4, bytes.as_ptr(), 4) };
    }
    report.len as i32
}

fn wants_correction() -> bool {
    let mut choice = [0; 8];
    // SAFETY: the pointer and the length describe `choice`.
    let len = unsafe { argument(0, choice.as_mut_ptr(), choice.len() as i32) };
    choice.get(..len as usize) == Some(b"Correct")
}

/// The offset of the PE signature and the value of `CheckSum`.
fn find_field() -> Option<(u64, u32)> {
    let mut pointer = [0; 4];
    copy(PE_POINTER, &mut pointer)?;
    let start = u64::from(u32::from_le_bytes(pointer));
    let mut header = [0; PE_START + 4];
    copy(start, &mut header)?;
    let word = |at: usize| u16::from_le_bytes([header[at], header[at + 1]]);
    let (optional_size, magic) = (word(4 + 16), word(4 + 20));
    let stored = u32::from_le_bytes(*header.last_chunk()?);
    (header.starts_with(b"PE\0\0") && optional_size >= 68 && matches!(magic, 0x10b | 0x20b))
        .then_some((start, stored))
}

/// The length plus the sum of the 16-bit words, with each carry added again.
/// The field itself counts as zero.
fn checksum(field: u64, data: &mut [u8; PART]) -> Option<u32> {
    // SAFETY: the host function takes no pointers.
    let len = unsafe { document_len() } as u64;
    let (mut offset, mut sum) = (0, 0_u64);
    while offset < len {
        if offset % (16 * MIB) == 0 {
            show(offset / MIB, len / MIB);
        }
        let part = &mut data[..(len - offset).min(PART as u64) as usize];
        copy(offset, part)?;
        for at in field..field + 4 {
            if let Some(byte) = at.checked_sub(offset).and_then(|at| part.get_mut(at as usize)) {
                *byte = 0;
            }
        }
        for word in part.chunks(2) {
            sum += u64::from(word[0]) | u64::from(*word.get(1).unwrap_or(&0)) << 8;
        }
        offset += part.len() as u64;
    }
    while sum > 0xffff {
        sum = (sum & 0xffff) + (sum >> 16);
    }
    Some((sum + len) as u32)
}

fn show(done: u64, all: u64) {
    let mut bytes = [0; 64];
    let mut text = Writer { bytes: &mut bytes, len: 0 };
    text.number(done);
    text.text(b" of ");
    text.number(all);
    text.text(b" MiB");
    // SAFETY: the pointer and the length describe `bytes`, which the host
    // copies before the call returns.
    unsafe { progress(text.bytes.as_ptr(), text.len as i32) };
}

fn copy(offset: u64, to: &mut [u8]) -> Option<()> {
    let len = to.len() as i32;
    // SAFETY: the host writes up to `len` bytes to `to`.
    let copied = unsafe { read(offset as i64, to.as_mut_ptr(), len) };
    (copied == len).then_some(())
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

    /// The start of a record about four bytes.
    fn range(&mut self, kind: &[u8], offset: u64) {
        self.text(kind);
        self.number(offset);
        self.text(b" 4 ");
    }

    fn hexadecimal(&mut self, value: u32) {
        for shift in (0..8).rev() {
            self.text(&[b"0123456789ABCDEF"[(value >> (shift * 4) & 15) as usize]]);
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
