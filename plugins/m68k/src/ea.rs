//! Effective addresses: the modes of the opcode, the brief and the full
//! extension words, their text and their static targets.

use hiewbie_decoder_guest::{Instruction, Kind, Role};

use super::text::{self, Operand};
use super::{EVERY, FROM_68020, Fail, LONG, Stream, coldfire};

// The categories of the manual are sets of these modes.
pub(super) const DN: u16 = 1;
pub(super) const AN: u16 = 1 << 1;
pub(super) const INDIRECT: u16 = 1 << 2;
pub(super) const POST: u16 = 1 << 3;
pub(super) const PRE: u16 = 1 << 4;
pub(super) const DISPLACEMENT: u16 = 1 << 5;
pub(super) const INDEXED: u16 = 1 << 6;
pub(super) const SHORT: u16 = 1 << 7;
pub(super) const ABSOLUTE: u16 = 1 << 8;
pub(super) const PC_DISPLACEMENT: u16 = 1 << 9;
pub(super) const PC_INDEXED: u16 = 1 << 10;
pub(super) const IMMEDIATE: u16 = 1 << 11;

pub(super) const PC: u16 = PC_DISPLACEMENT | PC_INDEXED;
pub(super) const ALL: u16 = 0x0fff;
pub(super) const DATA: u16 = ALL & !AN;
pub(super) const MEMORY: u16 = DATA & !DN;
pub(super) const CONTROL: u16 = INDIRECT | DISPLACEMENT | INDEXED | SHORT | ABSOLUTE | PC;
pub(super) const ALTERABLE: u16 =
    DN | AN | INDIRECT | POST | PRE | DISPLACEMENT | INDEXED | SHORT | ABSOLUTE;

pub(super) const DATA_REGISTERS: [&str; 8] = ["d0", "d1", "d2", "d3", "d4", "d5", "d6", "d7"];
pub(super) const ADDRESS_REGISTERS: [&str; 8] = ["a0", "a1", "a2", "a3", "a4", "a5", "a6", "a7"];

/// The data register of the low three bits of `number`.
pub(super) fn data_register(number: u16) -> &'static str {
    DATA_REGISTERS[usize::from(number & 7)]
}

pub(super) fn address_register(number: u16) -> &'static str {
    ADDRESS_REGISTERS[usize::from(number & 7)]
}

/// The register of a 4-bit field, whose top bit selects the address registers.
pub(super) fn register(number: u16) -> &'static str {
    if number & 8 == 0 {
        data_register(number)
    } else {
        address_register(number)
    }
}

/// The mode of the low six bits of `field`, or nothing for a reserved one.
pub(super) fn category(field: u16) -> u16 {
    let (mode, number) = (field >> 3 & 7, field & 7);
    match (mode, number) {
        (7, 0..=4) => SHORT << number,
        (7, _) => 0,
        _ => 1 << mode,
    }
}

/// The index of an indexed mode: `d1.w` or `a2.l*4`.
#[derive(Clone, Copy)]
pub(super) struct Index {
    name: &'static str,
    long: bool,
    scale: u8,
}

/// The base of a full extension word.
#[derive(Clone, Copy)]
pub(super) enum Base {
    Register(u16),
    /// A suppressed address register.
    Suppressed,
    Pc,
    /// A suppressed program counter.
    Zpc,
}

/// The operand of a full extension word.
#[derive(Clone, Copy)]
pub(super) struct Full {
    base: Base,
    /// The base displacement, sign extended. With the program counter as the
    /// base it is the address that the two make.
    displacement: Option<u32>,
    index: Option<Index>,
    /// Memory indirection; the value says whether the index comes after it.
    indirect: Option<bool>,
    outer: Option<i32>,
}

#[derive(Clone, Copy)]
pub(super) enum Ea {
    Data(u16),
    Address(u16),
    Indirect(u16),
    PostIncrement(u16),
    PreDecrement(u16),
    Displacement(u16, i16),
    Indexed(u16, i8, Index),
    /// `(x).w`, sign extended.
    Short(u32),
    Absolute(u32),
    /// The address that a PC relative displacement makes.
    Relative(u32),
    RelativeIndexed(u32, Index),
    Full(Full),
    Immediate(u128),
}

