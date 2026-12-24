//! Instructions of the WDC 65C816 in the syntax of its data sheet.
//!
//! The opcodes that the 65C02 has too come from the tables of the `mos6502`
//! plugin, and the others from the W65C816S data sheet.

use hiewbie_decoder_guest::{Code, Instruction, Kind};
use hiewbie_mos6502_decoder::{Mode as Mos, common_with_65816, write};

use super::widths::{Flag, width};
use super::{address, immediate, register};

/// How an instruction writes its operand.
#[derive(Clone, Copy)]
enum Mode {
    /// As on the 65C02.
    Mos(Mos),
    /// `#$12`, or `#$1234` when the flag makes the register 16 bits wide.
    Sized(Flag),
    /// `#$12`
    Byte,
    /// `$123456`
    Long,
    /// `$123456,X`
    LongX,
    /// `[$12]`
    DirectLong,
    /// `[$12],Y`
    DirectLongY,
    /// `[$1234]`
    AbsoluteLong,
    /// `$12,S`
    Stack,
    /// `($12,S),Y`
    StackY,
    /// The 16-bit distance of BRL and PER.
    RelativeLong,
    /// `#$12,#$34`: the source and the destination bank of MVN and MVP.
    Banks,
}

/// Every opcode has an instruction.
fn instruction(opcode: u8) -> (&'static str, Mode) {
    const IMPLIED: Mode = Mode::Mos(Mos::Implied);
    if let Some(op) = common_with_65816(opcode) {
        let mode = match (op.name, op.mode) {
            ("LDX" | "LDY" | "CPX" | "CPY", Mos::Immediate) => Mode::Sized(Flag::X),
            (_, Mos::Immediate) => Mode::Sized(Flag::M),
            // The data sheet gives BRK a second byte, as COP has.
            ("BRK", _) => Mode::Byte,
            (_, mode) => Mode::Mos(mode),
        };
        return (op.name, mode);
    }
    match opcode {
        0x02 => ("COP", Mode::Byte),
        0x0b => ("PHD", IMPLIED),
        0x1b => ("TCS", IMPLIED),
        0x22 => ("JSL", Mode::Long),
        0x2b => ("PLD", IMPLIED),
        0x3b => ("TSC", IMPLIED),
        // Reserved for later processors. It does nothing.
        0x42 => ("WDM", Mode::Byte),
        0x44 => ("MVP", Mode::Banks),
        0x4b => ("PHK", IMPLIED),
        0x54 => ("MVN", Mode::Banks),
        0x5b => ("TCD", IMPLIED),
        0x5c => ("JML", Mode::Long),
        0x62 => ("PER", Mode::RelativeLong),
        0x6b => ("RTL", IMPLIED),
        0x7b => ("TDC", IMPLIED),
        0x82 => ("BRL", Mode::RelativeLong),
        0x8b => ("PHB", IMPLIED),
        0x9b => ("TXY", IMPLIED),
        0xab => ("PLB", IMPLIED),
        0xbb => ("TYX", IMPLIED),
        0xc2 => ("REP", Mode::Byte),
        0xd4 => ("PEI", Mode::Mos(Mos::ZeroPageIndirect)),
        0xdc => ("JML", Mode::AbsoluteLong),
        0xe2 => ("SEP", Mode::Byte),
        0xeb => ("XBA", IMPLIED),
        0xf4 => ("PEA", Mode::Mos(Mos::Absolute)),
        0xfb => ("XCE", IMPLIED),
        0xfc => ("JSR", Mode::Mos(Mos::AbsoluteIndexedIndirect)),
        // The columns 3, 7 and F, where the 65C02 has its bit instructions.
        _ => {
            const NAMES: [&str; 8] = ["ORA", "AND", "EOR", "ADC", "STA", "LDA", "CMP", "SBC"];
            let name = NAMES.get(usize::from(opcode >> 5)).copied();
            let mode = match opcode & 0x1f {
                0x03 => Mode::Stack,
                0x07 => Mode::DirectLong,
                0x0f => Mode::Long,
                0x13 => Mode::StackY,
                0x17 => Mode::DirectLongY,
                _ => Mode::LongX,
            };
            (name.unwrap_or_default(), mode)
        }
    }
}

