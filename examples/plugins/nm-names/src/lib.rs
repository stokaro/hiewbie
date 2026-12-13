//! Example hiewbie plugin that suggests names, plugin ABI 1.
//!
//! Contributes the `extension.nm-names.import` command. It asks for a file with
//! the output of `nm`, or any list with a hexadecimal address and a name in
//! each line:
//!
//! ```text
//! 0000000000401000 T _start
//! 0000000000402010 counter
//!                  U printf
//! ```
//!
//! The module translates each address to a place in the file with the mapped
//! ranges from `hiewbie.image`, and reports the name with an `N` record. The
//! editor lists them; F4 keeps them in Names, next to those the user added. A
//! name of the user always stays.
//!
//! Build with `examples/plugins/build.sh`; the script refreshes the module
//! and the SHA-256 in the manifest.

#![no_std]

use core::ptr::{addr_of, addr_of_mut};

#[link(wasm_import_module = "hiewbie")]
unsafe extern "C" {
    fn document_len() -> i64;
    /// Copy up to `len` bytes of an argument to `to`, and return its length.
    fn argument(index: i32, to: *mut u8, len: i32) -> i32;
    /// Copy the text about the file from `from` on to `to`, and return the
    /// length of the whole text.
    fn image(from: i32, to: *mut u8, len: i32) -> i32;
}

const MAX_LIST: usize = 1024 * 1024;
const MAX_IMAGE: usize = 256 * 1024;
const MAX_OUTPUT: usize = 128 * 1024;
/// The editor keeps at most 1,024 names and comments for a file.
const MAX_NAMES: u64 = 1000;
const MAX_NAME: usize = 64;
/// Room for the message at the end of the report.
const MESSAGE: usize = 160;

static mut LIST: [u8; MAX_LIST] = [0; MAX_LIST];
static mut IMAGE: [u8; MAX_IMAGE] = [0; MAX_IMAGE];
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
    let (list, places, output) = unsafe {
        (
            &mut *addr_of_mut!(LIST),
            &mut *addr_of_mut!(IMAGE),
            &mut *addr_of_mut!(OUTPUT),
        )
    };
    // SAFETY: the pointers and lengths describe `LIST` and `IMAGE`.
    let (list_len, image_len, end) = unsafe {
        (
            argument(0, list.as_mut_ptr(), MAX_LIST as i32),
            image(0, places.as_mut_ptr(), MAX_IMAGE as i32),
            document_len() as u64,
        )
    };
    let list = &list[..(list_len.max(0) as usize).min(MAX_LIST)];
    let places = &places[..(image_len.max(0) as usize).min(MAX_IMAGE)];
    let mut report = Text { buffer: output, len: 0 };
    let (mut named, mut elsewhere, mut left) = (0, 0, 0);
    for (address, name) in list.split(|&byte| byte == b'\n').filter_map(entry) {
        let Some(offset) = file_offset(places, address).filter(|offset| *offset < end) else {
            elsewhere += 1;
            continue;
        };
        let name = cut(name, MAX_NAME);
        // Two numbers, three spaces, the record and the line end.
        if named == MAX_NAMES || report.len + name.len() + 48 + MESSAGE > MAX_OUTPUT {
            left += 1;
            continue;
        }
        report.put(b"N ");
        report.number(offset);
        report.put(b" 1 ");
        report.put(name);
        report.put(b"\n");
        named += 1;
    }
    report.put(b"M ");
    report.number(named);
    report.put(if named == 1 { b" name" } else { b" names" as &[u8] });
    if elsewhere > 0 {
        report.put(b"; ");
        report.number(elsewhere);
        report.put(b" have no bytes in this file");
    }
    if left > 0 {
        report.put(b"; ");
        report.number(left);
        report.put(b" did not fit into the report");
    }
    report.put(b"\n");
    report.len as i32
}

/// The address and the name in one line. The letter for the type of a symbol
/// between them is optional. An undefined symbol has no address.
fn entry(line: &[u8]) -> Option<(u64, &[u8])> {
    let line = line.trim_ascii();
    let end = line.iter().position(u8::is_ascii_whitespace)?;
    let address = line[..end].iter().try_fold(0_u64, |value, &byte| {
        let digit = (byte as char).to_digit(16)?;
        (value >> 60 == 0).then_some(value << 4 | u64::from(digit))
    })?;
    let name = match line[end..].trim_ascii_start() {
        [_, space, name @ ..] if space.is_ascii_whitespace() => name.trim_ascii_start(),
        name => name,
    };
    // The host refuses a report with control characters or bad UTF-8.
    let printable = core::str::from_utf8(name).is_ok() && !name.iter().any(u8::is_ascii_control);
    (printable && !name.is_empty()).then_some((address, name))
}

/// Where the loader takes the byte at `address` from. The lines have the file
/// offset, the length in the file, the address and the size in memory.
fn file_offset(places: &[u8], address: u64) -> Option<u64> {
    places.split(|&byte| byte == b'\n').find_map(|line| {
        let mut fields = line
            .strip_prefix(b"region ")?
            .split(|&byte| byte == b' ')
            .map(number);
        let offset = fields.next()??;
        let len = fields.next()??;
        let start = fields.next()??;
        let size = fields.next()??;
        let delta = address.checked_sub(start)?;
        (delta < len.min(size)).then(|| offset + delta)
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

/// At most `limit` characters of a UTF-8 text.
fn cut(text: &[u8], limit: usize) -> &[u8] {
    let mut starts = text
        .iter()
        .enumerate()
        .filter(|(_, byte)| *byte & 0xc0 != 0x80);
    match starts.nth(limit) {
        Some((end, _)) => &text[..end],
        None => text,
    }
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
