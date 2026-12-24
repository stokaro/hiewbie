//! The 8051 and the 8052 in the syntax of the Intel MCS-51 manual.

use hiewbie_decoder_guest::{Code, Instruction, Kind, Role};

// The path also holds where another crate includes this file.
#[path = "names.rs"]
mod names;

use names::Chip;

/// Decode the instruction at the start of `code`. The second profile has the
/// registers of the 8052.
pub fn decode(code: &Code<'_>, out: &mut Instruction) {
    let mut reader = Reader {
        bytes: code.bytes,
        at: 0,
        address: code.address as u16,
    };
    match find(&mut reader) {
        Some(Found::Row(row)) => row.write(reader.at, Chip::of(code.profile), out),
        Some(Found::Reserved) => {
            out.undefined(reader.at);
            out.reason("reserved");
        }
        None => out.truncated(code.bytes.len()),
    }
}

/// The bytes of one instruction, from its opcode on.
struct Reader<'a> {
    bytes: &'a [u8],
    at: usize,
    /// The address of the opcode. Code memory has 64 KiB.
    address: u16,
}

impl Reader<'_> {
    fn byte(&mut self) -> Option<u8> {
        let byte = self.bytes.get(self.at).copied()?;
        self.at += 1;
        Some(byte)
    }

    /// A 16-bit operand. Its high byte comes first.
    fn word(&mut self) -> Option<u16> {
        Some(u16::from_be_bytes([self.byte()?, self.byte()?]))
    }

    /// The address behind the bytes read so far.
    fn next(&self) -> u16 {
        self.address.wrapping_add(self.at as u16)
    }

    /// The target of a distance, which is the last byte of the instruction.
    fn relative(&mut self) -> Option<u16> {
        let distance = self.byte()? as i8;
        Some(self.next().wrapping_add_signed(distance.into()))
    }

    /// The target of `AJMP` and `ACALL`: 11 bits in the 2 KiB block of the
    /// next instruction. The opcode has the upper three of them.
    fn within_block(&mut self, opcode: u8) -> Option<u16> {
        let low = self.byte()?;
        Some(self.next() & 0xf800 | u16::from(opcode >> 5) << 8 | u16::from(low))
    }
}