/// Decode the instruction at the start of `code`. The profile has the widths
/// that M and X select where the code in front does not say them.
pub fn decode(code: &Code<'_>, out: &mut Instruction) {
    let Some(&opcode) = code.bytes.first() else {
        return out.truncated(0);
    };
    let (name, mode) = instruction(opcode);
    let sized = match mode {
        Mode::Sized(flag) => Some(width(flag, code.before, code.profile)),
        _ => None,
    };
    let length = match mode {
        Mode::Mos(mode) => mode.length(),
        Mode::Sized(_) => 2 + usize::from(sized.is_some_and(|width| width.wide)),
        Mode::Byte | Mode::DirectLong | Mode::DirectLongY | Mode::Stack | Mode::StackY => 2,
        Mode::AbsoluteLong | Mode::RelativeLong | Mode::Banks => 3,
        Mode::Long | Mode::LongX => 4,
    };
    let Some(operand) = code.bytes.get(1..length) else {
        return out.truncated(code.bytes.len());
    };
    out.start(length, name);
    let byte = |at: usize| u32::from(operand.get(at).copied().unwrap_or_default());
    let word = byte(1) << 8 | byte(0);
    let long = byte(2) << 16 | word;
    if let Mode::Mos(mode) = mode {
        if mode != Mos::Relative {
            write(mode, operand, 0, out);
        }
    } else {
        out.separate();
    }
    match mode {
        Mode::Mos(Mos::Relative) => {
            let distance = byte(0) as u8 as i8;
            let kind = match name {
                "BRA" => Kind::Jump,
                _ => Kind::Branch,
            };
            out.separate();
            branch(Some(kind), code, length, distance.into(), out);
        }
        Mode::Mos(Mos::Absolute) => match name {
            "JSR" => out.target(Kind::Call, in_program_bank(code, word)),
            "JMP" => out.target(Kind::Jump, in_program_bank(code, word)),
            // The data bank is in a register, so the address is not known.
            _ => {}
        },
        Mode::Mos(_) => {}
        Mode::Sized(_) => {
            let digits = if length == 3 { 4 } else { 2 };
            immediate(word, digits, out);
        }
        Mode::Byte => immediate(word, 2, out),
        Mode::Long => {
            address(long, 6, out);
            let kind = match name {
                "JSL" => Kind::Call,
                "JML" => Kind::Jump,
                "STA" => Kind::Write,
                _ => Kind::Read,
            };
            out.target(kind, long.into());
        }
        Mode::LongX => {
            address(long, 6, out);
            out.push(",");
            register("X", out);
        }
        Mode::DirectLong | Mode::DirectLongY | Mode::AbsoluteLong => {
            let digits = 2 * operand.len() as u32;
            out.push("[");
            address(word, digits, out);
            out.push("]");
            if matches!(mode, Mode::DirectLongY) {
                out.push(",");
                register("Y", out);
            }
        }
        Mode::Stack => {
            address(word, 2, out);
            out.push(",");
            register("S", out);
        }
        Mode::StackY => {
            out.push("(");
            address(word, 2, out);
            out.push(",");
            register("S", out);
            out.push("),");
            register("Y", out);
        }
        Mode::RelativeLong => {
            // PER pushes the address and does not go there.
            let kind = (name == "BRL").then_some(Kind::Jump);
            branch(kind, code, length, word as u16 as i16, out);
        }
        Mode::Banks => {
            // The destination is the first byte.
            immediate(byte(1), 2, out);
            out.separate();
            immediate(byte(0), 2, out);
        }
    }
    if let Some(width) = sized {
        out.push(" ; ");
        out.push(width.note());
    }
}

/// The address behind the instruction and a distance. The program counter
/// wraps at the end of its bank.
fn branch(
    kind: Option<Kind>,
    code: &Code<'_>,
    length: usize,
    distance: i16,
    out: &mut Instruction,
) {
    let to = (code.address as u16)
        .wrapping_add(length as u16)
        .wrapping_add_signed(distance);
    address(to.into(), 4, out);
    if let Some(kind) = kind {
        out.target(kind, in_program_bank(code, to.into()));
    }
}

/// An address in the bank of the instruction.
fn in_program_bank(code: &Code<'_>, offset: u32) -> u64 {
    code.address & 0xff_0000 | u64::from(offset & 0xffff)
}
