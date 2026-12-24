//! The 8080 and the 8085 in the syntax of the Intel manuals.

use hiewbie_decoder_guest::{Code, Instruction, Kind};

use super::Operand::{Address, Byte, Digit, Number, Register};
use super::{Fields, Operand, Reader, Row, name};

/// `M` is the byte at `HL`.
const REGISTERS: [&str; 8] = ["B", "C", "D", "E", "H", "L", "M", "A"];
const MEMORY: usize = 6;
const PAIRS: [&str; 4] = ["B", "D", "H", "SP"];
const STACKED: [&str; 4] = ["B", "D", "H", "PSW"];
const RETURNS: [&str; 8] = ["RNZ", "RZ", "RNC", "RC", "RPO", "RPE", "RP", "RM"];
const JUMPS: [&str; 8] = ["JNZ", "JZ", "JNC", "JC", "JPO", "JPE", "JP", "JM"];
const CALLS: [&str; 8] = ["CNZ", "CZ", "CNC", "CC", "CPO", "CPE", "CP", "CM"];
const ARITHMETIC: [&str; 8] = ["ADD", "ADC", "SUB", "SBB", "ANA", "XRA", "ORA", "CMP"];
const IMMEDIATE: [&str; 8] = ["ADI", "ACI", "SUI", "SBI", "ANI", "XRI", "ORI", "CPI"];
const ACCUMULATOR: [&str; 8] = ["RLC", "RRC", "RAL", "RAR", "DAA", "CMA", "STC", "CMC"];
/// Where `RSTV` continues.
const OVERFLOW: u16 = 0x40;

/// Decode the instruction at the start of `code`. The profiles are the 8080,
/// the same with the undocumented instructions, the 8085 and the same.
pub fn decode(code: &Code<'_>, out: &mut Instruction) {
    let profile = code.profile.unwrap_or_default();
    let mut reader = Reader::new(code);
    match find(profile >= 2, &mut reader) {
        Some(row) => row.write(reader.at, profile % 2 == 1, out),
        None => out.truncated(code.bytes.len()),
    }
}

/// `None` when the bytes end inside the instruction.
fn find(i8085: bool, reader: &mut Reader<'_>) -> Option<Row> {
    let opcode = reader.byte()?;
    let Fields { x, y, z, p, q } = Fields::new(opcode);
    let register = |field| Register(name(&REGISTERS, field));
    let pair = Register(name(&PAIRS, p));
    Some(match (x, z) {
        (0, 0) if opcode == 0 => Row::new("NOP"),
        (0, 0) => return undocumented(i8085, opcode, reader),
        (0, 1) if q => Row::new("DAD").with(pair),
        (0, 1) => Row::new("LXI").with(pair).with(Number(reader.word()?)),
        (0, 2) => match (p, q) {
            (0 | 1, false) => Row::new("STAX").with(pair),
            (0 | 1, true) => Row::new("LDAX").with(pair),
            (2, false) => Row::new("SHLD").to(Kind::Write, reader.word()?, Address),
            (2, true) => Row::new("LHLD").to(Kind::Read, reader.word()?, Address),
            (_, false) => Row::new("STA").to(Kind::Write, reader.word()?, Address),
            (_, true) => Row::new("LDA").to(Kind::Read, reader.word()?, Address),
        },
        (0, 3) => Row::new(if q { "DCX" } else { "INX" }).with(pair),
        (0, 4) => Row::new("INR").with(register(y)),
        (0, 5) => Row::new("DCR").with(register(y)),
        (0, 6) => Row::new("MVI").with(register(y)).with(Byte(reader.byte()?)),
        (0, _) => Row::new(name(&ACCUMULATOR, y)),
        (1, MEMORY) if y == MEMORY => Row::new("HLT"),
        (1, _) => Row::new("MOV").with(register(y)).with(register(z)),
        (2, _) => Row::new(name(&ARITHMETIC, y)).with(register(z)),
        (_, 0) => Row::new(name(&RETURNS, y)),
        (_, 1) => match (p, q) {
            (_, false) => Row::new("POP").with(stacked(p)),
            (0, true) => Row::new("RET"),
            (1, true) => return undocumented(i8085, opcode, reader),
            (2, true) => Row::new("PCHL"),
            (_, true) => Row::new("SPHL"),
        },
        (_, 2) => Row::new(name(&JUMPS, y)).code(Kind::Branch, reader.word()?),
        (_, 3) => match y {
            0 => Row::new("JMP").code(Kind::Jump, reader.word()?),
            2 => Row::new("OUT").with(Byte(reader.byte()?)),
            3 => Row::new("IN").with(Byte(reader.byte()?)),
            4 => Row::new("XTHL"),
            5 => Row::new("XCHG"),
            6 => Row::new("DI"),
            7 => Row::new("EI"),
            _ => return undocumented(i8085, opcode, reader),
        },
        (_, 4) => Row::new(name(&CALLS, y)).code(Kind::Call, reader.word()?),
        (_, 5) => match (p, q) {
            (_, false) => Row::new("PUSH").with(stacked(p)),
            (0, true) => Row::new("CALL").code(Kind::Call, reader.word()?),
            _ => return undocumented(i8085, opcode, reader),
        },
        (_, 6) => Row::new(name(&IMMEDIATE, y)).with(Byte(reader.byte()?)),
        (_, _) => {
            let mut row = Row::new("RST").with(Digit(y as u8));
            row.target = Some((Kind::Call, (opcode & 0x38).into()));
            row
        }
    })
}

fn stacked(field: usize) -> Operand {
    Register(name(&STACKED, field))
}

/// The opcodes that the 8080 manual leaves out. The 8080 has a second opcode for
/// other instructions there. The 8085 has two documented instructions and ten
/// others, whose comments say what they do. V and K are flags that the manual
/// leaves out too.
fn undocumented(i8085: bool, opcode: u8, reader: &mut Reader<'_>) -> Option<Row> {
    let row = if i8085 {
        match opcode {
            0x20 => return Some(Row::new("RIM")),
            0x30 => return Some(Row::new("SIM")),
            0x08 => Row::new("DSUB").does("HL=HL-BC"),
            0x10 => Row::new("ARHL").does("HL=HL/2 signed"),
            0x18 => Row::new("RDEL").does("rotate CY:DE left"),
            0x28 => Row::new("LDHI").with(Byte(reader.byte()?)).does("DE=HL+n"),
            0x38 => Row::new("LDSI").with(Byte(reader.byte()?)).does("DE=SP+n"),
            0xcb => {
                let mut row = Row::new("RSTV").does("call 0040h if V=1");
                row.target = Some((Kind::Call, OVERFLOW));
                row
            }
            0xd9 => Row::new("SHLX").does("(DE)=HL"),
            0xdd => Row::new("JNK")
                .code(Kind::Branch, reader.word()?)
                .does("if K=0"),
            0xed => Row::new("LHLX").does("HL=(DE)"),
            _ => Row::new("JK")
                .code(Kind::Branch, reader.word()?)
                .does("if K=1"),
        }
    } else {
        match opcode {
            0xcb => Row::new("JMP").code(Kind::Jump, reader.word()?),
            0xd9 => Row::new("RET"),
            0xdd | 0xed | 0xfd => Row::new("CALL").code(Kind::Call, reader.word()?),
            _ => Row::new("NOP"),
        }
    };
    Some(row.undocumented())
}
