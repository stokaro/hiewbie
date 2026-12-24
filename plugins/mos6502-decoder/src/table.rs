//! The opcode tables.

use Mode::{
    Absolute as Abs, AbsoluteIndexedIndirect as AbsXInd, AbsoluteX as AbsX, AbsoluteY as AbsY,
    Accumulator as Acc, Immediate as Imm, Implied as Imp, IndexedIndirect as XInd, Indirect as Ind,
    IndirectIndexed as IndY, Relative as Rel, ZeroPage as Zp, ZeroPageIndirect as ZpInd,
    ZeroPageRelative as ZpRel, ZeroPageX as ZpX, ZeroPageY as ZpY,
};

use hiewbie_decoder_guest::Kind;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Mode {
    Implied,
    Accumulator,
    Immediate,
    ZeroPage,
    ZeroPageX,
    ZeroPageY,
    /// `($12)`
    ZeroPageIndirect,
    /// `$12,$8000` of BBR and BBS.
    ZeroPageRelative,
    Absolute,
    AbsoluteX,
    AbsoluteY,
    /// `($1234)`
    Indirect,
    /// `($1234,X)`
    AbsoluteIndexedIndirect,
    /// `($12,X)`
    IndexedIndirect,
    /// `($12),Y`
    IndirectIndexed,
    Relative,
}

impl Mode {
    #[must_use]
    pub const fn length(self) -> usize {
        match self {
            Self::Implied | Self::Accumulator => 1,
            Self::Immediate
            | Self::ZeroPage
            | Self::ZeroPageX
            | Self::ZeroPageY
            | Self::ZeroPageIndirect
            | Self::IndexedIndirect
            | Self::IndirectIndexed
            | Self::Relative => 2,
            Self::ZeroPageRelative
            | Self::Absolute
            | Self::AbsoluteX
            | Self::AbsoluteY
            | Self::Indirect
            | Self::AbsoluteIndexedIndirect => 3,
        }
    }
}

#[derive(Clone, Copy)]
pub struct Op {
    pub name: &'static str,
    /// The bit number at the end of the name of RMB, SMB, BBR and BBS.
    pub bit: Option<&'static str>,
    pub mode: Mode,
}

impl Op {
    /// What the instruction does at an absolute address.
    #[must_use]
    pub fn kind(self) -> Option<Kind> {
        Some(match self.name {
            "NOP" => return None,
            "JSR" => Kind::Call,
            "JMP" => Kind::Jump,
            "LDA" | "LDX" | "LDY" | "LAX" | "CMP" | "CPX" | "CPY" | "BIT" | "ADC" | "SBC"
            | "AND" | "ORA" | "EOR" => Kind::Read,
            // The stores, and those that change a byte in place.
            _ => Kind::Write,
        })
    }
}

const fn op(name: &'static str, mode: Mode) -> Option<Op> {
    Some(Op {
        name,
        bit: None,
        mode,
    })
}

pub const SED: u8 = 0xf8;

fn nth<const N: usize, T: Copy>(items: [T; N], index: u8) -> Option<T> {
    items.get(usize::from(index)).copied()
}

