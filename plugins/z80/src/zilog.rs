//! The Z80 in the syntax of its user manual, UM0080.

use hiewbie_decoder_guest::{Code, Instruction, Kind};

use super::{Fields, Operand, Reader, Row, name};

const REGISTERS: [&str; 8] = ["B", "C", "D", "E", "H", "L", "", "A"];
/// The register fields that stand for `H`, `L` and the byte at `HL`.
const H: usize = 4;
const L: usize = 5;
const MEMORY: usize = 6;
const PAIRS: [&str; 4] = ["BC", "DE", "HL", "SP"];
const STACKED: [&str; 4] = ["BC", "DE", "HL", "AF"];
const HL: usize = 2;
const CONDITIONS: [&str; 8] = ["NZ", "Z", "NC", "C", "PO", "PE", "P", "M"];
const ARITHMETIC: [&str; 8] = ["ADD", "ADC", "SUB", "SBC", "AND", "XOR", "OR", "CP"];
const ROTATIONS: [&str; 8] = ["RLC", "RRC", "RL", "RR", "SLA", "SRA", "SLL", "SRL"];
const SLL: usize = 6;
const ACCUMULATOR: [&str; 8] = ["RLCA", "RRCA", "RLA", "RRA", "DAA", "CPL", "SCF", "CCF"];

/// What the opcodes with `HL` use.
#[derive(Clone, Copy, Eq, PartialEq)]
enum Index {
    Hl,
    Ix,
    Iy,
}

impl Index {
    const fn pair(self) -> &'static str {
        match self {
            Self::Hl => "HL",
            Self::Ix => "IX",
            Self::Iy => "IY",
        }
    }

    const fn half(self, high: bool) -> &'static str {
        match (self, high) {
            (Self::Hl, true) => "H",
            (Self::Hl, false) => "L",
            (Self::Ix, true) => "IXH",
            (Self::Ix, false) => "IXL",
            (Self::Iy, true) => "IYH",
            (Self::Iy, false) => "IYL",
        }
    }
}

/// What the bytes are.
enum Found {
    Row(Row),
    /// No instruction, and why.
    Nothing(&'static str),
}

/// Decode the instruction at the start of `code`. The second profile has the
/// undocumented instructions.
pub fn decode(code: &Code<'_>, out: &mut Instruction) {
    let mut reader = Reader::new(code);
    match find(&mut reader) {
        Some(Found::Row(row)) => row.write(reader.at, code.profile == Some(1), out),
        Some(Found::Nothing(reason)) => {
            out.undefined(reader.at);
            out.reason(reason);
        }
        None => out.truncated(code.bytes.len()),
    }
}

/// `None` when the bytes end inside the instruction.
fn find(reader: &mut Reader<'_>) -> Option<Found> {
    let index = match reader.byte()? {
        0xcb => return bits(reader).map(Found::Row),
        0xed => return extended(reader),
        0xdd => Index::Ix,
        0xfd => Index::Iy,
        opcode => return main(opcode, reader, &mut Prefix::none()).map(Found::Row),
    };
    let opcode = reader.byte()?;
    if opcode == 0xcb {
        return indexed_bits(index, reader).map(Found::Row);
    }
    let mut prefix = Prefix { index, used: false };
    let row = main(opcode, reader, &mut prefix);
    if prefix.used {
        return row.map(Found::Row);
    }
    // The processor goes on with the next byte, which can be a prefix too.
    reader.at = 1;
    Some(Found::Nothing("prefix without effect"))
}

/// The register that a prefix puts in the place of `HL`.
struct Prefix {
    index: Index,
    /// The instruction has a place for it.
    used: bool,
}

impl Prefix {
    const fn none() -> Self {
        Self {
            index: Index::Hl,
            used: false,
        }
    }

    fn take(&mut self) -> Index {
        self.used = self.index != Index::Hl;
        self.index
    }

    fn pair(&mut self, field: usize) -> Operand {
        Operand::Register(match field {
            HL => self.take().pair(),
            _ => name(&PAIRS, field),
        })
    }

    /// The byte at `HL`, or at a distance from `IX` or `IY`.
    fn memory(&mut self, reader: &mut Reader<'_>) -> Option<Operand> {
        Some(match self.take() {
            Index::Hl => Operand::Pointer("HL"),
            index => Operand::Indexed(index.pair(), reader.byte()? as i8),
        })
    }

    /// The operand of a register field. The halves of `IX` and `IY` are
    /// undocumented.
    fn byte(&mut self, field: usize, reader: &mut Reader<'_>) -> Option<Operand> {
        Some(match field {
            MEMORY => self.memory(reader)?,
            H | L => Operand::Register(self.take().half(field == H)),
            _ => Operand::Register(name(&REGISTERS, field)),
        })
    }

