//! Example hiewbie format-view plugin, plugin ABI 2.
//!
//! The manifest line `contributes=format-view@1` gives F8 the pages of this
//! module for an HDF1 file, a toy format made up for this example:
//!
//! ```text
//! offset 0   4 bytes   "HDF1"
//! offset 4   1 byte    version, 1 to 255
//! offset 5   1 byte    flags: bit 0 payload checksum, bit 1 read-only,
//!                      bit 2 debug build; bits 3 to 7 are reserved
//! offset 6   2 bytes   load address, big endian
//! offset 8   16 bytes  title, ASCII padded with zero bytes
//! offset 24  1 byte    region: 0 any, 1 Japan, 2 Americas, 3 Europe
//! offset 25  3 bytes   reserved
//! offset 28  2 bytes   payload length, little endian
//! offset 30  2 bytes   checksum: the sum of bytes 0 to 29, little endian
//! offset 32            the payload
//! ```
//!
//! F8 calls `hiewbie_page(length, 0)` for the header page. Its rows are the
//! records of ADR 0008 with three more of ADR 0015:
//!
//! ```text
//! V Version         1        a row
//! W 0 4 1 uint-le Version    the row before is field 0: 1 byte at offset 4
//! W 4 24 1 choice Region     a field whose value is one of the options
//! O 3 Europe                 an option of the choice before it
//! P 1 Flag bits              a row that opens page 1
//! ```
//!
//! F3 on a field asks for its new value. The host passes its bytes to
//! `hiewbie_input` and calls `hiewbie_event(field, 4096)`. The module answers
//! with the bytes to change, the field and the new checksum, which the user
//! reviews as one edit:
//!
//! ```text
//! E 4 02
//! E 30 2C03
//! M Version changed; the checksum follows it
//! ```
//!
//! The command `fields` lists the same fields as rows. Build with
//! `examples/plugins/build.sh`; the script packs the module and
//! `header-fields.manifest` into `header-fields.hxe`.

#![no_std]

use core::ptr::{addr_of, addr_of_mut};

const MAX_OUTPUT: usize = 4096;
const HEADER: usize = 32;
/// The bytes that the checksum adds up.
const SUMMED: usize = 30;
/// The key of `hiewbie_event` for an edited field.
const KEY_FIELD: i32 = 4096;
const MAX_FIELD: usize = 16;

#[link(wasm_import_module = "hiewbie")]
unsafe extern "C" {
    /// Copy up to `len` document bytes from `offset` to `to` and return the
    /// number of copied bytes.
    fn read(offset: i64, to: *mut u8, len: i32) -> i32;
    /// The length of the document.
    fn document_len() -> i64;
}

static mut OUTPUT: [u8; MAX_OUTPUT] = [0; MAX_OUTPUT];
/// The bytes of an edited field.
static mut VALUE: [u8; 64] = [0; 64];
static mut VALUE_LEN: usize = 0;
/// The page on screen, for a key that only redraws it.
static mut PAGE: i32 = 0;

#[unsafe(no_mangle)]
pub extern "C" fn hiewbie_abi() -> i32 {
    2
}

#[unsafe(no_mangle)]
pub extern "C" fn hiewbie_output() -> *const u8 {
    addr_of!(OUTPUT).cast()
}

/// Where the host writes the bytes of an edited field.
#[unsafe(no_mangle)]
pub extern "C" fn hiewbie_input(len: i32) -> *mut u8 {
    // SAFETY: the host calls one export at a time, on one thread.
    unsafe { VALUE_LEN = (len.max(0) as usize).min(64) };
    addr_of_mut!(VALUE).cast()
}

/// One field of the header.
struct Field {
    offset: usize,
    len: usize,
    kind: &'static [u8],
    name: &'static [u8],
}

const FIELDS: [Field; 6] = [
    Field { offset: 4, len: 1, kind: b"uint-le", name: b"Version" },
    Field { offset: 5, len: 1, kind: b"bits", name: b"Flags" },
    Field { offset: 6, len: 2, kind: b"uint-be", name: b"Load address" },
    Field { offset: 8, len: 16, kind: b"text", name: b"Title" },
    Field { offset: 24, len: 1, kind: b"choice", name: b"Region" },
    Field { offset: 28, len: 2, kind: b"uint-le", name: b"Payload length" },
];

const REGIONS: [&[u8]; 4] = [b"Any", b"Japan", b"Americas", b"Europe"];
const FLAGS: [&[u8]; 3] = [b"Payload checksum", b"Read-only", b"Debug build"];

/// The header, when the document is an HDF1 file.
struct Header {
    bytes: [u8; HEADER],
    length: u64,
}

