//! The opcode maps of the 6809 and the 6309: the first byte, and the second one
//! behind the prefixes 10h and 11h.

use hiewbie_decoder_guest::Kind;

/// An operand in memory, by the two bits of the opcode that select it.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Memory {
    /// The low byte of an address, whose high byte is in the register `DP`.
    Direct,
    Indexed,
    Extended,
}

/// What follows the opcode.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Operand {
    None,
    /// An immediate of this many bytes.
    Immediate(usize),
    Memory(Memory, Kind),
    /// A distance of this many bytes.
    Relative(usize, Kind),
    /// Two registers in one byte.
    Registers,
    /// The registers of `PSHS` and `PULS`, or of `PSHU` and `PULU`, by the name
    /// of the other stack pointer, and whether they are pushed.
    Stack(&'static str, bool),
    /// An immediate of one byte and memory.
    Masked(Memory),
    /// A bit of a register and a bit of a byte in the direct page.
    Bit,
    /// Two registers that `TFM` counts up or down.
    Transfer(&'static str, &'static str),
}

/// An opcode: the parts of its mnemonic, its operand and whether only the 6309
/// has it.
pub struct Opcode {
    pub name: [&'static str; 2],
    pub operand: Operand,
    pub newer: bool,
}

const fn old(name: &'static str, operand: Operand) -> Option<Opcode> {
    Some(Opcode {
        name: [name, ""],
        operand,
        newer: false,
    })
}

const fn new(name: &'static str, operand: Operand) -> Option<Opcode> {
    Some(Opcode {
        name: [name, ""],
        operand,
        newer: true,
    })
}

/// The operations on one value, by the low digit of the opcode.
const SINGLE: [&str; 16] = [
    "NEG", "", "", "COM", "LSR", "", "ROR", "ASR", "ASL", "ROL", "DEC", "", "INC", "TST", "", "CLR",
];
const BRANCHES: [&str; 16] = [
    "BRA", "BRN", "BHI", "BLS", "BCC", "BCS", "BNE", "BEQ", "BVC", "BVS", "BPL", "BMI", "BGE",
    "BLT", "BGT", "BLE",
];

/// The addressing mode of an opcode from 80h on. Without one it is immediate.
fn mode(op: u8) -> Option<Memory> {
    [
        None,
        Some(Memory::Direct),
        Some(Memory::Indexed),
        Some(Memory::Extended),
    ][usize::from(op >> 4 & 3)]
}

/// An operation from 80h on that reads, with `size` bytes of immediate data.
fn load(op: u8, size: usize) -> Operand {
    match mode(op) {
        Some(memory) => Operand::Memory(memory, Kind::Read),
        None => Operand::Immediate(size),
    }
}

/// An operation from 80h on that needs memory.
fn memory(op: u8, kind: Kind) -> Option<Operand> {
    mode(op).map(|memory| Operand::Memory(memory, kind))
}

/// The opcode `op` behind the prefix `page`, which is 0 without one.
pub fn find(page: u8, op: u8) -> Option<Opcode> {
    match page {
        0 => first(op),
        0x10 => behind_10(op),
        _ => behind_11(op),
    }
}

fn first(op: u8) -> Option<Opcode> {
    let low = usize::from(op & 15);
    match op {
        0x00..=0x0f | 0x60..=0x7f => {
            let place = match op >> 4 {
                0 => Memory::Direct,
                6 => Memory::Indexed,
                _ => Memory::Extended,
            };
            match low {
                0x1 => new("OIM", Operand::Masked(place)),
                0x2 => new("AIM", Operand::Masked(place)),
                0x5 => new("EIM", Operand::Masked(place)),
                0xb => new("TIM", Operand::Masked(place)),
                0xd => old("TST", Operand::Memory(place, Kind::Read)),
                0xe => old("JMP", Operand::Memory(place, Kind::Jump)),
                _ => old(SINGLE[low], Operand::Memory(place, Kind::Write)),
            }
        }
        0x12 => old("NOP", Operand::None),
        0x13 => old("SYNC", Operand::None),
        0x14 => new("SEXW", Operand::None),
        0x16 => old("LBRA", Operand::Relative(2, Kind::Jump)),
        0x17 => old("LBSR", Operand::Relative(2, Kind::Call)),
        0x19 => old("DAA", Operand::None),
        0x1a => old("ORCC", Operand::Immediate(1)),
        0x1c => old("ANDCC", Operand::Immediate(1)),
        0x1d => old("SEX", Operand::None),
        0x1e => old("EXG", Operand::Registers),
        0x1f => old("TFR", Operand::Registers),
        0x20 => old("BRA", Operand::Relative(1, Kind::Jump)),
        // It never branches.
        0x21..=0x2f => old(BRANCHES[low], Operand::Relative(1, Kind::Branch)),
        0x30 => old("LEAX", Operand::Memory(Memory::Indexed, Kind::Read)),
        0x31 => old("LEAY", Operand::Memory(Memory::Indexed, Kind::Read)),
        0x32 => old("LEAS", Operand::Memory(Memory::Indexed, Kind::Read)),
        0x33 => old("LEAU", Operand::Memory(Memory::Indexed, Kind::Read)),
        0x34 => old("PSHS", Operand::Stack("U", true)),
        0x35 => old("PULS", Operand::Stack("U", false)),
        0x36 => old("PSHU", Operand::Stack("S", true)),
        0x37 => old("PULU", Operand::Stack("S", false)),
        0x39 => old("RTS", Operand::None),
        0x3a => old("ABX", Operand::None),
        0x3b => old("RTI", Operand::None),
        0x3c => old("CWAI", Operand::Immediate(1)),
        0x3d => old("MUL", Operand::None),
        0x3f => old("SWI", Operand::None),
        0x40..=0x5f => accumulator(low, if op < 0x50 { "A" } else { "B" }, false),
        0x8d => old("BSR", Operand::Relative(1, Kind::Call)),
        0x9d | 0xad | 0xbd => old("JSR", memory(op, Kind::Call)?),
        0xcd => new("LDQ", Operand::Immediate(4)),
        0x80..=0xbf => match low {
            0x3 => old("SUBD", load(op, 2)),
            0x7 => old("STA", memory(op, Kind::Write)?),
            0xc => old("CMPX", load(op, 2)),
            0xe => old("LDX", load(op, 2)),
            0xf => old("STX", memory(op, Kind::Write)?),
            _ => old(
                [
                    "SUBA", "CMPA", "SBCA", "", "ANDA", "BITA", "LDA", "", "EORA", "ADCA", "ORA",
                    "ADDA", "", "", "", "",
                ][low],
                load(op, 1),
            ),
        },
        0xc0..=0xff => match low {
            0x3 => old("ADDD", load(op, 2)),
            0x7 => old("STB", memory(op, Kind::Write)?),
            0xc => old("LDD", load(op, 2)),
            0xd => old("STD", memory(op, Kind::Write)?),
            0xe => old("LDU", load(op, 2)),
            0xf => old("STU", memory(op, Kind::Write)?),
            _ => old(
                [
                    "SUBB", "CMPB", "SBCB", "", "ANDB", "BITB", "LDB", "", "EORB", "ADCB", "ORB",
                    "ADDB", "", "", "", "",
                ][low],
                load(op, 1),
            ),
        },
        _ => None,
    }
}

/// An operation on the accumulator `register`.
fn accumulator(low: usize, register: &'static str, newer: bool) -> Option<Opcode> {
    let name = SINGLE[low];
    (!name.is_empty()).then_some(Opcode {
        name: [name, register],
        operand: Operand::None,
        newer,
    })
}

fn behind_10(op: u8) -> Option<Opcode> {
    let low = usize::from(op & 15);
    match op {
        // `LBRA` has an opcode of its own without a prefix.
        0x21..=0x2f => Some(Opcode {
            name: ["L", BRANCHES[low]],
            operand: Operand::Relative(2, Kind::Branch),
            newer: false,
        }),
        0x30..=0x37 => new(
            [
                "ADDR", "ADCR", "SUBR", "SBCR", "ANDR", "ORR", "EORR", "CMPR",
            ][low],
            Operand::Registers,
        ),
        0x38 => new("PSHSW", Operand::None),
        0x39 => new("PULSW", Operand::None),
        0x3a => new("PSHUW", Operand::None),
        0x3b => new("PULUW", Operand::None),
        0x3f => old("SWI2", Operand::None),
        0x40..=0x4f => accumulator(low, "D", true),
        // `W` has no `NEG` and no arithmetic shifts.
        0x50..=0x5f if !matches!(low, 0 | 7 | 8) => accumulator(low, "W", true),
        0x80..=0xbf => match low {
            0x3 => old("CMPD", load(op, 2)),
            0x7 => new("STW", memory(op, Kind::Write)?),
            0xc => old("CMPY", load(op, 2)),
            0xe => old("LDY", load(op, 2)),
            0xf => old("STY", memory(op, Kind::Write)?),
            0xd => None,
            _ => new(
                [
                    "SUBW", "CMPW", "SBCD", "", "ANDD", "BITD", "LDW", "", "EORD", "ADCD", "ORD",
                    "ADDW", "", "", "", "",
                ][low],
                load(op, 2),
            ),
        },
        0xdc | 0xec | 0xfc => new("LDQ", memory(op, Kind::Read)?),
        0xdd | 0xed | 0xfd => new("STQ", memory(op, Kind::Write)?),
        0xce | 0xde | 0xee | 0xfe => old("LDS", load(op, 2)),
        0xdf | 0xef | 0xff => old("STS", memory(op, Kind::Write)?),
        _ => None,
    }
}

fn behind_11(op: u8) -> Option<Opcode> {
    let low = usize::from(op & 15);
    match op {
        0x30..=0x37 => new(
            [
                "BAND", "BIAND", "BOR", "BIOR", "BEOR", "BIEOR", "LDBT", "STBT",
            ][low],
            Operand::Bit,
        ),
        0x38 => new("TFM", Operand::Transfer("+", "+")),
        0x39 => new("TFM", Operand::Transfer("-", "-")),
        0x3a => new("TFM", Operand::Transfer("+", "")),
        0x3b => new("TFM", Operand::Transfer("", "+")),
        0x3c => new("BITMD", Operand::Immediate(1)),
        0x3d => new("LDMD", Operand::Immediate(1)),
        0x3f => old("SWI3", Operand::None),
        // `E` and `F` have no shifts and no `NEG`.
        0x40..=0x5f if matches!(low, 0x3 | 0xa | 0xc | 0xd | 0xf) => {
            accumulator(low, if op < 0x50 { "E" } else { "F" }, true)
        }
        0x80..=0xbf => match low {
            0x0 => new("SUBE", load(op, 1)),
            0x1 => new("CMPE", load(op, 1)),
            0x3 => old("CMPU", load(op, 2)),
            0x6 => new("LDE", load(op, 1)),
            0x7 => new("STE", memory(op, Kind::Write)?),
            0xb => new("ADDE", load(op, 1)),
            0xc => old("CMPS", load(op, 2)),
            0xd => new("DIVD", load(op, 1)),
            0xe => new("DIVQ", load(op, 2)),
            0xf => new("MULD", load(op, 2)),
            _ => None,
        },
        0xc0..=0xff => match low {
            0x0 => new("SUBF", load(op, 1)),
            0x1 => new("CMPF", load(op, 1)),
            0x6 => new("LDF", load(op, 1)),
            0x7 => new("STF", memory(op, Kind::Write)?),
            0xb => new("ADDF", load(op, 1)),
            _ => None,
        },
        _ => None,
    }
}
