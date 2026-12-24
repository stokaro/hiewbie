//! The two instruction sets of the plugin and what they share: the reader of
//! the bytes and the operands of a row.

use hiewbie_decoder_guest::{Code, Instruction, Kind, Role};

// The paths also hold where another crate includes this file.
#[path = "intel.rs"]
mod intel;
#[path = "zilog.rs"]
mod zilog;

pub use intel::decode as i8080;
pub use zilog::decode as z80;

/// The bytes of one instruction, from its first opcode on.
struct Reader<'a> {
    bytes: &'a [u8],
    at: usize,
    /// The address of the first byte.
    address: u16,
}

impl<'a> Reader<'a> {
    fn new(code: &Code<'a>) -> Self {
        Self {
            bytes: code.bytes,
            at: 0,
            address: code.address as u16,
        }
    }

    fn byte(&mut self) -> Option<u8> {
        let byte = self.bytes.get(self.at).copied()?;
        self.at += 1;
        Some(byte)
    }

    fn word(&mut self) -> Option<u16> {
        Some(u16::from_le_bytes([self.byte()?, self.byte()?]))
    }

    /// The address behind a distance, which is the last byte of the
    /// instruction. It wraps at 64 KiB as the program counter does.
    fn relative(&mut self) -> Option<u16> {
        let distance = self.byte()? as i8;
        let next = self.address.wrapping_add(self.at as u16);
        Some(next.wrapping_add_signed(distance.into()))
    }
}

/// The bits of an opcode that choose the operation and the operands.
#[derive(Clone, Copy)]
struct Fields {
    /// Bits 7 and 6.
    x: u8,
    /// Bits 5 to 3.
    y: usize,
    /// Bits 2 to 0.
    z: usize,
    /// Bits 5 and 4.
    p: usize,
    /// Bit 3.
    q: bool,
}

impl Fields {
    const fn new(opcode: u8) -> Self {
        Self {
            x: opcode >> 6,
            y: (opcode >> 3 & 7) as usize,
            z: (opcode & 7) as usize,
            p: (opcode >> 4 & 3) as usize,
            q: opcode & 8 != 0,
        }
    }
}

#[derive(Clone, Copy)]
enum Operand {
    Register(&'static str),
    /// A condition.
    Word(&'static str),
    /// A digit: a bit, an interrupt mode or the number of a restart.
    Digit(u8),
    Byte(u8),
    Number(u16),
    /// The address of code or, in Intel syntax, of data.
    Address(u16),
    /// `(HL)`
    Pointer(&'static str),
    /// `(IX+05h)`
    Indexed(&'static str, i8),
    /// `(1234h)`
    Place(u16),
    /// `(12h)`, a port.
    Port(u8),
}

/// An instruction before it is written.
struct Row {
    name: &'static str,
    operands: [Option<Operand>; 3],
    target: Option<(Kind, u16)>,
    documented: bool,
    /// What an undocumented instruction does, when its name does not say it.
    operation: &'static str,
}

impl Row {
    const fn new(name: &'static str) -> Self {
        Self {
            name,
            operands: [None; 3],
            target: None,
            documented: true,
            operation: "",
        }
    }

    fn with(mut self, operand: Operand) -> Self {
        if let Some(free) = self.operands.iter_mut().find(|place| place.is_none()) {
            *free = Some(operand);
        }
        self
    }

    const fn undocumented(mut self) -> Self {
        self.documented = false;
        self
    }

    const fn does(mut self, operation: &'static str) -> Self {
        self.operation = operation;
        self
    }

    /// An address of code or data, and the operand that has it.
    fn to(mut self, kind: Kind, address: u16, operand: fn(u16) -> Operand) -> Self {
        self.target = Some((kind, address));
        self.with(operand(address))
    }

    fn code(self, kind: Kind, address: u16) -> Self {
        self.to(kind, address, Operand::Address)
    }

    /// Write a row of `length` bytes. A profile without the undocumented
    /// instructions shows only that there is one, with its length.
    fn write(self, length: usize, undocumented: bool, out: &mut Instruction) {
        const NOTE: &str = "undocumented";
        if !self.documented && !undocumented {
            out.undefined(length);
            return out.reason(NOTE);
        }
        out.start(length, self.name);
        for operand in self.operands.into_iter().flatten() {
            operand.write(out);
        }
        if let Some((kind, address)) = self.target {
            out.target(kind, address.into());
        }
        if !self.documented {
            out.push(" ; ");
            out.push(NOTE);
            if !self.operation.is_empty() {
                out.push(", ");
                out.push(self.operation);
            }
        }
    }
}

impl Operand {
    fn write(self, out: &mut Instruction) {
        out.separate();
        match self {
            Self::Register(name) => register(name, out),
            Self::Word(name) => out.push(name),
            Self::Digit(digit) => out.part(Role::Immediate, |out| out.push_decimal(digit.into())),
            Self::Byte(value) => out.part(Role::Immediate, |out| number(value.into(), 2, out)),
            Self::Number(value) => out.part(Role::Immediate, |out| number(value, 4, out)),
            Self::Address(value) => out.part(Role::Address, |out| number(value, 4, out)),
            Self::Pointer(name) => {
                out.push("(");
                register(name, out);
                out.push(")");
            }
            Self::Indexed(name, distance) => {
                out.push("(");
                register(name, out);
                out.push(if distance < 0 { "-" } else { "+" });
                let distance = distance.unsigned_abs().into();
                out.part(Role::Immediate, |out| number(distance, 2, out));
                out.push(")");
            }
            Self::Place(value) => {
                out.push("(");
                out.part(Role::Address, |out| number(value, 4, out));
                out.push(")");
            }
            Self::Port(value) => {
                out.push("(");
                out.part(Role::Immediate, |out| number(value.into(), 2, out));
                out.push(")");
            }
        }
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

/// The entry of a table for a field, which always has one.
fn name(names: &[&'static str], field: usize) -> &'static str {
    names.get(field).copied().unwrap_or_default()
}