impl Header {
    fn read() -> Option<Self> {
        // SAFETY: an import without memory arguments.
        let length = u64::try_from(unsafe { document_len() }).ok()?;
        let mut bytes = [0; HEADER];
        // SAFETY: the host writes up to `HEADER` bytes to `bytes`.
        let copied = unsafe { read(0, bytes.as_mut_ptr(), HEADER as i32) };
        (copied == HEADER as i32 && &bytes[..4] == b"HDF1").then_some(Self { bytes, length })
    }

    fn stored(&self) -> u16 {
        u16::from_le_bytes([self.bytes[30], self.bytes[31]])
    }

    fn payload(&self) -> u16 {
        u16::from_le_bytes([self.bytes[28], self.bytes[29]])
    }
}

fn checksum(bytes: &[u8]) -> u16 {
    bytes[..SUMMED]
        .iter()
        .fold(0u16, |sum, byte| sum.wrapping_add(u16::from(*byte)))
}

/// The value of a field as its row shows it.
fn value(out: &mut Writer<'_>, header: &Header, field: usize) {
    let bytes = &header.bytes;
    match field {
        0 => out.number(u64::from(bytes[4])),
        1 => out.bits(bytes[5]),
        2 => out.hex(u64::from(u16::from_be_bytes([bytes[6], bytes[7]])), 4),
        3 => {
            for &byte in bytes[8..24].iter().take_while(|byte| **byte != 0) {
                out.text(&[if byte.is_ascii_graphic() || byte == b' ' { byte } else { b'.' }]);
            }
        }
        4 => out.text(REGIONS.get(usize::from(bytes[24])).copied().unwrap_or(b"Unknown")),
        _ => out.hex(u64::from(header.payload()), 4),
    }
}

/// The label of a row, padded to `width` columns.
fn label(out: &mut Writer<'_>, name: &[u8], width: usize) {
    out.text(name);
    for _ in name.len()..width {
        out.text(b" ");
    }
}

fn checksum_text(out: &mut Writer<'_>, header: &Header) {
    let computed = checksum(&header.bytes);
    out.hex(u64::from(header.stored()), 4);
    if computed == header.stored() {
        out.text(b" correct");
    } else {
        out.text(b" wrong, ");
        out.hex(u64::from(computed), 4);
        out.text(b" expected");
    }
}

/// The page of the view. Page 0 is the header; 1 and 2 are its child pages.
#[unsafe(no_mangle)]
pub extern "C" fn hiewbie_page(_length: i64, page: i32) -> i32 {
    // SAFETY: the host calls one export at a time, on one thread.
    unsafe { PAGE = page };
    show(page)
}

fn show(page: i32) -> i32 {
    let mut out = writer();
    let Some(header) = Header::read() else {
        out.text(b"V This file is not an HDF1 file\nM Not an HDF1 file\n");
        return out.len as i32;
    };
    match page {
        0 => {
            out.text(b"G 0 4 ");
            label(&mut out, b"Magic", 16);
            out.text(b"HDF1\n");
            for (index, field) in FIELDS.iter().enumerate() {
                out.text(b"V ");
                label(&mut out, field.name, 16);
                value(&mut out, &header, index);
                out.text(b"\nW ");
                out.number(index as u64);
                out.text(b" ");
                out.number(field.offset as u64);
                out.text(b" ");
                out.number(field.len as u64);
                out.text(b" ");
                out.text(field.kind);
                out.text(b" ");
                out.text(field.name);
                out.text(b"\n");
                if field.kind == b"choice" {
                    for (value, region) in REGIONS.iter().enumerate() {
                        out.text(b"O ");
                        out.number(value as u64);
                        out.text(b" ");
                        out.text(region);
                        out.text(b"\n");
                    }
                }
            }
            out.text(b"G 30 2 ");
            label(&mut out, b"Checksum", 16);
            checksum_text(&mut out, &header);
            out.text(b"\nP 1 Flag bits\nP 2 Checksum\nM HDF1 header, version ");
            out.number(u64::from(header.bytes[4]));
            out.text(b"\n");
        }
        1 => {
            let flags = header.bytes[5];
            for (bit, name) in FLAGS.iter().enumerate() {
                out.text(b"G 5 1 Bit ");
                out.number(bit as u64);
                out.text(b"     ");
                label(&mut out, name, 18);
                out.text(if flags & (1 << bit) != 0 { b"set" } else { b"clear" });
                out.text(b"\n");
            }
            out.text(b"G 5 1 Bits 3-7  ");
            label(&mut out, b"Reserved", 18);
            out.text(if flags >> 3 == 0 { b"zero" } else { b"not zero" });
            out.text(b"\nM Flags ");
            out.bits(flags);
            out.text(b"\n");
        }
        2 => {
            out.text(b"G 30 2 Stored    ");
            out.hex(u64::from(header.stored()), 4);
            out.text(b"\nG 0 30 Computed  ");
            out.hex(u64::from(checksum(&header.bytes)), 4);
            out.text(b"\nV The sum of bytes 0 to 29, modulo 10000h\n\
                       V Editing a field on the header page updates it\nM Checksum ");
            checksum_text(&mut out, &header);
            out.text(b"\n");
        }
        _ => out.text(b"V No such page\n"),
    }
    out.len as i32
}