impl Stream<'_> {
    /// Fail when the mode of the low six bits of `field` is not in `allowed`.
    pub(super) fn check(&self, field: u16, allowed: u16) -> Result<(), Fail> {
        if category(field) & allowed == 0 {
            Err(Fail::Undefined)
        } else {
            Ok(())
        }
    }

    /// The operand of the low six bits of `field`, read or written as `kind`
    /// says. An immediate has `bytes` bytes.
    pub(super) fn operand(
        &mut self,
        field: u16,
        bytes: u32,
        allowed: u16,
        kind: Kind,
    ) -> Result<Operand, Fail> {
        self.check(field, allowed)?;
        let number = field & 7;
        let ea = match field >> 3 & 7 {
            0 => Ea::Data(number),
            1 => Ea::Address(number),
            2 => Ea::Indirect(number),
            3 => Ea::PostIncrement(number),
            4 => Ea::PreDecrement(number),
            5 => Ea::Displacement(number, self.word()? as i16),
            6 => self.indexed(Some(number))?,
            _ => match number {
                0 => Ea::Short(self.word()? as i16 as u32),
                1 => Ea::Absolute(self.long()?),
                2 => {
                    let at = self.here();
                    Ea::Relative(at.wrapping_add(self.word()? as i16 as u32))
                }
                3 => self.indexed(None)?,
                _ => Ea::Immediate(self.immediate(bytes)?),
            },
        };
        Ok(Operand::Ea(ea, kind))
    }

    /// An indexed mode from its extension words. Without an address register
    /// the base is the program counter.
    fn indexed(&mut self, base: Option<u16>) -> Result<Ea, Fail> {
        let at = self.here();
        let word = self.word()?;
        let index = Index {
            name: register(word >> 12),
            long: word & 0x800 != 0,
            scale: 1 << (word >> 9 & 3),
        };
        if word & 0x100 == 0 {
            // ColdFire has no index of 16 bits, and only its FPU a scale of 8.
            if !index.long {
                self.need(EVERY)?;
            }
            match index.scale {
                1 => {}
                8 => self.need(LONG | coldfire::FPU)?,
                _ => self.need(LONG | coldfire::EVERY)?,
            }
            let displacement = word as u8 as i8;
            return Ok(match base {
                Some(number) => Ea::Indexed(number, displacement, index),
                None => Ea::RelativeIndexed(at.wrapping_add(displacement as u32), index),
            });
        }
        let suppressed = word & 0x80 != 0;
        let index = (word & 0x40 == 0).then_some(index);
        let size = word >> 4 & 3;
        let selection = word & 7;
        let reserved = selection == 4 || (index.is_none() && selection > 4);
        if word & 8 != 0 || size == 0 || reserved {
            return Err(Fail::Undefined);
        }
        self.need(LONG)?;
        if selection != 0 {
            self.need(FROM_68020)?;
        }
        let displacement = match size {
            1 => None,
            2 => Some(self.word()? as i16 as u32),
            _ => Some(self.long()?),
        };
        let outer = match (selection != 0, selection & 3) {
            (true, 2) => Some(i32::from(self.word()? as i16)),
            (true, 3) => Some(self.long()? as i32),
            _ => None,
        };
        let (base, displacement) = match (base, suppressed) {
            (Some(number), false) => (Base::Register(number), displacement),
            (Some(_), true) => (Base::Suppressed, displacement),
            (None, false) => (
                Base::Pc,
                Some(at.wrapping_add(displacement.unwrap_or_default())),
            ),
            (None, true) => (Base::Zpc, displacement),
        };
        Ok(Ea::Full(Full {
            base,
            displacement,
            index,
            indirect: (selection != 0).then_some(selection & 4 != 0),
            outer,
        }))
    }
}

/// A static address with its span. The caller adds the target.
fn address(out: &mut Instruction, value: u32) {
    out.part(Role::Address, |out| text::hex(out, value.into()));
}

fn name(out: &mut Instruction, register: &str) {
    out.part(Role::Register, |out| out.push(register));
}

/// A signed displacement.
fn offset(out: &mut Instruction, value: i64) {
    out.part(Role::Immediate, |out| text::signed(out, value));
}

fn index_text(out: &mut Instruction, index: Index) {
    name(out, index.name);
    out.push(if index.long { ".l" } else { ".w" });
    if index.scale != 1 {
        out.push("*");
        out.push_decimal(index.scale.into());
    }
}

