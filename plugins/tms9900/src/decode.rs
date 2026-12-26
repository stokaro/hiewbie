//! The TMS9900 and the TMS9995 in the syntax of the assembler of Texas
//! Instruments, written from their data manuals.

use hiewbie_decoder_guest::{Code, Instruction, Kind, Role};

/// Decode the instruction at the start of `code`. The second profile is the
/// TMS9995. The high byte of a word comes first.
pub fn decode(code: &Code<'_>, out: &mut Instruction) {
    let mut reader = Reader {
        bytes: code.bytes,
        at: 0,
        address: code.address as u16,
    };
    let Some(op) = reader.word() else {
        return out.truncated(code.bytes.len());
    };
    let newer = code.profile == Some(1);
    match find(&mut reader, op, newer) {
        Ok(row) => row.write(reader.at, out),
        Err(Fail::Truncated) => out.truncated(code.bytes.len()),
        Err(Fail::Unknown) => out.unknown(2),
        Err(Fail::Undefined) => out.undefined(2),
    }
}

enum Fail {
    Truncated,
    /// The TMS9995 has the instruction and the TMS9900 does not.
    Unknown,
    /// No processor has it.
    Undefined,
}

/// The words of one instruction.
struct Reader<'a> {
    bytes: &'a [u8],
    at: usize,
    address: u16,
}

impl Reader<'_> {
    fn word(&mut self) -> Option<u16> {
        let bytes = self.bytes.get(self.at..)?.first_chunk()?;
        self.at += 2;
        Some(u16::from_be_bytes(*bytes))
    }

    fn operand(&mut self) -> Result<u16, Fail> {
        self.word().ok_or(Fail::Truncated)
    }

    /// The operand of the six bits `field`: two for the mode and four for the
    /// register.
    fn general(&mut self, field: u16, kind: Kind) -> Result<Operand, Fail> {
        let register = field & 15;
        Ok(match field >> 4 & 3 {
            0 => Operand::Register(register),
            1 => Operand::Indirect(register),
            // Register 0 cannot be an index, so its number means none.
            2 if register == 0 => Operand::Symbol(self.operand()?, kind),
            2 => Operand::Indexed(self.operand()?, register),
            _ => Operand::Increment(register),
        })
    }
}

#[derive(Clone, Copy)]
enum Operand {
    Register(u16),
    /// `*R1`
    Indirect(u16),
    /// `*R1+`
    Increment(u16),
    /// `@>1234`
    Symbol(u16, Kind),
    /// `@>1234(R1)`
    Indexed(u16, u16),
    /// `>1234`
    Number(u16),
    /// A small number: a count or a distance in bits.
    Count(i16),
    /// The target of a jump.
    Target(u16, Kind),
}

struct Row {
    name: &'static str,
    operands: [Option<Operand>; 2],
}

fn row(name: &'static str, operands: [Option<Operand>; 2]) -> Result<Row, Fail> {
    Ok(Row { name, operands })
}

fn find(reader: &mut Reader<'_>, op: u16, newer: bool) -> Result<Row, Fail> {
    let (source, target) = (op & 0x3f, op >> 6 & 0x3f);
    match op >> 12 {
        0x0 => control(reader, op, newer),
        0x1 => {
            let distance = i16::from(op as u8 as i8);
            let name = match op >> 8 & 15 {
                // The assembler has this name for a jump to the next word.
                0 if distance == 0 => return row("NOP", [None, None]),
                0 => "JMP",
                1 => "JLT",
                2 => "JLE",
                3 => "JEQ",
                4 => "JHE",
                5 => "JGT",
                6 => "JNE",
                7 => "JNC",
                8 => "JOC",
                9 => "JNO",
                10 => "JL",
                11 => "JH",
                12 => "JOP",
                13 => return row("SBO", [Some(Operand::Count(distance)), None]),
                14 => return row("SBZ", [Some(Operand::Count(distance)), None]),
                _ => return row("TB", [Some(Operand::Count(distance)), None]),
            };
            let kind = if name == "JMP" {
                Kind::Jump
            } else {
                Kind::Branch
            };
            let place = reader.address.wrapping_add(2);
            let to = place.wrapping_add_signed(2 * distance);
            row(name, [Some(Operand::Target(to, kind)), None])
        }
        0x2 | 0x3 => {
            let number = op >> 6 & 15;
            let name = match op >> 10 & 7 {
                0 => "COC",
                1 => "CZC",
                2 => "XOR",
                3 => "XOP",
                4 => "LDCR",
                5 => "STCR",
                6 => "MPY",
                _ => "DIV",
            };
            let kind = if name == "STCR" {
                Kind::Write
            } else {
                Kind::Read
            };
            let first = reader.general(source, kind)?;
            let second = match name {
                "XOP" => Operand::Count(number as i16),
                // Zero stands for all 16 bits.
                "LDCR" | "STCR" => Operand::Count(if number == 0 { 16 } else { number as i16 }),
                _ => Operand::Register(number),
            };
            row(name, [Some(first), Some(second)])
        }
        high => {
            let name = [
                "SZC", "SZCB", "S", "SB", "C", "CB", "A", "AB", "MOV", "MOVB", "SOC", "SOCB",
            ][usize::from(high - 4)];
            // A comparison only reads.
            let kind = if matches!(high, 8 | 9) {
                Kind::Read
            } else {
                Kind::Write
            };
            let first = reader.general(source, Kind::Read)?;
            let second = reader.general(target, kind)?;
            row(name, [Some(first), Some(second)])
        }
    }
}

