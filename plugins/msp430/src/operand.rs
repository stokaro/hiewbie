//! The operands of a row and how they are written: numbers have at least four
//! hexadecimal digits and `h`, with a `0` in front of a letter.

use hiewbie_decoder_guest::{Instruction, Role};

use super::{CG, SR, Size, register};

pub const REGISTERS: [&str; 16] = [
    "PC", "SP", "SR", "R3", "R4", "R5", "R6", "R7", "R8", "R9", "R10", "R11", "R12", "R13", "R14",
    "R15",
];

/// A constant of the constant generators, which has no word of its own.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Constant(i8);

pub const ZERO: Constant = Constant(0);
pub const ONE: Constant = Constant(1);
pub const TWO: Constant = Constant(2);
pub const MINUS_ONE: Constant = Constant(-1);

impl Constant {
    /// The bits that an instruction of `size` gets.
    pub fn value(self, size: Size) -> u32 {
        let mask = match size {
            Size::Byte => 0xff,
            Size::Word => 0xffff,
            Size::Address => 0xf_ffff,
        };
        (i32::from(self.0) as u32) & mask
    }
}

/// The constant that a source field stands for, if it stands for one.
pub fn constant(mode: u16, register: u8) -> Option<Constant> {
    Some(match (register, mode) {
        (CG, 0) => ZERO,
        (CG, 1) => ONE,
        (CG, 2) => TWO,
        (CG, _) => MINUS_ONE,
        (SR, 2) => Constant(4),
        (SR, 3) => Constant(8),
        _ => return None,
    })
}

#[derive(Clone, Copy, Eq, PartialEq)]
pub enum Operand {
    Register(u8),
    Constant(Constant),
    /// `#` and a number from the words of the instruction.
    Immediate(u32),
    /// An immediate that is the destination of a jump or call.
    Code(u32),
    /// The destination of a jump with a distance.
    Address(u32),
    /// `@Rn`
    Indirect(u8),
    /// `@Rn+`
    Increment(u8),
    /// `X(Rn)`. `wide` says that an extension word gives the index 20 bits.
    Indexed {
        index: u32,
        wide: bool,
        register: u8,
    },
    /// `&ADDR`
    Absolute(u32),
    /// An address relative to the program counter, written as the address.
    Symbolic(u32),
    /// The number of registers or bit positions.
    Count(u8),
}

impl Operand {
    /// The address of an operand whose place the instruction names.
    pub const fn place(self) -> Option<u32> {
        match self {
            Self::Absolute(address) | Self::Symbolic(address) => Some(address),
            _ => None,
        }
    }

    pub fn write(self, out: &mut Instruction) {
        out.separate();
        match self {
            Self::Register(number) => write_register(number, out),
            Self::Constant(constant) => {
                out.push("#");
                out.part(Role::Immediate, |out| out.push_decimal(constant.0.into()));
            }
            Self::Immediate(value) => {
                out.push("#");
                out.part(Role::Immediate, |out| number(value, out));
            }
            Self::Code(address) => {
                out.push("#");
                out.part(Role::Address, |out| number(address, out));
            }
            Self::Address(address) | Self::Symbolic(address) => {
                out.part(Role::Address, |out| number(address, out));
            }
            Self::Indirect(number) => {
                out.push("@");
                write_register(number, out);
            }
            Self::Increment(number) => {
                out.push("@");
                write_register(number, out);
                out.push("+");
            }
            Self::Indexed {
                index,
                wide,
                register,
            } => {
                // The indexes down to -100h are the offsets in a stack frame.
                // Higher bits are the address of a table.
                let range: u32 = if wide { 0x10_0000 } else { 0x1_0000 };
                let distance = range.wrapping_sub(index);
                if distance <= 0x100 {
                    out.push("-");
                    out.part(Role::Immediate, |out| number(distance, out));
                } else {
                    out.part(Role::Immediate, |out| number(index, out));
                }
                out.push("(");
                write_register(register, out);
                out.push(")");
            }
            Self::Absolute(address) => {
                out.push("&");
                out.part(Role::Address, |out| number(address, out));
            }
            Self::Count(count) => {
                out.push("#");
                out.part(Role::Immediate, |out| out.push_decimal(count.into()));
            }
        }
    }
}

fn write_register(number: u8, out: &mut Instruction) {
    out.part(Role::Register, |out| out.push(register(number)));
}

/// Four hexadecimal digits of a number, or five for one above 64 KiB, and `h`.
/// An assembler takes it for a name without the `0` in front of a letter.
fn number(value: u32, out: &mut Instruction) {
    const DIGITS: &str = "0123456789ABCDEF";
    let digit = |place: u32| (value >> (4 * place) & 15) as usize;
    let count = if value > 0xffff { 5 } else { 4 };
    if digit(count - 1) > 9 {
        out.push("0");
    }
    for place in (0..count).rev() {
        let digit = digit(place);
        out.push(DIGITS.get(digit..=digit).unwrap_or_default());
    }
    out.push("h");
}