#[derive(Clone, Copy)]
enum Operand {
    /// `A`, `C`, `AB`, `DPTR` or `R0` to `R7`.
    Register(&'static str),
    /// `@R0`, `@R1` or `@DPTR`.
    Indirect(&'static str),
    /// `@A+DPTR` or `@A+PC`.
    Indexed(&'static str),
    /// `#12h`
    Byte(u8),
    /// `#1234h`
    Word(u16),
    /// An address in the internal RAM or a special function register.
    Direct(u8),
    /// One of the 256 bits that have an address.
    Bit(u8),
    /// `/bit`, the complement of a bit.
    NotBit(u8),
    /// An address in code memory.
    Code(u16),
}

const A: Operand = Operand::Register("A");
const C: Operand = Operand::Register("C");
const AB: Operand = Operand::Register("AB");
const DPTR: Operand = Operand::Register("DPTR");
const AT_DPTR: Operand = Operand::Indirect("DPTR");
const INDIRECT: [&str; 2] = ["R0", "R1"];
const REGISTERS: [&str; 8] = ["R0", "R1", "R2", "R3", "R4", "R5", "R6", "R7"];

/// An instruction before it is written.
struct Row {
    name: &'static str,
    operands: [Option<Operand>; 3],
    target: Option<(Kind, u16)>,
}

impl Row {
    const fn new(name: &'static str) -> Self {
        Self {
            name,
            operands: [None; 3],
            target: None,
        }
    }

    fn with(mut self, operand: Operand) -> Self {
        if let Some(free) = self.operands.iter_mut().find(|place| place.is_none()) {
            *free = Some(operand);
        }
        self
    }

    /// The code address that the instruction continues at, as its last operand.
    fn to(mut self, kind: Kind, address: u16) -> Self {
        self.target = Some((kind, address));
        self.with(Operand::Code(address))
    }

    fn write(self, length: usize, chip: Chip, out: &mut Instruction) {
        out.start(length, self.name);
        for operand in self.operands.into_iter().flatten() {
            operand.write(chip, out);
        }
        if let Some((kind, address)) = self.target {
            out.target(kind, address.into());
        }
    }
}

/// What the bytes are.
enum Found {
    Row(Row),
    /// A5h, the one opcode that the manual reserves.
    Reserved,
}

/// The operand that the low four bits of an opcode choose, from 4 on: an
/// immediate byte, a direct address, `@R0`, `@R1` and `R0` to `R7`.
fn source(column: u8, reader: &mut Reader<'_>) -> Option<Operand> {
    Some(match column {
        4 => Operand::Byte(reader.byte()?),
        5 => Operand::Direct(reader.byte()?),
        6 | 7 => Operand::Indirect(name(&INDIRECT, column - 6)),
        _ => Operand::Register(name(&REGISTERS, column.wrapping_sub(8))),
    })
}

/// The same for an operand that the instruction changes, where 4 is `A`.
fn place(column: u8, reader: &mut Reader<'_>) -> Option<Operand> {
    if column == 4 {
        Some(A)
    } else {
        source(column, reader)
    }
}

/// The entry of a table for a field, which always has one.
fn name(names: &[&'static str], field: u8) -> &'static str {
    names.get(usize::from(field)).copied().unwrap_or_default()
}

/// `None` when the bytes end inside the instruction.
fn find(reader: &mut Reader<'_>) -> Option<Found> {
    let opcode = reader.byte()?;
    let column = opcode & 0x0f;
    let row = match opcode {
        0x00 => Row::new("NOP"),
        _ if opcode & 0x1f == 0x01 => Row::new("AJMP").to(Kind::Jump, reader.within_block(opcode)?),
        _ if opcode & 0x1f == 0x11 => {
            Row::new("ACALL").to(Kind::Call, reader.within_block(opcode)?)
        }
        0x02 => Row::new("LJMP").to(Kind::Jump, reader.word()?),
        0x12 => Row::new("LCALL").to(Kind::Call, reader.word()?),
        0x80 => Row::new("SJMP").to(Kind::Jump, reader.relative()?),
        0x73 => Row::new("JMP").with(Operand::Indexed("DPTR")),
        0x22 => Row::new("RET"),
        0x32 => Row::new("RETI"),
        0x40 => Row::new("JC").to(Kind::Branch, reader.relative()?),
        0x50 => Row::new("JNC").to(Kind::Branch, reader.relative()?),
        0x60 => Row::new("JZ").to(Kind::Branch, reader.relative()?),
        0x70 => Row::new("JNZ").to(Kind::Branch, reader.relative()?),
        0x10 | 0x20 | 0x30 => {
            let name = match opcode {
                0x10 => "JBC",
                0x20 => "JB",
                _ => "JNB",
            };
            Row::new(name)
                .with(Operand::Bit(reader.byte()?))
                .to(Kind::Branch, reader.relative()?)
        }
        0xb4..=0xbf => {
            let (first, second) = match column {
                4 | 5 => (A, source(column, reader)?),
                _ => (place(column, reader)?, Operand::Byte(reader.byte()?)),
            };
            Row::new("CJNE")
                .with(first)
                .with(second)
                .to(Kind::Branch, reader.relative()?)
        }
        0xd5 | 0xd8..=0xdf => Row::new("DJNZ")
            .with(place(column, reader)?)
            .to(Kind::Branch, reader.relative()?),
        0x03 => Row::new("RR").with(A),
        0x13 => Row::new("RRC").with(A),
        0x23 => Row::new("RL").with(A),
        0x33 => Row::new("RLC").with(A),
        0xc4 => Row::new("SWAP").with(A),
        0xd4 => Row::new("DA").with(A),
        0xe4 => Row::new("CLR").with(A),
        0xf4 => Row::new("CPL").with(A),
        0x84 => Row::new("DIV").with(AB),
        0xa4 => Row::new("MUL").with(AB),
        0x04..=0x0f => Row::new("INC").with(place(column, reader)?),
        0x14..=0x1f => Row::new("DEC").with(place(column, reader)?),
        0xa3 => Row::new("INC").with(DPTR),
        0x24..=0x2f => Row::new("ADD").with(A).with(source(column, reader)?),
        0x34..=0x3f => Row::new("ADDC").with(A).with(source(column, reader)?),
        0x94..=0x9f => Row::new("SUBB").with(A).with(source(column, reader)?),
        0x44..=0x4f => Row::new("ORL").with(A).with(source(column, reader)?),
        0x54..=0x5f => Row::new("ANL").with(A).with(source(column, reader)?),
        0x64..=0x6f => Row::new("XRL").with(A).with(source(column, reader)?),
        0x42 | 0x43 | 0x52 | 0x53 | 0x62 | 0x63 => {
            let name = match opcode >> 4 {
                4 => "ORL",
                5 => "ANL",
                _ => "XRL",
            };
            let row = Row::new(name).with(Operand::Direct(reader.byte()?));
            match column {
                2 => row.with(A),
                _ => row.with(Operand::Byte(reader.byte()?)),
            }
        }
        0x72 => Row::new("ORL").with(C).with(Operand::Bit(reader.byte()?)),
        0x82 => Row::new("ANL").with(C).with(Operand::Bit(reader.byte()?)),
        0xa0 => Row::new("ORL")
            .with(C)
            .with(Operand::NotBit(reader.byte()?)),
        0xb0 => Row::new("ANL")
            .with(C)
            .with(Operand::NotBit(reader.byte()?)),
        0xa2 => Row::new("MOV").with(C).with(Operand::Bit(reader.byte()?)),
        0x92 => Row::new("MOV").with(Operand::Bit(reader.byte()?)).with(C),
        0xb2 => Row::new("CPL").with(Operand::Bit(reader.byte()?)),
        0xc2 => Row::new("CLR").with(Operand::Bit(reader.byte()?)),
        0xd2 => Row::new("SETB").with(Operand::Bit(reader.byte()?)),
        0xb3 => Row::new("CPL").with(C),
        0xc3 => Row::new("CLR").with(C),
        0xd3 => Row::new("SETB").with(C),
        0x74..=0x7f => Row::new("MOV")
            .with(place(column, reader)?)
            .with(Operand::Byte(reader.byte()?)),
        // The source comes first in the bytes.
        0x85 => {
            let from = Operand::Direct(reader.byte()?);
            let to = Operand::Direct(reader.byte()?);
            Row::new("MOV").with(to).with(from)
        }
        0x86..=0x8f => Row::new("MOV")
            .with(Operand::Direct(reader.byte()?))
            .with(source(column, reader)?),
        0x90 => Row::new("MOV")
            .with(DPTR)
            .with(Operand::Word(reader.word()?)),
        0xa6..=0xaf => Row::new("MOV")
            .with(place(column, reader)?)
            .with(Operand::Direct(reader.byte()?)),
        0xe5..=0xef => Row::new("MOV").with(A).with(source(column, reader)?),
        0xf5..=0xff => Row::new("MOV").with(place(column, reader)?).with(A),
        0x83 => Row::new("MOVC").with(A).with(Operand::Indexed("PC")),
        0x93 => Row::new("MOVC").with(A).with(Operand::Indexed("DPTR")),
        0xe0 => Row::new("MOVX").with(A).with(AT_DPTR),
        0xe2 | 0xe3 => Row::new("MOVX")
            .with(A)
            .with(Operand::Indirect(name(&INDIRECT, column - 2))),
        0xf0 => Row::new("MOVX").with(AT_DPTR).with(A),
        0xf2 | 0xf3 => Row::new("MOVX")
            .with(Operand::Indirect(name(&INDIRECT, column - 2)))
            .with(A),
        0xc0 => Row::new("PUSH").with(Operand::Direct(reader.byte()?)),
        0xd0 => Row::new("POP").with(Operand::Direct(reader.byte()?)),
        0xc5..=0xcf => Row::new("XCH").with(A).with(source(column, reader)?),
        0xd6 | 0xd7 => Row::new("XCHD").with(A).with(source(column, reader)?),
        _ => return Some(Found::Reserved),
    };
    Some(Found::Row(row))
}

impl Operand {
    fn write(self, chip: Chip, out: &mut Instruction) {
        out.separate();
        match self {
            Self::Register(name) => register(name, out),
            Self::Indirect(name) => {
                out.push("@");
                register(name, out);
            }
            Self::Indexed(base) => {
                out.push("@");
                register("A", out);
                out.push("+");
                register(base, out);
            }
            Self::Byte(value) => out.part(Role::Immediate, |out| {
                out.push("#");
                number(value.into(), 2, out);
            }),
            Self::Word(value) => out.part(Role::Immediate, |out| {
                out.push("#");
                number(value, 4, out);
            }),
            Self::Direct(address) => match names::register(chip, address) {
                Some(name) => register(name, out),
                None => out.part(Role::Address, |out| number(address.into(), 2, out)),
            },
            Self::Bit(address) => bit(chip, address, out),
            Self::NotBit(address) => {
                out.push("/");
                bit(chip, address, out);
            }
            Self::Code(address) => out.part(Role::Address, |out| number(address, 4, out)),
        }
    }
}

/// A bit with an own name, or the byte and the number of the bit in it.
fn bit(chip: Chip, address: u8, out: &mut Instruction) {
    // The first 128 bits are those of the RAM from 20h on.
    let byte = if address < 0x80 {
        0x20 + (address >> 3)
    } else {
        address & 0xf8
    };
    if address >= 0x80
        && let Some(name) = names::bit(chip, address)
    {
        return register(name, out);
    }
    let number_in_byte = |out: &mut Instruction| {
        out.push(".");
        out.push_decimal((address & 7).into());
    };
    match names::register(chip, byte) {
        Some(name) => out.part(Role::Register, |out| {
            out.push(name);
            number_in_byte(out);
        }),
        None => out.part(Role::Address, |out| {
            number(byte.into(), 2, out);
            number_in_byte(out);
        }),
    }
}

fn register(name: &str, out: &mut Instruction) {
    out.part(Role::Register, |out| out.push(name));
}

/// All hexadecimal digits of a number and `h`. An assembler takes it for a name
/// without the `0` in front of a letter.
fn number(value: u16, digits: u32, out: &mut Instruction) {
    const DIGITS: &str = "0123456789ABCDEF";
    let digit = |place: u32| usize::from(value >> (4 * place) & 15);
    if digit(digits - 1) > 9 {
        out.push("0");
    }
    for place in (0..digits).rev() {
        let digit = digit(place);
        out.push(DIGITS.get(digit..=digit).unwrap_or_default());
    }
    out.push("h");
}
