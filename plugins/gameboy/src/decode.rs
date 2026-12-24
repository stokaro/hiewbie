//! Instructions of the Sharp SM83, the processor of the Game Boy and the Game
//! Boy Color. Both have the same instructions.
//!
//! The opcodes come from the tables of Pan Docs (gbdev.io). The code splits an
//! opcode into the fields that these tables show: bits 6 and 7 select a block,
//! bits 3 to 5 a row and bits 0 to 2 a column.

use hiewbie_decoder_guest::{Code, Instruction, Kind, Role};

/// The operand that three bits select. The sixth is the byte at HL.
const R8: [&str; 8] = ["B", "C", "D", "E", "H", "L", "", "A"];
const R16: [&str; 4] = ["BC", "DE", "HL", "SP"];
const STACK: [&str; 4] = ["BC", "DE", "HL", "AF"];
const CONDITIONS: [&str; 4] = ["NZ", "Z", "NC", "C"];
/// The operations on A. The first four name A as an operand.
const ARITHMETIC: [&str; 8] = ["ADD", "ADC", "SUB", "SBC", "AND", "XOR", "OR", "CP"];
const ON_A: [&str; 8] = ["RLCA", "RRCA", "RLA", "RRA", "DAA", "CPL", "SCF", "CCF"];
const SHIFTS: [&str; 8] = ["RLC", "RRC", "RL", "RR", "SLA", "SRA", "SWAP", "SRL"];
/// The page of `LDH`.
const HIGH: u16 = 0xff00;

/// The length of an instruction, or `None` for an opcode without one.
const fn length(opcode: u8) -> Option<usize> {
    Some(match opcode {
        0xd3 | 0xdb | 0xdd | 0xe3 | 0xe4 | 0xeb | 0xec | 0xed | 0xf4 | 0xfc | 0xfd => return None,
        0x01 | 0x11 | 0x21 | 0x31 | 0x08 | 0xc2 | 0xc3 | 0xc4 | 0xca | 0xcc | 0xcd | 0xd2
        | 0xd4 | 0xda | 0xdc | 0xea | 0xfa => 3,
        // STOP takes a second byte, which assemblers write as 0.
        0x10 | 0x18 | 0x20 | 0x28 | 0x30 | 0x38 | 0xcb | 0xe0 | 0xf0 | 0xe8 | 0xf8 => 2,
        // LD r,n and the operations of A with a byte.
        _ if opcode & 0xc7 == 0x06 || opcode & 0xc7 == 0xc6 => 2,
        _ => 1,
    })
}

/// Decode the instruction at the start of `code`.
pub fn decode(code: &Code<'_>, out: &mut Instruction) {
    let Some(&opcode) = code.bytes.first() else {
        return out.truncated(0);
    };
    let Some(length) = length(opcode) else {
        out.undefined(1);
        return out.reason("stops the CPU");
    };
    let Some(operand) = code.bytes.get(1..length) else {
        return out.truncated(code.bytes.len());
    };
    let byte = operand.first().copied().unwrap_or_default();
    let word = u16::from_le_bytes([byte, operand.get(1).copied().unwrap_or_default()]);
    // The program counter wraps at 64 KiB.
    let next = (code.address as u16).wrapping_add(length as u16);

    let row = usize::from(opcode >> 3 & 7);
    let column = usize::from(opcode & 7);
    let pair = row >> 1;
    let mut start = |name| out.start(length, name);
    match opcode {
        0x00 => start("NOP"),
        0x10 => {
            start("STOP");
            if byte != 0 {
                immediate(byte.into(), 2, out);
            }
        }
        0x76 => start("HALT"),
        0xc9 => start("RET"),
        0xd9 => start("RETI"),
        0xf3 => start("DI"),
        0xfb => start("EI"),
        0x08 => {
            start("LD");
            memory(word, Kind::Write, out);
            out.register("SP");
        }
        0x18 => {
            start("JR");
            to(Kind::Jump, relative(next, byte), out);
        }
        0x20 | 0x28 | 0x30 | 0x38 => {
            start("JR");
            condition(row, out);
            to(Kind::Branch, relative(next, byte), out);
        }
        0x01 | 0x11 | 0x21 | 0x31 => {
            start("LD");
            out.register(name(&R16, pair));
            immediate(word, 4, out);
        }
        0x09 | 0x19 | 0x29 | 0x39 => {
            start("ADD");
            out.register("HL");
            out.register(name(&R16, pair));
        }
        0x02 | 0x12 | 0x22 | 0x32 => {
            start("LD");
            through(pair, out);
            out.register("A");
        }
        0x0a | 0x1a | 0x2a | 0x3a => {
            start("LD");
            out.register("A");
            through(pair, out);
        }
        0x03 | 0x13 | 0x23 | 0x33 => {
            start("INC");
            out.register(name(&R16, pair));
        }
        0x0b | 0x1b | 0x2b | 0x3b => {
            start("DEC");
            out.register(name(&R16, pair));
        }
        0x04..=0x3f => match column {
            4 => {
                start("INC");
                r8(row, out);
            }
            5 => {
                start("DEC");
                r8(row, out);
            }
            6 => {
                start("LD");
                r8(row, out);
                immediate(byte.into(), 2, out);
            }
            _ => start(name(&ON_A, row)),
        },
        0x40..=0x7f => {
            start("LD");
            r8(row, out);
            r8(column, out);
        }
        0x80..=0xbf => {
            start(name(&ARITHMETIC, row));
            accumulator(row, out);
            r8(column, out);
        }
        0xcb => prefixed(byte, out),
        0xc0 | 0xc8 | 0xd0 | 0xd8 => {
            start("RET");
            condition(row, out);
        }
        0xc1 | 0xd1 | 0xe1 | 0xf1 => {
            start("POP");
            out.register(name(&STACK, pair));
        }
        0xc5 | 0xd5 | 0xe5 | 0xf5 => {
            start("PUSH");
            out.register(name(&STACK, pair));
        }
        0xc3 => {
            start("JP");
            to(Kind::Jump, word, out);
        }
        0xc2 | 0xca | 0xd2 | 0xda => {
            start("JP");
            condition(row, out);
            to(Kind::Branch, word, out);
        }
        0xcd => {
            start("CALL");
            to(Kind::Call, word, out);
        }
        0xc4 | 0xcc | 0xd4 | 0xdc => {
            start("CALL");
            condition(row, out);
            to(Kind::Call, word, out);
        }
        // The destination is in HL, which is not known.
        0xe9 => {
            start("JP");
            indirect("HL", "", out);
        }
        0xe0 => {
            start("LDH");
            memory(HIGH | u16::from(byte), Kind::Write, out);
            out.register("A");
        }
        0xf0 => {
            start("LDH");
            out.register("A");
            memory(HIGH | u16::from(byte), Kind::Read, out);
        }
        0xe2 => {
            start("LDH");
            indirect("C", "", out);
            out.register("A");
        }
        0xf2 => {
            start("LDH");
            out.register("A");
            indirect("C", "", out);
        }
        0xea => {
            start("LD");
            memory(word, Kind::Write, out);
            out.register("A");
        }
        0xfa => {
            start("LD");
            out.register("A");
            memory(word, Kind::Read, out);
        }
        0xe8 => {
            start("ADD");
            out.register("SP");
            out.separate();
            out.part(Role::Immediate, |out| distance(byte, "", out));
        }
        0xf8 => {
            start("LD");
            out.register("HL");
            out.register("SP");
            out.part(Role::Immediate, |out| distance(byte, "+", out));
        }
        0xf9 => {
            start("LD");
            out.register("SP");
            out.register("HL");
        }
        _ if column == 6 => {
            start(name(&ARITHMETIC, row));
            accumulator(row, out);
            immediate(byte.into(), 2, out);
        }
        // Only column 7 is left. RST has its address in the opcode.
        _ => {
            start("RST");
            let address = u16::from(opcode & 0x38);
            out.separate();
            out.part(Role::Address, |out| number(address, 2, out));
            out.target(Kind::Call, address.into());
        }
    }
}