/// The 151 documented opcodes of the NMOS 6502. The other processors have
/// them too.
pub fn nmos(byte: u8) -> Option<Op> {
    if byte & 3 == 1 {
        let name = nth(
            ["ORA", "AND", "EOR", "ADC", "STA", "LDA", "CMP", "SBC"],
            byte >> 5,
        )?;
        let mode = nth([XInd, Zp, Imm, Abs, IndY, ZpX, AbsY, AbsX], (byte >> 2) & 7)?;
        return if byte == 0x89 { None } else { op(name, mode) };
    }
    if byte & 3 == 2 && byte < 0x80 {
        let name = nth(["ASL", "ROL", "LSR", "ROR"], byte >> 5)?;
        return match byte & 0x1f {
            0x06 => op(name, Zp),
            0x0a => op(name, Acc),
            0x0e => op(name, Abs),
            0x16 => op(name, ZpX),
            0x1e => op(name, AbsX),
            _ => None,
        };
    }
    match byte {
        0x00 => op("BRK", Imp),
        0x08 => op("PHP", Imp),
        0x10 => op("BPL", Rel),
        0x18 => op("CLC", Imp),
        0x20 => op("JSR", Abs),
        0x24 => op("BIT", Zp),
        0x28 => op("PLP", Imp),
        0x2c => op("BIT", Abs),
        0x30 => op("BMI", Rel),
        0x38 => op("SEC", Imp),
        0x40 => op("RTI", Imp),
        0x48 => op("PHA", Imp),
        0x4c => op("JMP", Abs),
        0x50 => op("BVC", Rel),
        0x58 => op("CLI", Imp),
        0x60 => op("RTS", Imp),
        0x68 => op("PLA", Imp),
        0x6c => op("JMP", Ind),
        0x70 => op("BVS", Rel),
        0x78 => op("SEI", Imp),
        0x84 => op("STY", Zp),
        0x86 => op("STX", Zp),
        0x88 => op("DEY", Imp),
        0x8a => op("TXA", Imp),
        0x8c => op("STY", Abs),
        0x8e => op("STX", Abs),
        0x90 => op("BCC", Rel),
        0x94 => op("STY", ZpX),
        0x96 => op("STX", ZpY),
        0x98 => op("TYA", Imp),
        0x9a => op("TXS", Imp),
        0xa0 => op("LDY", Imm),
        0xa2 => op("LDX", Imm),
        0xa4 => op("LDY", Zp),
        0xa6 => op("LDX", Zp),
        0xa8 => op("TAY", Imp),
        0xaa => op("TAX", Imp),
        0xac => op("LDY", Abs),
        0xae => op("LDX", Abs),
        0xb0 => op("BCS", Rel),
        0xb4 => op("LDY", ZpX),
        0xb6 => op("LDX", ZpY),
        0xb8 => op("CLV", Imp),
        0xba => op("TSX", Imp),
        0xbc => op("LDY", AbsX),
        0xbe => op("LDX", AbsY),
        0xc0 => op("CPY", Imm),
        0xc4 => op("CPY", Zp),
        0xc6 => op("DEC", Zp),
        0xc8 => op("INY", Imp),
        0xca => op("DEX", Imp),
        0xcc => op("CPY", Abs),
        0xce => op("DEC", Abs),
        0xd0 => op("BNE", Rel),
        0xd6 => op("DEC", ZpX),
        0xd8 => op("CLD", Imp),
        0xde => op("DEC", AbsX),
        0xe0 => op("CPX", Imm),
        0xe4 => op("CPX", Zp),
        0xe6 => op("INC", Zp),
        0xe8 => op("INX", Imp),
        0xea => op("NOP", Imp),
        0xec => op("CPX", Abs),
        0xee => op("INC", Abs),
        0xf0 => op("BEQ", Rel),
        0xf6 => op("INC", ZpX),
        SED => op("SED", Imp),
        0xfe => op("INC", AbsX),
        _ => None,
    }
}

/// The 27 opcodes that every 65C02 adds.
pub const fn cmos(byte: u8) -> Option<Op> {
    match byte {
        0x04 => op("TSB", Zp),
        0x0c => op("TSB", Abs),
        0x12 => op("ORA", ZpInd),
        0x14 => op("TRB", Zp),
        0x1a => op("INC", Acc),
        0x1c => op("TRB", Abs),
        0x32 => op("AND", ZpInd),
        0x34 => op("BIT", ZpX),
        0x3a => op("DEC", Acc),
        0x3c => op("BIT", AbsX),
        0x52 => op("EOR", ZpInd),
        0x5a => op("PHY", Imp),
        0x64 => op("STZ", Zp),
        0x72 => op("ADC", ZpInd),
        0x74 => op("STZ", ZpX),
        0x7a => op("PLY", Imp),
        0x7c => op("JMP", AbsXInd),
        0x80 => op("BRA", Rel),
        0x89 => op("BIT", Imm),
        0x92 => op("STA", ZpInd),
        0x9c => op("STZ", Abs),
        0x9e => op("STZ", AbsX),
        0xb2 => op("LDA", ZpInd),
        0xd2 => op("CMP", ZpInd),
        0xda => op("PHX", Imp),
        0xf2 => op("SBC", ZpInd),
        0xfa => op("PLX", Imp),
        _ => None,
    }
}

