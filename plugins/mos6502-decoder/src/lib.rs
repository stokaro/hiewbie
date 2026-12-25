//! Instructions of the 6502 family in the syntax of its manuals.
//!
//! The `mos6502`, `nes-cartridge` and `huc6280` plugins use this crate, and the
//! 65C816 of the `w65816` plugin takes the opcodes that it shares with the
//! W65C02S. The opcodes come from the MOS MCS6500 Programming Manual, the
//! Rockwell R65C02 and the WDC W65C02S data sheets. `docs/cpu-encodings.md` has
//! the sources of the undocumented ones.

#![no_std]

use hiewbie_decoder_guest::{Code, Instruction, Kind, Role};

mod table;

pub use table::{Mode, Op};

/// The longest instruction.
pub const LONGEST: usize = 3;

/// A processor, or a group of processors with the same instructions.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum Chip {
    /// The NMOS 6502 and its variants 6507 and 6510, documented opcodes only.
    #[default]
    Nmos,
    /// The same with the undocumented opcodes that do the same on each chip.
    NmosUndocumented,
    /// The 2A03 and 2A07 of the NES. They have the D flag and no decimal
    /// arithmetic.
    Ricoh,
    RicohUndocumented,
    /// The instructions of every 65C02. The 65SC02 has no others.
    Cmos,
    /// The R65C02 adds BBR, BBS, RMB and SMB.
    Rockwell,
    /// The W65C02S adds WAI and STP to those.
    Wdc,
}

impl Chip {
    const fn undocumented(self) -> bool {
        matches!(self, Self::NmosUndocumented | Self::RicohUndocumented)
    }

    const fn cmos(self) -> bool {
        matches!(self, Self::Cmos | Self::Rockwell | Self::Wdc)
    }

    /// The instruction of an opcode, and what an undocumented one does.
    fn op(self, opcode: u8) -> Option<(Op, &'static str)> {
        let documented = table::nmos(opcode)
            .or_else(|| self.cmos().then(|| table::cmos(opcode)).flatten())
            .or_else(|| {
                matches!(self, Self::Rockwell | Self::Wdc)
                    .then(|| table::bits(opcode))
                    .flatten()
            })
            .or_else(|| (self == Self::Wdc).then(|| table::wdc(opcode)).flatten());
        match documented {
            Some(op) if self == Self::RicohUndocumented && opcode == table::SED => {
                Some((op, "ADC/SBC stay binary"))
            }
            Some(op) => Some((op, "")),
            None if self.undocumented() => table::undocumented(opcode),
            None => None,
        }
    }

    /// The length of an opcode without an instruction, and the reason.
    const fn undefined(self, opcode: u8) -> (usize, &'static str) {
        if self.cmos() {
            (table::reserved(opcode), "reserved NOP")
        } else if self.undocumented() {
            // All the others have a meaning in this profile.
            (1, "unstable opcode")
        } else {
            (1, "undocumented")
        }
    }
}

/// The 180 opcodes that the 65C816 has in common with the W65C02S. The bit
/// instructions of the latter are others there.
#[must_use]
pub fn common_with_65816(opcode: u8) -> Option<Op> {
    table::nmos(opcode)
        .or_else(|| table::cmos(opcode))
        .or_else(|| table::wdc(opcode))
}

/// Decode the instruction at the start of `code`.
pub fn decode(chip: Chip, code: &Code<'_>, out: &mut Instruction) {
    let Some(&opcode) = code.bytes.first() else {
        return out.truncated(0);
    };
    let Some((op, comment)) = chip.op(opcode) else {
        let (length, reason) = chip.undefined(opcode);
        if code.bytes.len() < length {
            return out.truncated(code.bytes.len());
        }
        out.undefined(length);
        return out.reason(reason);
    };
    let length = op.mode.length();
    let Some(operand) = code.bytes.get(1..length) else {
        return out.truncated(code.bytes.len());
    };
    match op.bit {
        Some(bit) => out.start_with(length, &[op.name, bit]),
        None => out.start(length, op.name),
    }
    write(op.mode, operand, code.address as u16, out);
    match op.mode {
        Mode::Absolute => {
            if let Some(kind) = op.kind() {
                out.target(kind, word(operand).into());
            }
        }
        // The word with the destination is in memory. That of an indexed jump
        // is not known.
        Mode::Indirect => out.target(Kind::Vector, word(operand).into()),
        _ => {}
    }
    if !comment.is_empty() {
        out.push(" ; ");
        out.push(comment);
    }
}