/// The instructions behind the byte CB.
fn prefixed(opcode: u8, out: &mut Instruction) {
    const LENGTH: usize = 2;
    let row = usize::from(opcode >> 3 & 7);
    let operation = match opcode >> 6 {
        0 => name(&SHIFTS, row),
        1 => "BIT",
        2 => "RES",
        _ => "SET",
    };
    out.start(LENGTH, operation);
    if opcode >> 6 != 0 {
        out.decimal(row as i64);
    }
    r8(usize::from(opcode & 7), out);
}

fn name<const N: usize>(names: &[&'static str; N], index: usize) -> &'static str {
    names.get(index).copied().unwrap_or_default()
}

fn relative(next: u16, distance: u8) -> u16 {
    next.wrapping_add_signed((distance as i8).into())
}

/// A register or `(HL)`.
fn r8(index: usize, out: &mut Instruction) {
    match name(&R8, index) {
        "" => indirect("HL", "", out),
        register => out.register(register),
    }
}

/// `(BC)`, `(DE)`, `(HL+)` or `(HL-)`.
fn through(pair: usize, out: &mut Instruction) {
    match pair {
        2 => indirect("HL", "+", out),
        3 => indirect("HL", "-", out),
        _ => indirect(name(&R16, pair), "", out),
    }
}

fn indirect(register: &str, after: &str, out: &mut Instruction) {
    out.separate();
    out.push("(");
    out.part(Role::Register, |out| out.push(register));
    out.push(after);
    out.push(")");
}

/// The operand A of the operations that name it.
fn accumulator(operation: usize, out: &mut Instruction) {
    if operation < 4 {
        out.register("A");
    }
}

/// The condition of rows 4 to 7 of block 0 and of rows 0 to 3 of block 3.
fn condition(row: usize, out: &mut Instruction) {
    out.word(name(&CONDITIONS, row & 3));
}

fn immediate(value: u16, digits: u32, out: &mut Instruction) {
    out.separate();
    out.part(Role::Immediate, |out| number(value, digits, out));
}

fn to(kind: Kind, address: u16, out: &mut Instruction) {
    out.separate();
    out.part(Role::Address, |out| number(address, 4, out));
    out.target(kind, address.into());
}

fn memory(address: u16, kind: Kind, out: &mut Instruction) {
    out.separate();
    out.push("(");
    out.part(Role::Address, |out| number(address, 4, out));
    out.push(")");
    out.target(kind, address.into());
}

/// A signed byte with its sign, or with `plus` when it is not negative.
fn distance(value: u8, plus: &str, out: &mut Instruction) {
    let value = value as i8;
    out.push(if value < 0 { "-" } else { plus });
    number(value.unsigned_abs().into(), 2, out);
}

/// `$` and all digits of a number.
fn number(value: u16, digits: u32, out: &mut Instruction) {
    const DIGITS: &str = "0123456789ABCDEF";
    out.push("$");
    for digit in (0..digits).rev() {
        let digit = usize::from(value >> (4 * digit) & 15);
        out.push(DIGITS.get(digit..=digit).unwrap_or_default());
    }
}