/// The 32 bit instructions of the R65C02 and the W65C02S.
pub fn bits(byte: u8) -> Option<Op> {
    let (names, mode) = match byte & 0x0f {
        0x07 => (["RMB", "SMB"], Zp),
        0x0f => (["BBR", "BBS"], ZpRel),
        _ => return None,
    };
    Some(Op {
        name: nth(names, byte >> 7)?,
        bit: nth(["0", "1", "2", "3", "4", "5", "6", "7"], (byte >> 4) & 7),
        mode,
    })
}

pub const fn wdc(byte: u8) -> Option<Op> {
    match byte {
        0xcb => op("WAI", Imp),
        0xdb => op("STP", Imp),
        _ => None,
    }
}

/// How many bytes a 65C02 skips at an opcode that is reserved. The W65C02S
/// data sheet has the table; the 65SC02 also skips one byte at the opcodes of
/// the bit instructions.
pub const fn reserved(byte: u8) -> usize {
    match byte {
        0x02 | 0x22 | 0x42 | 0x62 | 0x82 | 0xc2 | 0xe2 | 0x44 | 0x54 | 0xd4 | 0xf4 => 2,
        0x5c | 0xdc | 0xfc => 3,
        _ => 1,
    }
}

/// An undocumented NMOS opcode whose result does not depend on the chip, and
/// what it does. The mnemonics are those of ca65.
pub fn undocumented(byte: u8) -> Option<(Op, &'static str)> {
    let (name, mode, comment) = match byte {
        0x02 | 0x12 | 0x22 | 0x32 | 0x42 | 0x52 | 0x62 | 0x72 | 0x92 | 0xb2 | 0xd2 | 0xf2 => {
            ("JAM", Imp, "stops the CPU")
        }
        0x1a | 0x3a | 0x5a | 0x7a | 0xda | 0xfa => ("NOP", Imp, "undocumented"),
        0x80 | 0x82 | 0x89 | 0xc2 | 0xe2 => ("NOP", Imm, "undocumented"),
        0x04 | 0x44 | 0x64 => ("NOP", Zp, "undocumented"),
        0x14 | 0x34 | 0x54 | 0x74 | 0xd4 | 0xf4 => ("NOP", ZpX, "undocumented"),
        0x0c => ("NOP", Abs, "undocumented"),
        0x1c | 0x3c | 0x5c | 0x7c | 0xdc | 0xfc => ("NOP", AbsX, "undocumented"),
        0x0b | 0x2b => ("ANC", Imm, "AND, C=N"),
        0x4b => ("ALR", Imm, "AND+LSR"),
        0x6b => ("ARR", Imm, "AND+ROR, C=bit6"),
        0xcb => ("AXS", Imm, "X=(A&X)-imm"),
        0xeb => ("SBC", Imm, "undocumented"),
        0x83 => ("SAX", XInd, "store A&X"),
        0x87 => ("SAX", Zp, "store A&X"),
        0x8f => ("SAX", Abs, "store A&X"),
        0x97 => ("SAX", ZpY, "store A&X"),
        0xa3 => ("LAX", XInd, "LDA+TAX"),
        0xa7 => ("LAX", Zp, "LDA+TAX"),
        0xaf => ("LAX", Abs, "LDA+TAX"),
        0xb3 => ("LAX", IndY, "LDA+TAX"),
        0xb7 => ("LAX", ZpY, "LDA+TAX"),
        0xbf => ("LAX", AbsY, "LDA+TAX"),
        0xbb => ("LAS", AbsY, "A,X,SP=M&SP"),
        _ if byte & 3 == 3 && !matches!(byte >> 5, 4 | 5) => {
            let mode = match (byte >> 2) & 7 {
                0 => XInd,
                1 => Zp,
                3 => Abs,
                4 => IndY,
                5 => ZpX,
                6 => AbsY,
                7 => AbsX,
                _ => return None,
            };
            let (name, comment) = match byte >> 5 {
                0 => ("SLO", "ASL+ORA"),
                1 => ("RLA", "ROL+AND"),
                2 => ("SRE", "LSR+EOR"),
                3 => ("RRA", "ROR+ADC"),
                6 => ("DCP", "DEC+CMP"),
                _ => ("ISC", "INC+SBC"),
            };
            (name, mode, comment)
        }
        _ => return None,
    };
    op(name, mode).map(|op| (op, comment))
}