fn byte(operand: &[u8]) -> u8 {
    operand.first().copied().unwrap_or_default()
}

fn word(operand: &[u8]) -> u16 {
    operand
        .first_chunk()
        .map_or(0, |bytes| u16::from_le_bytes(*bytes))
}

/// The address behind a relative distance. It wraps at 64 KiB as the program
/// counter does.
const fn relative(address: u16, length: usize, distance: u8) -> u16 {
    address
        .wrapping_add(length as u16)
        .wrapping_add_signed(distance as i8 as i16)
}

/// Write the operand of an instruction at `address`, whose bytes behind the
/// opcode are `operand`. A relative one also gets its target.
pub fn write(mode: Mode, operand: &[u8], address: u16, out: &mut Instruction) {
    if mode == Mode::Implied {
        return;
    }
    out.separate();
    let value = byte(operand);
    match mode {
        Mode::Implied => {}
        Mode::Accumulator => register("A", out),
        Mode::Immediate => out.part(Role::Immediate, |out| {
            out.push("#");
            number(value.into(), 2, out);
        }),
        Mode::ZeroPage => place(value.into(), 2, out),
        Mode::ZeroPageX => indexed(value.into(), 2, "X", out),
        Mode::ZeroPageY => indexed(value.into(), 2, "Y", out),
        Mode::Absolute => place(word(operand), 4, out),
        Mode::AbsoluteX => indexed(word(operand), 4, "X", out),
        Mode::AbsoluteY => indexed(word(operand), 4, "Y", out),
        Mode::ZeroPageIndirect => {
            out.push("(");
            place(value.into(), 2, out);
            out.push(")");
        }
        Mode::Indirect => {
            out.push("(");
            place(word(operand), 4, out);
            out.push(")");
        }
        Mode::IndexedIndirect => {
            out.push("(");
            indexed(value.into(), 2, "X", out);
            out.push(")");
        }
        Mode::AbsoluteIndexedIndirect => {
            out.push("(");
            indexed(word(operand), 4, "X", out);
            out.push(")");
        }
        Mode::IndirectIndexed => {
            out.push("(");
            place(value.into(), 2, out);
            out.push("),");
            register("Y", out);
        }
        Mode::Relative => branch(relative(address, 2, value), out),
        Mode::ZeroPageRelative => {
            place(value.into(), 2, out);
            out.separate();
            let distance = operand.get(1).copied().unwrap_or_default();
            branch(relative(address, 3, distance), out);
        }
    }
}

fn branch(to: u16, out: &mut Instruction) {
    place(to, 4, out);
    out.target(Kind::Branch, to.into());
}

fn register(name: &str, out: &mut Instruction) {
    out.part(Role::Register, |out| out.push(name));
}

/// An address with `digits` hexadecimal digits, without a separator.
pub fn place(value: u16, digits: u32, out: &mut Instruction) {
    out.part(Role::Address, |out| number(value, digits, out));
}

/// An address with an index register, such as `$12,X`.
pub fn indexed(value: u16, digits: u32, index: &str, out: &mut Instruction) {
    place(value, digits, out);
    out.push(",");
    register(index, out);
}

/// `$` and all digits of an 8-bit or 16-bit number.
pub fn number(value: u16, digits: u32, out: &mut Instruction) {
    const DIGITS: &str = "0123456789ABCDEF";
    out.push("$");
    for digit in (0..digits).rev() {
        let digit = usize::from(value >> (4 * digit) & 15);
        out.push(DIGITS.get(digit..=digit).unwrap_or_default());
    }
}

#[cfg(test)]
mod tests;