/// A key on a row redraws the page; the bytes of an edited field come with
/// [`KEY_FIELD`].
#[unsafe(no_mangle)]
pub extern "C" fn hiewbie_event(row: i32, key: i32) -> i32 {
    if key != KEY_FIELD {
        // SAFETY: the host calls one export at a time, on one thread.
        return show(unsafe { PAGE });
    }
    // SAFETY: as above; the host wrote `VALUE_LEN` bytes before this call.
    let (value, len) = unsafe { (&*addr_of!(VALUE), VALUE_LEN) };
    propose(row, &value[..len])
}

/// The bytes that the new value of `field` changes, or why there are none.
fn propose(field: i32, value: &[u8]) -> i32 {
    let mut out = writer();
    let Some(header) = Header::read() else {
        out.text(b"M Not an HDF1 file\n");
        return out.len as i32;
    };
    let Some(field) = usize::try_from(field).ok().and_then(|field| FIELDS.get(field)) else {
        out.text(b"M Unknown field\n");
        return out.len as i32;
    };
    if value.len() != field.len || value.len() > MAX_FIELD {
        out.text(b"M The value has the wrong length\n");
        return out.len as i32;
    }
    let refusal: Option<&[u8]> = match field.offset {
        4 if value[0] == 0 => Some(b"M Version 0 is not valid; nothing changed\n"),
        5 if value[0] >> 3 != 0 => Some(b"M Bits 3 to 7 are reserved; nothing changed\n"),
        24 if usize::from(value[0]) >= REGIONS.len() => Some(b"M Unknown region\n"),
        28 if u64::from(u16::from_le_bytes([value[0], value[1]]))
            > header.length.saturating_sub(HEADER as u64) =>
        {
            Some(b"M The payload is longer than the file; nothing changed\n")
        }
        _ => None,
    };
    if let Some(refusal) = refusal {
        out.text(refusal);
        return out.len as i32;
    }
    let mut edited = header.bytes;
    edited[field.offset..field.offset + field.len].copy_from_slice(value);
    if edited == header.bytes {
        out.text(b"M The value is already there\n");
        return out.len as i32;
    }
    let sum = checksum(&edited).to_le_bytes();
    out.text(b"E ");
    out.number(field.offset as u64);
    out.text(b" ");
    for byte in value {
        out.hex(u64::from(*byte), 2);
    }
    if sum != [header.bytes[30], header.bytes[31]] {
        out.text(b"\nE 30 ");
        out.hex(u64::from(sum[0]), 2);
        out.hex(u64::from(sum[1]), 2);
    }
    out.text(b"\nM ");
    out.text(field.name);
    out.text(b" changed; the checksum follows it\n");
    out.len as i32
}

/// The command `fields`: the header as rows that go to their bytes.
#[unsafe(no_mangle)]
pub extern "C" fn hiewbie_analyze(_len: i32) -> i32 {
    let mut out = writer();
    let Some(header) = Header::read() else {
        out.text(b"V This file is not an HDF1 file\nM Not an HDF1 file\n");
        return out.len as i32;
    };
    for (index, field) in FIELDS.iter().enumerate() {
        out.text(b"G ");
        out.number(field.offset as u64);
        out.text(b" ");
        out.number(field.len as u64);
        out.text(b" ");
        label(&mut out, field.name, 16);
        value(&mut out, &header, index);
        out.text(b"\n");
    }
    out.text(b"G 30 2 ");
    label(&mut out, b"Checksum", 16);
    checksum_text(&mut out, &header);
    out.text(b"\nM HDF1 header, version ");
    out.number(u64::from(header.bytes[4]));
    out.text(b"\n");
    out.len as i32
}

fn writer() -> Writer<'static> {
    // SAFETY: the host calls one export at a time, on one thread, and does
    // not touch guest memory during a call.
    Writer {
        bytes: unsafe { &mut *addr_of_mut!(OUTPUT) },
        len: 0,
    }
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

    /// `digits` uppercase hexadecimal digits.
    fn hex(&mut self, value: u64, digits: u32) {
        for digit in (0..digits).rev() {
            self.text(&[b"0123456789ABCDEF"[(value >> (4 * digit)) as usize & 15]]);
        }
    }

    /// Eight binary digits, the highest bit first.
    fn bits(&mut self, value: u8) {
        for bit in (0..8).rev() {
            self.text(if value & (1 << bit) != 0 { b"1" } else { b"0" });
        }
    }
}

#[panic_handler]
fn panic(_: &core::panic::PanicInfo<'_>) -> ! {
    core::arch::wasm32::unreachable()
}
