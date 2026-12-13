//! Example hiewbie plugin that runs a program, plugin ABI 1.
//!
//! Contributes the `extension.file-type.identify` command. It shows what `file`
//! or `diec` (Detect It Easy) says about the open document. The manifest has
//! their command lines in `program=` lines, and the module chooses one of them
//! by its number. The native editor runs it only when the user allows that.
//!
//! Build with `examples/plugins/build.sh`; the script refreshes the module
//! and the SHA-256 in the manifest.

#![no_std]

use core::ptr::{addr_of, addr_of_mut, null};

#[link(wasm_import_module = "hiewbie")]
unsafe extern "C" {
    /// Copy up to `len` bytes of an argument to `to`, and return its length.
    fn argument(index: i32, to: *mut u8, len: i32) -> i32;
    /// Run a `program=` line with these bytes as its input and return its exit
    /// status, or a negative number if it did not run to its end.
    fn execute(program: i32, from: *const u8, len: i32) -> i32;
    /// Copy the next bytes that it printed to `to` and return how many, 0 at
    /// the end.
    fn response(to: *mut u8, len: i32) -> i32;
}

const MAX_OUTPUT: usize = 16 * 1024;
/// The choice is one of two short names.
const MAX_NAME: usize = 16;
const MAX_ANSWER: usize = 8 * 1024;
/// A row fits next to the frame of a terminal of 80 columns.
const ROW: usize = 72;
/// What `execute` returns if the user refused the program.
const DENIED: i32 = -1;

static mut OUTPUT: [u8; MAX_OUTPUT] = [0; MAX_OUTPUT];
static mut NAME: [u8; MAX_NAME] = [0; MAX_NAME];
static mut ANSWER: [u8; MAX_ANSWER] = [0; MAX_ANSWER];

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
    // guest memory during a call only for the imports above.
    let (output, name, answer) = unsafe {
        (
            &mut *addr_of_mut!(OUTPUT),
            &mut *addr_of_mut!(NAME),
            &mut *addr_of_mut!(ANSWER),
        )
    };
    // SAFETY: the pointer and the length describe `NAME`.
    let len = unsafe { argument(0, name.as_mut_ptr(), MAX_NAME as i32) };
    let name = &name[..(len as usize).min(MAX_NAME)];
    // The numbers of the `program=` lines.
    let program = i32::from(name == b"diec");
    // SAFETY: a program without input needs no pointer.
    let status = unsafe { execute(program, null(), 0) };

    let mut len = 0;
    while len < MAX_ANSWER {
        // SAFETY: the pointer and the length describe the rest of `ANSWER`.
        let count = unsafe { response(answer.as_mut_ptr().add(len), (MAX_ANSWER - len) as i32) };
        if count <= 0 {
            break;
        }
        len += count as usize;
    }

    let mut report = Text {
        buffer: output,
        len: 0,
    };
    report.put(b"M ");
    report.put(name);
    match status {
        0 => report.put(b" says this about the file"),
        DENIED => report.put(b" was not run"),
        ..0 => report.put(b" did not answer"),
        _ => {
            report.put(b" ended with status ");
            report.decimal(status as u32);
        }
    }
    report.put(b"\n");
    for line in answer[..len].split(|&byte| byte == b'\n') {
        let mut line = line.trim_ascii_end();
        while !line.is_empty() {
            let (row, rest) = line.split_at(end_of_row(line));
            report.put(b"V ");
            report.printable(row);
            report.put(b"\n");
            line = rest.trim_ascii_start();
        }
    }
    report.len as i32
}

/// How much of a line fits in a row, up to a space if there is one.
fn end_of_row(line: &[u8]) -> usize {
    if line.len() <= ROW {
        return line.len();
    }
    line[..=ROW]
        .iter()
        .rposition(|&byte| byte == b' ')
        .filter(|&at| at > 0)
        .unwrap_or(ROW)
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

    fn decimal(&mut self, mut value: u32) {
        let mut digits = [0; 10];
        let mut start = digits.len();
        loop {
            start -= 1;
            digits[start] = b'0' + (value % 10) as u8;
            value /= 10;
            if value == 0 {
                break;
            }
        }
        self.put(&digits[start..]);
    }

    /// A view row must be valid text without control characters, and a program
    /// can print anything.
    fn printable(&mut self, text: &[u8]) {
        for &byte in text {
            self.put(&[if (b' '..=b'~').contains(&byte) {
                byte
            } else {
                b'.'
            }]);
        }
    }
}

#[panic_handler]
fn panic(_: &core::panic::PanicInfo<'_>) -> ! {
    core::arch::wasm32::unreachable()
}