    /// Whether a register field names a half of `IX` or `IY`.
    fn halved(&self, field: usize) -> bool {
        self.index != Index::Hl && matches!(field, H | L)
    }
}

/// `row` with the mark of an undocumented instruction when it is one.
fn marked(row: Row, undocumented: bool) -> Row {
    if undocumented {
        row.undocumented()
    } else {
        row
    }
}

/// The opcodes without a prefix, and with `DD` or `FD`.
fn main(opcode: u8, reader: &mut Reader<'_>, prefix: &mut Prefix) -> Option<Row> {
    use Operand::{Byte, Number, Place, Pointer, Port, Register, Word};
    const A: Operand = Register("A");
    let Fields { x, y, z, p, q } = Fields::new(opcode);
    let condition = Word(name(&CONDITIONS, y));
    Some(match (x, z) {
        (0, 0) => match y {
            0 => Row::new("NOP"),
            1 => Row::new("EX").with(Register("AF")).with(Register("AF'")),
            2 => Row::new("DJNZ").code(Kind::Branch, reader.relative()?),
            3 => Row::new("JR").code(Kind::Jump, reader.relative()?),
            _ => Row::new("JR")
                .with(Word(name(&CONDITIONS, y - 4)))
                .code(Kind::Branch, reader.relative()?),
        },
        (0, 1) if q => Row::new("ADD").with(prefix.pair(HL)).with(prefix.pair(p)),
        (0, 1) => Row::new("LD")
            .with(prefix.pair(p))
            .with(Number(reader.word()?)),
        (0, 2) => {
            let load = Row::new("LD");
            match (p, q) {
                (0 | 1, false) => load.with(Pointer(name(&PAIRS, p))).with(A),
                (0 | 1, true) => load.with(A).with(Pointer(name(&PAIRS, p))),
                (_, false) => {
                    let from = if p == HL { prefix.pair(HL) } else { A };
                    load.to(Kind::Write, reader.word()?, Place).with(from)
                }
                (_, true) => {
                    let to = if p == HL { prefix.pair(HL) } else { A };
                    load.with(to).to(Kind::Read, reader.word()?, Place)
                }
            }
        }
        (0, 3) => Row::new(if q { "DEC" } else { "INC" }).with(prefix.pair(p)),
        (0, 4 | 5) => {
            let row = Row::new(if z == 4 { "INC" } else { "DEC" });
            marked(row.with(prefix.byte(y, reader)?), prefix.halved(y))
        }
        (0, 6) => {
            let row = Row::new("LD").with(prefix.byte(y, reader)?);
            marked(row.with(Byte(reader.byte()?)), prefix.halved(y))
        }
        (0, _) => Row::new(name(&ACCUMULATOR, y)),
        (1, MEMORY) if y == MEMORY => Row::new("HALT"),
        // `H` and `L` keep their meaning beside a byte of memory.
        (1, MEMORY) => Row::new("LD")
            .with(Register(name(&REGISTERS, y)))
            .with(prefix.memory(reader)?),
        (1, _) if y == MEMORY => Row::new("LD")
            .with(prefix.memory(reader)?)
            .with(Register(name(&REGISTERS, z))),
        (1, _) => {
            let row = Row::new("LD").with(prefix.byte(y, reader)?);
            let halved = prefix.halved(y) || prefix.halved(z);
            marked(row.with(prefix.byte(z, reader)?), halved)
        }
        (2, _) => {
            let row = arithmetic(y).with(prefix.byte(z, reader)?);
            marked(row, prefix.halved(z))
        }
        (_, 0) => Row::new("RET").with(condition),
        (_, 1) => match (p, q) {
            (0, true) => Row::new("RET"),
            (1, true) => Row::new("EXX"),
            (2, true) => Row::new("JP").with(Pointer(prefix.take().pair())),
            (_, true) => Row::new("LD").with(Register("SP")).with(prefix.pair(HL)),
            (_, false) => Row::new("POP").with(stacked(p, prefix)),
        },
        (_, 2) => Row::new("JP")
            .with(condition)
            .code(Kind::Branch, reader.word()?),
        (_, 3) => match y {
            0 => Row::new("JP").code(Kind::Jump, reader.word()?),
            2 => Row::new("OUT").with(Port(reader.byte()?)).with(A),
            3 => Row::new("IN").with(A).with(Port(reader.byte()?)),
            4 => Row::new("EX").with(Pointer("SP")).with(prefix.pair(HL)),
            // A prefix does not change this one.
            5 => Row::new("EX").with(Register("DE")).with(Register("HL")),
            6 => Row::new("DI"),
            7 => Row::new("EI"),
            // `CB` is a prefix.
            _ => return None,
        },
        (_, 4) => Row::new("CALL")
            .with(condition)
            .code(Kind::Call, reader.word()?),
        (_, 5) => match (p, q) {
            (_, false) => Row::new("PUSH").with(stacked(p, prefix)),
            (0, true) => Row::new("CALL").code(Kind::Call, reader.word()?),
            // A prefix behind a prefix, which has no use for it.
            _ => Row::new(""),
        },
        (_, 6) => arithmetic(y).with(Byte(reader.byte()?)),
        (_, _) => {
            let to = opcode & 0x38;
            let mut row = Row::new("RST").with(Byte(to));
            row.target = Some((Kind::Call, to.into()));
            row
        }
    })
}

fn stacked(field: usize, prefix: &mut Prefix) -> Operand {
    Operand::Register(match field {
        HL => prefix.take().pair(),
        _ => name(&STACKED, field),
    })
}

/// The manual names `A` in the operations that also exist for `HL`.
fn arithmetic(field: usize) -> Row {
    let row = Row::new(name(&ARITHMETIC, field));
    match field {
        0 | 1 | 3 => row.with(Operand::Register("A")),
        _ => row,
    }
}

/// The operation of an opcode behind `CB`, up to its byte operand.
fn bit_operation(Fields { x, y, .. }: Fields) -> Row {
    let row = Row::new(match x {
        0 => name(&ROTATIONS, y),
        1 => "BIT",
        2 => "RES",
        _ => "SET",
    });
    match x {
        0 => marked(row, y == SLL),
        _ => row.with(Operand::Digit(y as u8)),
    }
}

fn bits(reader: &mut Reader<'_>) -> Option<Row> {
    let fields = Fields::new(reader.byte()?);
    let operand = Prefix::none().byte(fields.z, reader)?;
    Some(bit_operation(fields).with(operand))
}

/// `DD CB` and `FD CB`: the distance is in front of the last opcode. The
/// operand is always in memory. A register field gets a copy of the result.
fn indexed_bits(index: Index, reader: &mut Reader<'_>) -> Option<Row> {
    let place = Operand::Indexed(index.pair(), reader.byte()? as i8);
    let fields = Fields::new(reader.byte()?);
    let row = bit_operation(fields).with(place);
    Some(match (fields.x, fields.z) {
        (_, MEMORY) => row,
        (1, _) => row.undocumented(),
        (_, copy) => row
            .with(Operand::Register(name(&REGISTERS, copy)))
            .undocumented(),
    })
}

/// The opcodes behind `ED`.
fn extended(reader: &mut Reader<'_>) -> Option<Found> {
    use Operand::{Digit, Place, Pointer, Register};
    const A: Operand = Register("A");
    const HL_PAIR: Operand = Register("HL");
    /// The names of the block instructions by operation and by step.
    const BLOCKS: [[&str; 4]; 4] = [
        ["LDI", "LDD", "LDIR", "LDDR"],
        ["CPI", "CPD", "CPIR", "CPDR"],
        ["INI", "IND", "INIR", "INDR"],
        ["OUTI", "OUTD", "OTIR", "OTDR"],
    ];
    let Fields { x, y, z, p, q } = Fields::new(reader.byte()?);
    let pair = Register(name(&PAIRS, p));
    let port = Pointer("C");
    Some(Found::Row(match (x, z) {
        // The flags are the only result of the one, and the other writes 0.
        (1, 0) if y == MEMORY => Row::new("IN").with(Register("F")).with(port).undocumented(),
        (1, 0) => Row::new("IN")
            .with(Register(name(&REGISTERS, y)))
            .with(port),
        (1, 1) if y == MEMORY => Row::new("OUT").with(port).with(Digit(0)).undocumented(),
        (1, 1) => Row::new("OUT")
            .with(port)
            .with(Register(name(&REGISTERS, y))),
        (1, 2) => Row::new(if q { "ADC" } else { "SBC" })
            .with(HL_PAIR)
            .with(pair),
        (1, 3) if q => Row::new("LD")
            .with(pair)
            .to(Kind::Read, reader.word()?, Place),
        (1, 3) => Row::new("LD")
            .to(Kind::Write, reader.word()?, Place)
            .with(pair),
        (1, 4) => marked(Row::new("NEG"), y != 0),
        (1, 5) if y == 1 => Row::new("RETI"),
        (1, 5) => marked(Row::new("RETN"), y != 0),
        (1, 6) => {
            let mode = [0, 0, 1, 2].get(y & 3).copied().unwrap_or_default();
            marked(Row::new("IM").with(Digit(mode)), !matches!(y, 0 | 2 | 3))
        }
        (1, _) => match y {
            0 => Row::new("LD").with(Register("I")).with(A),
            1 => Row::new("LD").with(Register("R")).with(A),
            2 => Row::new("LD").with(A).with(Register("I")),
            3 => Row::new("LD").with(A).with(Register("R")),
            4 => Row::new("RRD"),
            5 => Row::new("RLD"),
            _ => return Some(NOTHING),
        },
        (2, 0..=3) if y >= 4 => Row::new(name(BLOCKS.get(z).map_or(&[][..], |names| names), y - 4)),
        _ => return Some(NOTHING),
    }))
}

/// The other opcodes behind `ED` do nothing in 8 cycles.
const NOTHING: Found = Found::Nothing("acts as two NOPs");
