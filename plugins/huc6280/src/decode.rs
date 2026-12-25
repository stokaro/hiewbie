//! The profiles of the plugin and the instructions that the HuC6280 adds.
//!
//! The HuC6280 has the instructions of the Rockwell R65C02, which
//! `mos6502-decoder` decodes, and 24 of its own. The 22 opcodes that are left
//! take one byte. `docs/references-and-reuse.md` has the sources.

use hiewbie_decoder_guest::{Code, Instruction, Kind, Role};
use hiewbie_mos6502_decoder::{Chip, indexed, number, place};

/// The position of the `cpu=` line of the plain 65C02. The other position and
/// no profile are the HuC6280.
const CMOS: usize = 1;

pub fn decode(code: &Code<'_>, out: &mut Instruction) {
    if code.profile == Some(CMOS) {
        return hiewbie_mos6502_decoder::decode(Chip::Cmos, code, out);
    }
    let Some(&opcode) = code.bytes.first() else {
        return out.truncated(0);
    };
    if unused(opcode) {
        out.undefined(1);
        return out.reason("undocumented");
    }
    match own(opcode) {
        Some((name, operands)) => write(name, operands, code, out),
        // What is left is an instruction of the R65C02.
        None => hiewbie_mos6502_decoder::decode(Chip::Rockwell, code, out),
    }
}

#[derive(Clone, Copy)]
enum Operands {
    None,
    /// `#$12`
    Immediate,
    /// The destination of BSR, from the distance behind the instruction.
    Relative,
    /// `#$12,$34` of TST. The mask is the first byte.
    MaskZeroPage,
    /// `#$12,$34,X`
    MaskZeroPageX,
    /// `#$12,$3456`
    MaskAbsolute,
    /// `#$12,$3456,X`
    MaskAbsoluteX,
    /// `$2000,$3000,$0010`: source, destination and length of a block transfer.
    Block,
}

impl Operands {
    const fn length(self) -> usize {
        match self {
            Self::None => 1,
            Self::Immediate | Self::Relative => 2,
            Self::MaskZeroPage | Self::MaskZeroPageX => 3,
            Self::MaskAbsolute | Self::MaskAbsoluteX => 4,
            Self::Block => 7,
        }
    }
}

/// The instructions that the R65C02 does not have.
const fn own(opcode: u8) -> Option<(&'static str, Operands)> {
    use Operands::{
        Block, Immediate, MaskAbsolute, MaskAbsoluteX, MaskZeroPage, MaskZeroPageX, None as Bare,
        Relative,
    };
    Some(match opcode {
        0x02 => ("SXY", Bare),
        0x03 => ("ST0", Immediate),
        0x13 => ("ST1", Immediate),
        0x22 => ("SAX", Bare),
        0x23 => ("ST2", Immediate),
        0x42 => ("SAY", Bare),
        0x43 => ("TMA", Immediate),
        0x44 => ("BSR", Relative),
        0x53 => ("TAM", Immediate),
        0x54 => ("CSL", Bare),
        0x62 => ("CLA", Bare),
        0x73 => ("TII", Block),
        0x82 => ("CLX", Bare),
        0x83 => ("TST", MaskZeroPage),
        0x93 => ("TST", MaskAbsolute),
        0xa3 => ("TST", MaskZeroPageX),
        0xb3 => ("TST", MaskAbsoluteX),
        0xc2 => ("CLY", Bare),
        0xc3 => ("TDD", Block),
        0xd3 => ("TIN", Block),
        0xd4 => ("CSH", Bare),
        0xe3 => ("TIA", Block),
        0xf3 => ("TAI", Block),
        0xf4 => ("SET", Bare),
        _ => return Option::None,
    })
}

/// The opcodes without an instruction.
const fn unused(opcode: u8) -> bool {
    matches!(
        opcode,
        0x0b | 0x1b
            | 0x2b
            | 0x33
            | 0x3b
            | 0x4b
            | 0x5b
            | 0x5c
            | 0x63
            | 0x6b
            | 0x7b
            | 0x8b
            | 0x9b
            | 0xab
            | 0xbb
            | 0xcb
            | 0xdb
            | 0xdc
            | 0xe2
            | 0xeb
            | 0xfb
            | 0xfc
    )
}

fn write(name: &str, operands: Operands, code: &Code<'_>, out: &mut Instruction) {
    let length = operands.length();
    let Some(bytes) = code.bytes.get(..length) else {
        return out.truncated(code.bytes.len());
    };
    let byte = |at: usize| bytes.get(at).copied().unwrap_or_default();
    let word = |at: usize| u16::from_le_bytes([byte(at), byte(at + 1)]);
    out.start(length, name);
    if matches!(operands, Operands::None) {
        return;
    }
    out.separate();
    match operands {
        Operands::None => {}
        Operands::Immediate => immediate(byte(1), out),
        Operands::Relative => {
            // The program counter wraps at 64 KiB.
            let to = (code.address as u16)
                .wrapping_add(2)
                .wrapping_add_signed(byte(1) as i8 as i16);
            place(to, 4, out);
            out.target(Kind::Call, to.into());
        }
        Operands::MaskZeroPage => {
            immediate(byte(1), out);
            out.separate();
            place(byte(2).into(), 2, out);
        }
        Operands::MaskZeroPageX => {
            immediate(byte(1), out);
            out.separate();
            indexed(byte(2).into(), 2, "X", out);
        }
        Operands::MaskAbsolute => {
            immediate(byte(1), out);
            out.separate();
            place(word(2), 4, out);
            out.target(Kind::Read, word(2).into());
        }
        Operands::MaskAbsoluteX => {
            immediate(byte(1), out);
            out.separate();
            indexed(word(2), 4, "X", out);
        }
        Operands::Block => {
            place(word(1), 4, out);
            out.separate();
            place(word(3), 4, out);
            out.separate();
            out.part(Role::Immediate, |out| number(word(5), 4, out));
            // The length is a count and not an address.
            out.target(Kind::Read, word(1).into());
            out.target(Kind::Write, word(3).into());
        }
    }
}

fn immediate(value: u8, out: &mut Instruction) {
    out.part(Role::Immediate, |out| {
        out.push("#");
        number(value.into(), 2, out);
    });
}