/// Whether control goes to the operand.
fn transfers(kind: Kind) -> bool {
    matches!(kind, Kind::Jump | Kind::Call)
}

impl Ea {
    /// The text of the operand and the target that it has when it is used as
    /// `kind`.
    pub(super) fn write(self, kind: Kind, out: &mut Instruction) {
        match self {
            Self::Data(number) => name(out, data_register(number)),
            Self::Address(number) => name(out, address_register(number)),
            Self::Indirect(number) | Self::PostIncrement(number) | Self::PreDecrement(number) => {
                out.push(if matches!(self, Self::PreDecrement(_)) {
                    "-("
                } else {
                    "("
                });
                name(out, address_register(number));
                out.push(if matches!(self, Self::PostIncrement(_)) {
                    ")+"
                } else {
                    ")"
                });
            }
            Self::Displacement(number, displacement) => {
                out.push("(");
                offset(out, displacement.into());
                out.push(",");
                name(out, address_register(number));
                out.push(")");
            }
            Self::Indexed(number, displacement, index) => {
                out.push("(");
                offset(out, displacement.into());
                out.push(",");
                name(out, address_register(number));
                out.push(",");
                index_text(out, index);
                out.push(")");
            }
            Self::Short(value) | Self::Absolute(value) => {
                out.push("(");
                address(out, value);
                out.push(if matches!(self, Self::Short(_)) {
                    ").w"
                } else {
                    ").l"
                });
                out.target(kind, value.into());
            }
            Self::Relative(value) => {
                out.push("(");
                address(out, value);
                out.push(",");
                name(out, "pc");
                out.push(")");
                out.target(kind, value.into());
            }
            Self::RelativeIndexed(value, index) => {
                out.push("(");
                address(out, value);
                out.push(",");
                name(out, "pc");
                out.push(",");
                index_text(out, index);
                out.push(")");
                // The table is data. Where a jump through it goes is not known.
                if !transfers(kind) {
                    out.target(Kind::Read, value.into());
                }
            }
            Self::Full(full) => full.write(kind, out),
            Self::Immediate(value) => {
                out.part(Role::Immediate, |out| {
                    out.push("#");
                    text::hex(out, value);
                });
            }
        }
    }
}

impl Full {
    fn write(self, kind: Kind, out: &mut Instruction) {
        out.push("(");
        if self.indirect.is_some() {
            out.push("[");
        }
        // The static address of the operand, where it has one.
        let mut known = None;
        let mut comma = "";
        if let Some(value) = self.displacement {
            if matches!(self.base, Base::Register(_)) {
                offset(out, i64::from(value as i32));
            } else {
                address(out, value);
                known = Some(value);
            }
            comma = ",";
        }
        let base = match self.base {
            Base::Register(number) => Some(address_register(number)),
            Base::Suppressed => None,
            Base::Pc => Some("pc"),
            Base::Zpc => Some("zpc"),
        };
        if let Some(base) = base {
            out.push(comma);
            name(out, base);
            comma = ",";
        }
        let after = self.indirect == Some(true);
        if let Some(index) = self.index
            && !after
        {
            out.push(comma);
            index_text(out, index);
            comma = ",";
        }
        if comma.is_empty() {
            address(out, 0);
            known = Some(0);
        }
        if self.indirect.is_some() {
            out.push("]");
        }
        if let Some(index) = self.index
            && after
        {
            out.push(",");
            index_text(out, index);
        }
        if let Some(outer) = self.outer {
            out.push(",");
            offset(out, outer.into());
        }
        out.push(")");
        // A target is a number that the text has. `(zpc)` without a base
        // displacement has none.
        let Some(known) = known else {
            return;
        };
        let target = match (self.indirect, self.index) {
            (None, None) => Some(kind),
            // The pointer is at a fixed address unless the index comes first.
            (Some(false), Some(_)) if transfers(kind) => None,
            (Some(_), _) if transfers(kind) => Some(Kind::Vector),
            (None, Some(_)) if transfers(kind) => None,
            // The pointer, or the base of the table.
            _ => Some(Kind::Read),
        };
        if let Some(target) = target {
            out.target(target, known.into());
        }
    }
}
