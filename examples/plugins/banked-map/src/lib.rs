//! Example hiewbie address-map plugin, plugin ABI 2.
//!
//! The manifest line `contributes=address-map@1` gives the editor the CPU
//! addresses of a BNK1 cartridge, a toy format made up for this example:
//!
//! ```text
//! offset 0     "BNK1"
//! offset 4     the number of switchable banks, 1 to 16
//! offset 5     11 reserved bytes
//! offset 16    the fixed bank, 4 KiB, at F000-FFFF
//! offset 4112  the switchable banks, 4 KiB each, one at a time at 8000-8FFF
//! ```
//!
//! The CPU also has 2 KiB of RAM at 0000-07FF and sees the fixed bank a
//! second time at E000-EFFF. The last six bytes of the fixed bank hold the
//! NMI, RESET and IRQ vectors, little endian, as on a 6502.
//!
//! The editor calls `hiewbie_map` with the length of the document. The module
//! reads the header and the vectors with `hiewbie.read`, asks
//! `hiewbie.context(16)` which bank the user selected for slot 0, and answers
//! with the records of ADR 0015:
//!
//! ```text
//! R 32768 36863 0 4112 rx       a range of slot 0, showing file offset 4112
//! S 0 Switchable 2              the slot and its bank count
//! B 0 1 8208 4096 Bank 1        a bank of the slot
//! M 57344 61439 61440           E000-EFFF mirrors F000
//! E 61440 RESET entry           a vector, the one that F5 follows
//! ```
//!
//! The command `layout` lists the same map as rows. Build with
//! `examples/plugins/build.sh`; the script packs the module and
//! `banked-map.manifest` into `banked-map.hxe`.

#![no_std]

use core::ptr::{addr_of, addr_of_mut};

const MAX_OUTPUT: usize = 4096;
const HEADER: u64 = 16;
const BANK: u64 = 4096;
const MAX_BANKS: u64 = 16;
const FIXED: u64 = HEADER;
const SWITCHABLE: u64 = HEADER + BANK;
/// Where the vectors are in the fixed bank.
const VECTORS: u64 = FIXED + BANK - 6;
/// `hiewbie.context` kind of the bank selected for slot 0.
const CONTEXT_BANK: i32 = 16;

#[link(wasm_import_module = "hiewbie")]
unsafe extern "C" {
    /// Copy up to `len` document bytes from `offset` to `to` and return the
    /// number of copied bytes.
    fn read(offset: i64, to: *mut u8, len: i32) -> i32;
    /// The length of the document.
    fn document_len() -> i64;
    /// A value of the editor's context; -1 when it has none.
    fn context(kind: i32) -> i64;
}

static mut OUTPUT: [u8; MAX_OUTPUT] = [0; MAX_OUTPUT];

#[unsafe(no_mangle)]
pub extern "C" fn hiewbie_abi() -> i32 {
    2
}

#[unsafe(no_mangle)]
pub extern "C" fn hiewbie_output() -> *const u8 {
    addr_of!(OUTPUT).cast()
}

/// The cartridge as the header and the vectors describe it.
struct Cartridge {
    banks: u64,
    /// NMI, RESET and IRQ.
    vectors: [u64; 3],
}

impl Cartridge {
    /// `None` when the document is not a complete BNK1 cartridge.
    fn read(length: u64) -> Option<Self> {
        let mut header = [0; HEADER as usize];
        copy(0, &mut header)?;
        if &header[..4] != b"BNK1" {
            return None;
        }
        let banks = u64::from(header[4]);
        if !(1..=MAX_BANKS).contains(&banks) || length < SWITCHABLE + banks * BANK {
            return None;
        }
        let mut raw = [0; 6];
        copy(VECTORS, &mut raw)?;
        let vector = |at: usize| u64::from(u16::from_le_bytes([raw[at], raw[at + 1]]));
        Some(Self {
            banks,
            vectors: [vector(0), vector(2), vector(4)],
        })
    }

    fn bank_offset(&self, bank: u64) -> u64 {
        SWITCHABLE + bank * BANK
    }
}

