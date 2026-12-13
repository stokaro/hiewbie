//! Example hiewbie edit plugin, plugin ABI 1.
//!
//! Proposes NOP (0x90) in place of each run of four or more 0xCC bytes and
//! lists the runs. The manifest declares `capability=edit`, so the host
//! reads the input buffer back after the call and asks the user before it
//! stages the changed bytes. Its version 3 manifest contributes the
//! selection-aware command that starts this transform.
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
    let (input, output) = unsafe { (&mut *addr_of_mut!(INPUT), &mut *addr_of_mut!(OUTPUT)) };
    let input = &mut input[..len];
    let mut report = Report { output, len: 0 };
    let mut runs = 0;
    let mut index = 0;
    // Stop at the finding limit so that every changed byte is listed.
    while index < input.len() && runs < MAX_FINDINGS {
        if input[index] != 0xcc {
            index += 1;
            continue;
        }
        let start = index;
        while index < input.len() && input[index] == 0xcc {
            index += 1;
        }
        if index - start >= MIN_RUN {
            input[start..index].fill(0x90);
            report.text(b"F ");
            report.number(start);
            report.text(b" ");
            report.number(index - start);
            report.text(b" int3 padding\n");
            runs += 1;
        }
    }
    report.text(b"M ");
    report.number(runs);
    report.text(b" int3 runs become NOP");
    if runs == MAX_FINDINGS && index < input.len() {
        report.text(b"; later runs are unchanged");
    }
    report.text(b"\n");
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
