//! Test plugin for the decoder point 2 of ADR 0015. README.md describes the
//! instruction set.

#![no_std]

use core::ptr::{addr_of, addr_of_mut};

const MAX_INPUT: usize = 64 * 1024;
const MAX_OUTPUT: usize = 16 * 1024;
/// The host asks for at most 64 instructions in one call.
const MAX_BATCH: usize = 64;
const EXTENDED: i32 = 1;

static mut INPUT: [u8; MAX_INPUT] = [0; MAX_INPUT];
static mut OUTPUT: [u8; MAX_OUTPUT] = [0; MAX_OUTPUT];

#[unsafe(no_mangle)]
pub extern "C" fn hiewbie_abi() -> i32 {
    2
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
pub extern "C" fn hiewbie_analyze(_len: i32) -> i32 {
    0
}

/// Choose the `cpu=` line for a file that a `machine=` line claims, or -1
/// for the profile of that line.
#[unsafe(no_mangle)]
pub extern "C" fn hiewbie_profile(
    _decoder: i32,
    format: i32,
    _machine: i32,
    subtype: i32,
    flags: i32,
    _layout: i32,
) -> i32 {
    match (format, flags & 15, subtype) {
        (1, 1, _) => 0,
        (1, 2, _) | (3, _, 2) => EXTENDED,
        (1, 15, _) => 99,
        _ => -1,
    }
}

/// Decode up to `count` instructions. The first `before` of the `length`
/// input bytes precede `address`; `order` is 1 for big-endian data.
#[unsafe(no_mangle)]
pub extern "C" fn hiewbie_decode(
    length: i32,
    address: i64,
    count: i32,
    _decoder: i32,
    profile: i32,
    before: i32,
    order: i32,
) -> i32 {
    let (Ok(length), Ok(count), Ok(before)) = (
        usize::try_from(length),
        usize::try_from(count),
        usize::try_from(before),
    ) else {
        return -1;
    };
    // SAFETY: the host calls one export at a time, on one thread, and does
    // not touch these buffers during a call.
    let (input, output) = unsafe { (&*addr_of!(INPUT), &mut *addr_of_mut!(OUTPUT)) };
    let input = &input[..length.min(MAX_INPUT)];
    let mut reply = Reply { output, len: 0 };
    let mut at = before.min(input.len());
    let mut slot = at >= 2 && branches(input[at - 2]);
    for _ in 0..count.min(MAX_BATCH) {
        let rest = &input[at..];
        if rest.is_empty() {
            break;
        }
        let here = (address as u64).wrapping_add((at - before) as u64);
        let size = reply.instruction(rest, here, profile == EXTENDED, order == 1, slot);
        slot = size == 2 && branches(rest[0]);
        at += size;
        if at > input.len() {
            break;
        }
    }
    reply.len as i32
}

/// The next instruction is in a delay slot.
fn branches(opcode: u8) -> bool {
    matches!(opcode, 2..=4)
}

struct Reply<'a> {
    output: &'a mut [u8; MAX_OUTPUT],
    len: usize,
}

impl Reply<'_> {
    fn put(&mut self, bytes: &[u8]) {
        if let Some(slot) = self.output.get_mut(self.len..self.len + bytes.len()) {
            slot.copy_from_slice(bytes);
            self.len += bytes.len();
        }
    }

    fn decimal(&mut self, mut value: u64) {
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
        self.put(&digits[start..]);
    }

    fn hex(&mut self, value: u64, digits: u32) {
        for digit in (0..digits).rev() {
            self.put(&[b"0123456789ABCDEF"[(value >> (4 * digit) & 15) as usize]]);
        }
    }

    /// The start of an `I` record with its text up to the operands.
    fn start(&mut self, size: usize, slot: bool, text: &[u8]) {
        self.put(b"I ");
        self.decimal(size as u64);
        self.put(if slot { b" ok,slot " } else { b" ok " });
        self.put(text);
    }

    /// One instruction at `here`; returns its size.
    fn instruction(
        &mut self,
        bytes: &[u8],
        here: u64,
        extended: bool,
        big: bool,
        slot: bool,
    ) -> usize {
        let opcode = bytes[0];
        let size = match opcode {
            1 => 4,
            0x10 => 16,
            0x12 => 18,
            _ => 2,
        };
        if bytes.len() < size {
            let rest = bytes.len();
            self.put(b"I ");
            self.decimal(rest as u64);
            self.put(b" truncated\n");
            return rest;
        }
        let operand = bytes[1];
        match opcode {
            0 => self.start(size, slot, b"NOP"),
            1 => {
                self.start(size, slot, b"LDI R");
                self.decimal(operand.into());
                self.put(b", #");
                let number = [bytes[2], bytes[3]];
                let number = if big {
                    u16::from_be_bytes(number)
                } else {
                    u16::from_le_bytes(number)
                };
                self.hex(number.into(), 4);
            }
            2 | 3 | 5 => {
                let (name, kind): (&[u8], &[u8]) = match opcode {
                    2 => (b"BRA ", b"\nT jump "),
                    3 => (b"JSR ", b"\nT call "),
                    _ => (b"LDA ", b"\nT read "),
                };
                self.start(size, slot, name);
                let distance = 2 + 2 * i64::from(operand as i8);
                let target = here.wrapping_add_signed(distance);
                self.hex(target, if target >> 32 == 0 { 8 } else { 9 });
                self.put(kind);
                self.decimal(target);
            }
            4 => self.start(size, slot, b"RTS"),
            0x10 | 0x12 => {
                self.start(size, slot, if opcode == 0x10 { b"LDV R" } else { b"LDW R" });
                self.decimal(operand.into());
            }
            0x20 if extended => {
                self.start(size, slot, b"MUL R");
                self.decimal(operand.into());
            }
            0xee => {
                self.start(19, false, b"BAD");
            }
            _ => {
                self.put(if opcode == 0x3f {
                    b"I 2 undefined"
                } else {
                    b"I 2 unknown"
                });
                if slot {
                    self.put(b",slot");
                }
            }
        }
        self.put(b"\n");
        size
    }
}

#[panic_handler]
fn panic(_: &core::panic::PanicInfo<'_>) -> ! {
    core::arch::wasm32::unreachable()
}