const VECTOR_NAMES: [&[u8]; 3] = [b"NMI", b"RESET", b"IRQ"];

/// The map of the document. An empty reply tells the editor that this is not
/// a cartridge the module can map.
#[unsafe(no_mangle)]
pub extern "C" fn hiewbie_map(length: i64) -> i32 {
    let mut out = writer();
    let Some(cartridge) = u64::try_from(length).ok().and_then(Cartridge::read) else {
        return 0;
    };
    // SAFETY: an import without memory arguments.
    let selected = unsafe { context(CONTEXT_BANK) };
    let shown = u64::try_from(selected)
        .ok()
        .filter(|&bank| bank < cartridge.banks)
        .unwrap_or(0);
    out.text(b"R 0 2047 - - rw\nR 32768 36863 0 ");
    out.number(cartridge.bank_offset(shown));
    out.text(b" rx\nR 61440 65535 - ");
    out.number(FIXED);
    out.text(b" rx\nS 0 Switchable ");
    out.number(cartridge.banks);
    out.text(b"\n");
    for bank in 0..cartridge.banks {
        out.text(b"B 0 ");
        out.number(bank);
        out.text(b" ");
        out.number(cartridge.bank_offset(bank));
        out.text(b" 4096 Bank ");
        out.number(bank);
        out.text(b"\n");
    }
    out.text(b"M 57344 61439 61440\n");
    for (name, address) in VECTOR_NAMES.iter().zip(cartridge.vectors) {
        out.text(b"E ");
        out.number(address);
        out.text(b" ");
        out.text(name);
        if *name == b"RESET" {
            out.text(b" entry");
        }
        out.text(b"\n");
    }
    out.len as i32
}

/// The command `layout`: the map as rows that go to their bytes.
#[unsafe(no_mangle)]
pub extern "C" fn hiewbie_analyze(_len: i32) -> i32 {
    let mut out = writer();
    // SAFETY: an import without memory arguments.
    let length = u64::try_from(unsafe { document_len() }).ok();
    let Some(cartridge) = length.and_then(Cartridge::read) else {
        out.text(b"V This file is not a complete BNK1 cartridge\nM Not a BNK1 cartridge\n");
        return out.len as i32;
    };
    out.text(b"G 0 16 Header      BNK1, ");
    out.number(cartridge.banks);
    out.text(b" switchable banks\nV 0000-07FF   RAM, no file bytes\n");
    for bank in 0..cartridge.banks {
        out.text(b"G ");
        out.number(cartridge.bank_offset(bank));
        out.text(b" 4096 8000-8FFF   Switchable bank ");
        out.number(bank);
        out.text(b"\n");
    }
    out.text(b"V E000-EFFF   Mirror of F000-FFFF\nG ");
    out.number(FIXED);
    out.text(b" 4096 F000-FFFF   Fixed bank\n");
    for ((name, address), at) in VECTOR_NAMES
        .iter()
        .zip(cartridge.vectors)
        .zip((VECTORS..).step_by(2))
    {
        out.text(b"G ");
        out.number(at);
        out.text(b" 2 Vector      ");
        out.text(name);
        out.text(b" ");
        out.hex(address);
        out.text(b"\n");
    }
    out.text(b"M BNK1 cartridge with ");
    out.number(cartridge.banks);
    out.text(b" switchable banks\n");
    out.len as i32
}

fn copy(offset: u64, to: &mut [u8]) -> Option<()> {
    let len = to.len() as i32;
    // SAFETY: the host writes up to `len` bytes to `to`.
    let copied = unsafe { read(offset as i64, to.as_mut_ptr(), len) };
    (copied == len).then_some(())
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

    /// Four uppercase hexadecimal digits.
    fn hex(&mut self, value: u64) {
        for shift in [12, 8, 4, 0] {
            self.text(&[b"0123456789ABCDEF"[(value >> shift) as usize & 15]]);
        }
    }
}

#[panic_handler]
fn panic(_: &core::panic::PanicInfo<'_>) -> ! {
    core::arch::wasm32::unreachable()
}
