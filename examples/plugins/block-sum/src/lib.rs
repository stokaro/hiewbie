//! Example hiewbie plugin with a choice, plugin ABI 1.
//!
//! Computes a checksum of the marked block. The manifest has the line
//! `argument=sum:choice:Checksum:CRC-32|CRC-16|…`, so the user picks one from
//! a list, and `hiewbie.argument` gives the module the text that was chosen.
//! No other text can arrive, because the host checks it against the manifest.
//!
//! Build with `examples/plugins/build.sh`; the script refreshes the module
//! and the SHA-256 in the manifest.

#![no_std]

use core::ptr::{addr_of, addr_of_mut};

const MAX_INPUT: usize = 64 * 1024;
const MAX_CHOICE: usize = 24;
const MAX_REPORT: usize = 128;

static mut INPUT: [u8; MAX_INPUT] = [0; MAX_INPUT];
static mut REPORT: [u8; MAX_REPORT] = [0; MAX_REPORT];

#[link(wasm_import_module = "hiewbie")]
unsafe extern "C" {
    /// Copy up to `len` bytes of an argument to `to`, and return its length.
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
    // not touch these buffers during a call.
    let (input, report) = unsafe { (&*addr_of!(INPUT), &mut *addr_of_mut!(REPORT)) };
    let input = &input[..len];
    let mut choice = [0; MAX_CHOICE];
    // SAFETY: the pointer and the length describe `choice`.
    let length = unsafe { argument(0, choice.as_mut_ptr(), MAX_CHOICE as i32) };
    let choice = &choice[..(length.max(0) as usize).min(MAX_CHOICE)];
    let (sum, digits) = match choice {
        b"CRC-32" => (!crc(input, !0, 0xedb8_8320), 8),
        // The variant of ARC and LHA.
        b"CRC-16" => (crc(input, 0, 0xa001), 4),
        b"Adler-32" => (adler(input), 8),
        b"XOR of bytes" => (input.iter().fold(0, |sum, &byte| sum ^ u32::from(byte)), 2),
        _ => (input.iter().map(|&byte| u32::from(byte)).sum(), 8),
    };
    let mut text = Text { buffer: report, len: 0 };
    text.put(b"M ");
    text.put(choice);
    text.put(b": ");
    for index in (0..digits).rev() {
        let digit = (sum >> (4 * index) & 15) as usize;
        text.put(&[b"0123456789ABCDEF"[digit]]);
    }
    text.put(b"\n");
    text.len as i32
}

/// A CRC that takes the low bit of each byte first.
fn crc(input: &[u8], start: u32, polynomial: u32) -> u32 {
    input.iter().fold(start, |crc, &byte| {
        (0..8).fold(crc ^ u32::from(byte), |crc, _| {
            (crc >> 1) ^ (polynomial & (crc & 1).wrapping_neg())
        })
    })
}

fn adler(input: &[u8]) -> u32 {
    const MODULUS: u32 = 65_521;
    let (low, high) = input.iter().fold((1, 0), |(low, high), &byte| {
        let low = (low + u32::from(byte)) % MODULUS;
        (low, (high + low) % MODULUS)
    });
    high << 16 | low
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
}

#[panic_handler]
fn panic(_: &core::panic::PanicInfo<'_>) -> ! {
    core::arch::wasm32::unreachable()
}
