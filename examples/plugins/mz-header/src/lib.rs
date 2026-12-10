//! Example hiewbie analysis plugin, plugin ABI 1.
//!
//! Reads the DOS header at the cursor and, when `e_lfanew` points inside the
//! analyzed bytes, the PE signature and COFF file header after it. Each field
//! becomes a view row that goes to the field's bytes. Two more rows carry
//! commands: one decodes the DOS program, the other marks the PE header. The
//! two signatures are also reported as findings, so F3 can mark them.
//!
//! Build with `examples/plugins/build.sh`; the script refreshes the module
//! and the SHA-256 in the manifest.

#![no_std]

use core::ptr::{addr_of, addr_of_mut};

const MAX_INPUT: usize = 64 * 1024;
const MAX_OUTPUT: usize = 16 * 1024;
const DOS_HEADER: usize = 0x40;
/// The PE signature and the 20-byte COFF file header.
const PE_HEADER: usize = 24;

static mut INPUT: [u8; MAX_INPUT] = [0; MAX_INPUT];
static mut OUTPUT: [u8; MAX_OUTPUT] = [0; MAX_OUTPUT];

/// Name, offset in the DOS header, and size of each field.
const DOS_FIELDS: [(&[u8], usize, usize); 19] = [
    (b"e_magic", 0x00, 2),
    (b"e_cblp", 0x02, 2),
    (b"e_cp", 0x04, 2),
    (b"e_crlc", 0x06, 2),
    (b"e_cparhdr", 0x08, 2),
    (b"e_minalloc", 0x0a, 2),
    (b"e_maxalloc", 0x0c, 2),
    (b"e_ss", 0x0e, 2),
    (b"e_sp", 0x10, 2),
    (b"e_csum", 0x12, 2),
    (b"e_ip", 0x14, 2),
    (b"e_cs", 0x16, 2),
    (b"e_lfarlc", 0x18, 2),
    (b"e_ovno", 0x1a, 2),
    (b"e_res", 0x1c, 8),
    (b"e_oemid", 0x24, 2),
    (b"e_oeminfo", 0x26, 2),
    (b"e_res2", 0x28, 20),
    (b"e_lfanew", 0x3c, 4),
];

/// Name, offset after the PE signature, and size of each COFF field.
const FILE_FIELDS: [(&[u8], usize, usize); 7] = [
    (b"Machine", 4, 2),
    (b"NumberOfSections", 6, 2),
    (b"TimeDateStamp", 8, 4),
    (b"PointerToSymbolTable", 12, 4),
    (b"NumberOfSymbols", 16, 4),
    (b"SizeOfOptionalHeader", 20, 2),
    (b"Characteristics", 22, 2),
];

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
    addr_of!(OUTPUT).cast()
}

#[unsafe(no_mangle)]
pub extern "C" fn hiewbie_analyze(len: i32) -> i32 {
    let len = usize::try_from(len).unwrap_or(0).min(MAX_INPUT);
    // SAFETY: the host calls one export at a time, on one thread, and does
    // not touch guest memory during a call.
    let (input, output) = unsafe { (&*addr_of!(INPUT), &mut *addr_of_mut!(OUTPUT)) };
    let input = &input[..len];
    let mut report = Report { output, len: 0 };
    if input.len() < DOS_HEADER || &input[..2] != b"MZ" {
        report.text(b"M No DOS header at the cursor; place it on the MZ signature\n");
        return report.len as i32;
    }
    report.text(b"F 0 2 MZ signature\n");
    report.text(b"V DOS header\n");
    for (name, offset, size) in DOS_FIELDS {
        report.field(input, name, offset, size);
    }
    let lfanew = u32::from_le_bytes([input[0x3c], input[0x3d], input[0x3e], input[0x3f]]);
    let pe = usize::try_from(lfanew).unwrap_or(usize::MAX);
    // The DOS program follows the header, whose size is in paragraphs.
    let program = usize::from(u16::from_le_bytes([input[0x08], input[0x09]])) * 16;
    if program >= DOS_HEADER && program < pe.min(input.len()) {
        report.text(b"C ");
        report.number(program);
        report.text(b" ");
        report.number(pe.min(input.len()) - program);
        report.text(b" view.set-mode=code Decode the DOS program\n");
    }
    report.text(b"V\n");
    match pe.checked_add(PE_HEADER) {
        Some(end) if end <= input.len() && &input[pe..pe + 4] == b"PE\0\0" => {
            report.text(b"F ");
            report.number(pe);
            report.text(b" 4 PE signature\n");
            report.text(b"V PE file header\n");
            report.text(b"C ");
            report.number(pe);
            report.text(b" ");
            report.number(PE_HEADER);
            report.text(b" block.select-file-range Mark this header as a block\n");
            report.field(input, b"Signature", pe, 4);
            for (name, offset, size) in FILE_FIELDS {
                report.field(input, name, pe + offset, size);
            }
            report.text(b"M DOS and PE file headers\n");
        }
        Some(end) if end <= input.len() => {
            report.text(b"V No PE signature at e_lfanew\n");
            report.text(b"M DOS header\n");
        }
        _ => {
            report.text(b"V e_lfanew points past the analyzed bytes\n");
            report.text(b"M DOS header\n");
        }
    }
    report.len as i32
}

struct Report<'a> {
    output: &'a mut [u8],
    len: usize,
}

impl Report<'_> {
    fn text(&mut self, text: &[u8]) {
        if let Some(slot) = self.output.get_mut(self.len..self.len + text.len()) {
            slot.copy_from_slice(text);
            self.len += text.len();
        }
    }

    fn number(&mut self, mut value: usize) {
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
        self.text(&digits[first..]);
    }

    /// A view row that goes to the field: its name, then a 2- or 4-byte
    /// field as a little-endian hex value, or a longer one as bytes.
    fn field(&mut self, input: &[u8], name: &[u8], offset: usize, size: usize) {
        self.text(b"G ");
        self.number(offset);
        self.text(b" ");
        self.number(size);
        self.text(b" ");
        self.text(name);
        for _ in name.len()..22 {
            self.text(b" ");
        }
        let bytes = &input[offset..offset + size];
        if size <= 4 {
            for byte in bytes.iter().rev() {
                self.hex(*byte);
            }
        } else {
            for (index, byte) in bytes.iter().enumerate() {
                if index > 0 {
                    self.text(b" ");
                }
                self.hex(*byte);
            }
        }
        if name == b"e_magic" || name == b"Signature" {
            self.text(b"  '");
            for byte in bytes.iter().take_while(|byte| **byte != 0) {
                self.text(&[*byte]);
            }
            self.text(b"'");
        }
        if name == b"Machine" {
            self.text(match u16::from_le_bytes([bytes[0], bytes[1]]) {
                0x014c => b"  i386" as &[u8],
                0x8664 => b"  AMD64",
                0xaa64 => b"  ARM64",
                0x01c4 => b"  ARMNT",
                _ => b"",
            });
        }
        self.text(b"\n");
    }

    fn hex(&mut self, byte: u8) {
        const DIGITS: &[u8; 16] = b"0123456789ABCDEF";
        self.text(&[DIGITS[usize::from(byte >> 4)], DIGITS[usize::from(byte & 15)]]);
    }
}

#[panic_handler]
fn panic(_: &core::panic::PanicInfo<'_>) -> ! {
    core::arch::wasm32::unreachable()
}
