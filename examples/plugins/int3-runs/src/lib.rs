//! Example hiewbie analysis plugin, plugin ABI 1.
//!
//! Lists runs of four or more 0xCC bytes. Compilers use int3 as padding
//! between functions, so the runs often mark function boundaries.
//!
//! Build with `examples/plugins/build.sh`; the script refreshes the module
//! and the SHA-256 in the manifest.

#![no_std]

use core::ptr::{addr_of, addr_of_mut};

const MAX_INPUT: usize = 64 * 1024;
const MAX_OUTPUT: usize = 16 * 1024;
const MAX_FINDINGS: usize = 256;
const MIN_RUN: usize = 4;

static mut INPUT: [u8; MAX_INPUT] = [0; MAX_INPUT];
static mut OUTPUT: [u8; MAX_OUTPUT] = [0; MAX_OUTPUT];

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
    let mut findings = 0;
    let mut index = 0;
    while index < input.len() && findings < MAX_FINDINGS {
        if input[index] != 0xcc {
            index += 1;
            continue;
        }
        let start = index;
        while index < input.len() && input[index] == 0xcc {
            index += 1;
        }
        if index - start >= MIN_RUN {
            report.text(b"F ");
            report.number(start);
            report.text(b" ");
            report.number(index - start);
            report.text(b" int3 padding\n");
            findings += 1;
        }
    }
    report.text(b"M ");
    if findings == MAX_FINDINGS && index < input.len() {
        report.text(b"First ");
    }
    report.number(findings);
    report.text(b" int3 runs of 4 or more bytes\n");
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
}

#[panic_handler]
fn panic(_: &core::panic::PanicInfo<'_>) -> ! {
    core::arch::wasm32::unreachable()
}
