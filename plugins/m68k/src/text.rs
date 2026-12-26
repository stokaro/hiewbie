//! A decoded instruction, its operands and their text in Motorola syntax.

use hiewbie_decoder_guest::{Instruction, Kind, Role};

use super::ea::{ADDRESS_REGISTERS, DATA_REGISTERS, Ea};

pub(super) const FLOAT_REGISTERS: [&str; 8] =
    ["fp0", "fp1", "fp2", "fp3", "fp4", "fp5", "fp6", "fp7"];

/// The offset or width of a bit field, or a k-factor.
#[derive(Clone, Copy)]
pub(super) enum Amount {
    Number(i32),
    Register(&'static str),
}

#[derive(Clone, Copy)]
pub(super) enum Operand {
    Register(&'static str),
    /// `d2:d1`.
    Pair(&'static str, &'static str),
    /// `(a0):(a1)`.
    Indirects(&'static str, &'static str),
    /// An effective address and how the instruction uses it.
    Ea(Ea, Kind),
    /// `#$ff`.
    Immediate(u128),
    /// `#-$1`.
    Signed(i32),
    /// `#8`.
    Count(i32),
    /// The target of a branch.
    Branch(Kind, u32),
    /// The list of `movem`: bit 0 is `d0` and bit 15 is `a7`.
    Registers(u16),
    /// The list of `fmovem`: bit 0 is `fp0`.
    Floats(u8),
    /// The control registers of the FPU: bits 2, 1 and 0 are `fpcr`, `fpsr`
    /// and `fpiar`.
    Controls(u16),
    /// `{4:d1}`, behind the operand in front of it.
    Field(Amount, Amount),
    /// `{#-4}`, behind the operand in front of it.
    Factor(Amount),
    /// `d1.u<<1`: a register, the half that takes part and the shift of the
    /// product.
    Half(&'static str, &'static str, &'static str),
    /// `(a0)+&`: an address that the mask register of the MAC limits.
    Masked(Ea),
    /// The number of a control register without a name.
    Space(u16),
}

/// An instruction with up to five operands. The mnemonic has up to three
/// parts, for example `fb`, `eq` and `.w`.
pub(super) struct Insn {
    name: [&'static str; 3],
    operands: [Option<Operand>; 5],
}

impl Insn {
    pub(super) fn parts(name: [&'static str; 3]) -> Self {
        Self {
            name,
            operands: [None; 5],
        }
    }

    pub(super) fn new(name: &'static str) -> Self {
        Self::parts([name, "", ""])
    }

    pub(super) fn sized(name: &'static str, size: &'static str) -> Self {
        Self::parts([name, size, ""])
    }

    /// Add the next operand.
    pub(super) fn with(mut self, operand: Operand) -> Self {
        if let Some(place) = self.operands.iter_mut().find(|place| place.is_none()) {
            *place = Some(operand);
        }
        self
    }

    pub(super) fn write(&self, length: usize, out: &mut Instruction) {
        out.start_with(length, &self.name);
        for operand in self.operands.iter().flatten() {
            operand.write(out);
        }
    }
}

/// `$` and the digits of `value`.
pub(super) fn hex(out: &mut Instruction, value: u128) {
    const DIGITS: &str = "0123456789abcdef";
    out.push("$");
    let digits = (u128::BITS - value.leading_zeros()).div_ceil(4).max(1);
    for place in (0..digits).rev() {
        let digit = (value >> (4 * place)) as usize & 15;
        out.push(DIGITS.get(digit..=digit).unwrap_or_default());
    }
}

/// A hexadecimal number with its sign in front of the `$`.
pub(super) fn signed(out: &mut Instruction, value: i64) {
    if value < 0 {
        out.push("-");
    }
    hex(out, value.unsigned_abs().into());
}

fn register(out: &mut Instruction, name: &str) {
    out.part(Role::Register, |out| out.push(name));
}

/// The ranges of the registers of `mask`, joined with `/`.
fn ranges(out: &mut Instruction, mask: u8, names: &[&str; 8], separator: &mut &'static str) {
    let has = |number: usize| number < 8 && mask >> number & 1 != 0;
    let name = |number: usize| names.get(number).copied().unwrap_or_default();
    let mut first = 0;
    while first < 8 {
        if !has(first) {
            first += 1;
            continue;
        }
        let mut last = first;
        while has(last + 1) {
            last += 1;
        }
        out.push(separator);
        out.push(name(first));
        if last > first {
            out.push("-");
            out.push(name(last));
        }
        *separator = "/";
        first = last + 1;
    }
}

/// A list of registers, or `#$0` for an empty one.
fn list(out: &mut Instruction, empty: bool, write: impl FnOnce(&mut Instruction)) {
    if empty {
        out.part(Role::Immediate, |out| out.push("#$0"));
    } else {
        out.part(Role::Register, write);
    }
}

fn amount(out: &mut Instruction, amount: Amount) {
    match amount {
        Amount::Number(value) => out.part(Role::Immediate, |out| out.push_decimal(value.into())),
        Amount::Register(name) => register(out, name),
    }
}

impl Operand {
    fn write(self, out: &mut Instruction) {
        match self {
            Self::Field(offset, width) => {
                out.push("{");
                amount(out, offset);
                out.push(":");
                amount(out, width);
                return out.push("}");
            }
            Self::Factor(factor) => {
                out.push("{");
                if matches!(factor, Amount::Number(_)) {
                    out.push("#");
                }
                amount(out, factor);
                return out.push("}");
            }
            _ => out.separate(),
        }
        match self {
            Self::Register(name) => register(out, name),
            Self::Pair(first, second) => {
                register(out, first);
                out.push(":");
                register(out, second);
            }
            Self::Indirects(first, second) => {
                out.push("(");
                register(out, first);
                out.push("):(");
                register(out, second);
                out.push(")");
            }
            Self::Half(name, half, shift) => {
                out.part(Role::Register, |out| {
                    out.push(name);
                    out.push(half);
                });
                out.push(shift);
            }
            Self::Masked(ea) => {
                ea.write(Kind::Read, out);
                out.push("&");
            }
            Self::Space(number) => {
                out.part(Role::Register, |out| hex(out, number.into()));
            }
            Self::Ea(ea, kind) => ea.write(kind, out),
            Self::Immediate(value) => out.part(Role::Immediate, |out| {
                out.push("#");
                hex(out, value);
            }),
            Self::Signed(value) => out.part(Role::Immediate, |out| {
                out.push("#");
                signed(out, value.into());
            }),
            Self::Count(value) => out.part(Role::Immediate, |out| {
                out.push("#");
                out.push_decimal(value.into());
            }),
            Self::Branch(kind, address) => {
                out.part(Role::Address, |out| hex(out, address.into()));
                out.target(kind, address.into());
            }
            Self::Registers(mask) => list(out, mask == 0, |out| {
                let [low, high] = mask.to_le_bytes();
                let mut separator = "";
                ranges(out, low, &DATA_REGISTERS, &mut separator);
                ranges(out, high, &ADDRESS_REGISTERS, &mut separator);
            }),
            Self::Floats(mask) => list(out, mask == 0, |out| {
                ranges(out, mask, &FLOAT_REGISTERS, &mut "");
            }),
            Self::Controls(mask) => list(out, mask == 0, |out| {
                let mut separator = "";
                for (bit, name) in [(4, "fpcr"), (2, "fpsr"), (1, "fpiar")] {
                    if mask & bit != 0 {
                        out.push(separator);
                        out.push(name);
                        separator = "/";
                    }
                }
            }),
            Self::Field(..) | Self::Factor(_) => {}
        }
    }
}