/// The instructions whose first digit is 0.
fn control(reader: &mut Reader<'_>, op: u16, newer: bool) -> Result<Row, Fail> {
    let register = Operand::Register(op & 15);
    match op >> 8 {
        0x0 | 0x1 => {
            let name = match op {
                0x0080..=0x008f => "LST",
                0x0090..=0x009f => "LWP",
                0x0180..=0x01bf => "DIVS",
                0x01c0..=0x01ff => "MPYS",
                _ => return Err(Fail::Undefined),
            };
            if !newer {
                return Err(Fail::Unknown);
            }
            let operand = if op < 0x100 {
                register
            } else {
                reader.general(op & 0x3f, Kind::Read)?
            };
            row(name, [Some(operand), None])
        }
        0x2 | 0x3 => {
            // The TMS9900 ignores the bits that the instruction does not use, and
            // the TMS9995 has an interrupt for them.
            let unused = if op < 0x02e0 { 0x10 } else { 0x1f };
            if newer && op & unused != 0 {
                return Err(Fail::Undefined);
            }
            let name = match op >> 5 & 15 {
                0 => "LI",
                1 => "AI",
                2 => "ANDI",
                3 => "ORI",
                4 => "CI",
                5 => "STWP",
                6 => "STST",
                7 => "LWPI",
                8 => "LIMI",
                10 => "IDLE",
                11 => "RSET",
                12 => "RTWP",
                13 => "CKON",
                14 => "CKOF",
                15 => "LREX",
                _ => return Err(Fail::Undefined),
            };
            match op >> 5 & 15 {
                0..=4 => {
                    let value = Operand::Number(reader.operand()?);
                    row(name, [Some(register), Some(value)])
                }
                5 | 6 => row(name, [Some(register), None]),
                7 | 8 => row(name, [Some(Operand::Number(reader.operand()?)), None]),
                _ => row(name, [None, None]),
            }
        }
        0x4..=0x7 => {
            // `B *R11` returns from `BL`.
            if op == 0x045b {
                return row("RT", [None, None]);
            }
            let (name, kind) = match op >> 6 & 15 {
                // The two words there are the workspace and the program counter.
                0 => ("BLWP", Kind::Read),
                1 => ("B", Kind::Jump),
                2 => ("X", Kind::Read),
                3 => ("CLR", Kind::Write),
                4 => ("NEG", Kind::Write),
                5 => ("INV", Kind::Write),
                6 => ("INC", Kind::Write),
                7 => ("INCT", Kind::Write),
                8 => ("DEC", Kind::Write),
                9 => ("DECT", Kind::Write),
                10 => ("BL", Kind::Call),
                11 => ("SWPB", Kind::Write),
                12 => ("SETO", Kind::Write),
                13 => ("ABS", Kind::Write),
                _ => return Err(Fail::Undefined),
            };
            row(name, [Some(reader.general(op & 0x3f, kind)?), None])
        }
        0x8..=0xb => {
            let name = ["SRA", "SRL", "SLA", "SRC"][usize::from(op >> 8 & 3)];
            let count = match op >> 4 & 15 {
                // The count is in register 0.
                0 => Operand::Register(0),
                count => Operand::Count(count as i16),
            };
            row(name, [Some(register), Some(count)])
        }
        _ => Err(Fail::Undefined),
    }
}

impl Row {
    fn write(self, length: usize, out: &mut Instruction) {
        out.start(length, self.name);
        for operand in self.operands.into_iter().flatten() {
            out.separate();
            operand.write(out);
        }
    }
}

impl Operand {
    fn write(self, out: &mut Instruction) {
        match self {
            Self::Register(number) => register(out, number),
            Self::Indirect(number) => {
                out.push("*");
                register(out, number);
            }
            Self::Increment(number) => {
                out.push("*");
                register(out, number);
                out.push("+");
            }
            Self::Symbol(address, kind) => {
                out.push("@");
                number(out, Role::Address, address);
                out.target(kind, address.into());
            }
            Self::Indexed(address, index) => {
                out.push("@");
                number(out, Role::Immediate, address);
                out.push("(");
                register(out, index);
                out.push(")");
            }
            Self::Number(value) => number(out, Role::Immediate, value),
            Self::Count(value) => {
                out.part(Role::Immediate, |out| out.push_decimal(value.into()));
            }
            Self::Target(address, kind) => {
                number(out, Role::Address, address);
                out.target(kind, address.into());
            }
        }
    }
}

const REGISTERS: [&str; 16] = [
    "R0", "R1", "R2", "R3", "R4", "R5", "R6", "R7", "R8", "R9", "R10", "R11", "R12", "R13", "R14",
    "R15",
];
const DIGITS: [&str; 16] = [
    "0", "1", "2", "3", "4", "5", "6", "7", "8", "9", "A", "B", "C", "D", "E", "F",
];

fn register(out: &mut Instruction, number: u16) {
    out.part(Role::Register, |out| {
        out.push(REGISTERS[usize::from(number & 15)]);
    });
}

/// `>1234`, as Texas Instruments writes a hexadecimal number.
fn number(out: &mut Instruction, role: Role, value: u16) {
    out.part(role, |out| {
        out.push(">");
        for place in (0..4).rev() {
            out.push(DIGITS[usize::from(value >> (4 * place) & 15)]);
        }
    });
}
