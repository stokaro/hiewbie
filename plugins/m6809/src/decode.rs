//! The Motorola 6809 in the syntax of its programming manual, and the Hitachi
//! 6309 with the names of the HD63B09EP Technical Reference Guide.

use hiewbie_decoder_guest::{Code, Instruction, Kind, Role};

// The path also holds where another crate includes this file.
#[path = "opcodes.rs"]
mod opcodes;

use opcodes::{Memory, Operand, find};

/// Decode the instruction at the start of `code`. The second profile is the
/// 6309.
pub fn decode(code: &Code<'_>, out: &mut Instruction) {
    let mut reader = Reader {
        bytes: code.bytes,
        at: 0,
        address: code.address as u16,
        newer: code.profile == Some(1),
    };
    match reader.instruction() {
        Ok((name, operand)) => {
            out.start_with(reader.at, &name);
            operand.write(out);
        }
        Err(Fail::Truncated) => out.truncated(code.bytes.len()),
        Err(Fail::Unknown) => out.unknown(reader.at),
        Err(Fail::Undefined) => out.undefined(reader.at),
    }
}

#[derive(Clone, Copy)]
enum Fail {
    Truncated,
    /// Only the 6309 has it.
    Unknown,
    /// No processor has it.
    Undefined,
}

/// What the text shows behind the mnemonic.
enum Shown {
    Nothing,
    /// `#12h`
    Immediate(u32, u32),
    Address(Address, Kind),
    /// `#12h,` and an address.
    Masked(u8, Address),
    Target(u16, Kind),
    /// The first register with the sign behind it, and the second one.
    Registers([&'static str; 4]),
    /// The mask of a push or pull, the name of the other stack pointer and
    /// whether it is a push.
    Stack(u8, &'static str, bool),
    /// A register, its bit, the bit of the byte and its place in the page.
    Bit(&'static str, u8, u8, u8),
}

/// An operand in memory.
enum Address {
    Direct(u8),
    Extended(u16),
    Indexed(Index, bool),
}

/// An indexed operand, without the brackets of an indirect one.
enum Index {
    /// `05h,X`: a distance with its digits.
    Offset(i32, u32, &'static str),
    /// `A,X`
    Register(&'static str, &'static str),
    /// `,X`, with the signs in front of and behind the register.
    Step(&'static str, &'static str, &'static str),
    /// `1234h,PCR`: the address that the distance makes.
    Relative(u16),
    /// `1234h`, only indirect.
    Fixed(u16),
}

struct Reader<'a> {
    bytes: &'a [u8],
    at: usize,
    address: u16,
    /// The processor is a 6309.
    newer: bool,
}

impl Reader<'_> {
    fn byte(&mut self) -> Result<u8, Fail> {
        let byte = self.bytes.get(self.at).copied().ok_or(Fail::Truncated)?;
        self.at += 1;
        Ok(byte)
    }

    /// The high byte comes first.
    fn word(&mut self) -> Result<u16, Fail> {
        Ok(u16::from_be_bytes([self.byte()?, self.byte()?]))
    }

    /// A signed distance of one or two bytes.
    fn distance(&mut self, size: usize) -> Result<i16, Fail> {
        Ok(if size == 1 {
            i16::from(self.byte()? as i8)
        } else {
            self.word()? as i16
        })
    }

    /// The address behind the bytes read so far.
    fn next(&self) -> u16 {
        self.address.wrapping_add(self.at as u16)
    }

    /// Only the 6309 has this part.
    fn newer(&self) -> Result<(), Fail> {
        if self.newer {
            Ok(())
        } else {
            Err(Fail::Unknown)
        }
    }

    fn instruction(&mut self) -> Result<([&'static str; 2], Shown), Fail> {
        let mut op = self.byte()?;
        let mut page = 0;
        if matches!(op, 0x10 | 0x11) {
            let second = self.byte()?;
            if matches!(second, 0x10 | 0x11) {
                // Another prefix starts the next row.
                self.at = 1;
                return Err(Fail::Undefined);
            }
            (page, op) = (op, second);
        }
        let opcode = find(page, op).ok_or(Fail::Undefined)?;
        if opcode.newer {
            self.newer()?;
        }
        let shown = match opcode.operand {
            Operand::None => Shown::Nothing,
            Operand::Immediate(size) => {
                let mut value = 0;
                for _ in 0..size {
                    value = value << 8 | u32::from(self.byte()?);
                }
                Shown::Immediate(value, 2 * size as u32)
            }
            Operand::Memory(place, kind) => Shown::Address(self.memory(place)?, kind),
            Operand::Relative(size, kind) => {
                let distance = self.distance(size)?;
                Shown::Target(self.next().wrapping_add_signed(distance), kind)
            }
            Operand::Registers => {
                let pair = self.byte()?;
                let (first, second) = (self.register(pair >> 4)?, self.register(pair & 15)?);
                Shown::Registers([first, "", second, ""])
            }
            Operand::Stack(other, push) => Shown::Stack(self.byte()?, other, push),
            Operand::Masked(place) => {
                let mask = self.byte()?;
                Shown::Masked(mask, self.memory(place)?)
            }
            Operand::Bit => {
                let choice = self.byte()?;
                let register = match choice >> 6 {
                    0 => "CC",
                    1 => "A",
                    2 => "B",
                    _ => return Err(Fail::Undefined),
                };
                Shown::Bit(register, choice >> 3 & 7, choice & 7, self.byte()?)
            }
            Operand::Transfer(first, second) => {
                let pair = self.byte()?;
                let register = |number: u8| match number {
                    0..=4 => Ok(REGISTERS[usize::from(number)]),
                    // The register that is always zero.
                    12 | 13 => Ok("0"),
                    _ => Err(Fail::Undefined),
                };
                Shown::Registers([register(pair >> 4)?, first, register(pair & 15)?, second])
            }
        };
        Ok((opcode.name, shown))
    }

    /// The register `number` of `EXG`, `TFR` and the like.
    fn register(&self, number: u8) -> Result<&'static str, Fail> {
        if matches!(number, 6 | 7 | 12..) {
            self.newer()?;
        }
        Ok(REGISTERS[usize::from(number & 15)])
    }

    fn memory(&mut self, place: Memory) -> Result<Address, Fail> {
        Ok(match place {
            Memory::Direct => Address::Direct(self.byte()?),
            Memory::Extended => Address::Extended(self.word()?),
            Memory::Indexed => {
                let post = self.byte()?;
                let base = ["X", "Y", "U", "S"][usize::from(post >> 5 & 3)];
                if post & 0x80 == 0 {
                    // Five bits with a sign.
                    let distance = i32::from((post << 3) as i8 >> 3);
                    return Ok(Address::Indexed(Index::Offset(distance, 2, base), false));
                }
                let indirect = post & 0x10 != 0;
                Address::Indexed(self.indexed(post, base, indirect)?, indirect)
            }
        })
    }

    /// The operand of a post byte with bit 7.
    fn indexed(&mut self, post: u8, base: &'static str, indirect: bool) -> Result<Index, Fail> {
        // The forms with `W` have the numbers that the 6809 does not use.
        match post {
            0x8f | 0x90 => return self.newer().map(|()| Index::Step("", "W", "")),
            0xaf | 0xb0 => {
                self.newer()?;
                return Ok(Index::Offset(self.word()?.into(), 4, "W"));
            }
            0xcf | 0xd0 => return self.newer().map(|()| Index::Step("", "W", "++")),
            0xef | 0xf0 => return self.newer().map(|()| Index::Step("--", "W", "")),
            _ => {}
        }
        Ok(match post & 15 {
            0 if !indirect => Index::Step("", base, "+"),
            1 => Index::Step("", base, "++"),
            2 if !indirect => Index::Step("-", base, ""),
            3 => Index::Step("--", base, ""),
            4 => Index::Step("", base, ""),
            5 => Index::Register("B", base),
            6 => Index::Register("A", base),
            7 => {
                self.newer()?;
                Index::Register("E", base)
            }
            8 => Index::Offset(self.distance(1)?.into(), 2, base),
            // A table is often at the address in the instruction, so all 16 bits
            // are a number without a sign.
            9 => Index::Offset(self.word()?.into(), 4, base),
            10 => {
                self.newer()?;
                Index::Register("F", base)
            }
            11 => Index::Register("D", base),
            size @ (12 | 13) => {
                let distance = self.distance(usize::from(size - 11))?;
                Index::Relative(self.next().wrapping_add_signed(distance))
            }
            14 => {
                self.newer()?;
                Index::Register("W", base)
            }
            _ if post == 0x9f => Index::Fixed(self.word()?),
            _ => return Err(Fail::Undefined),
        })
    }
}

impl Shown {
    fn write(self, out: &mut Instruction) {
        match self {
            Self::Nothing => {}
            Self::Immediate(value, digits) => immediate(out, value, digits),
            Self::Address(address, kind) => address.write(kind, out),
            Self::Masked(mask, address) => {
                immediate(out, mask.into(), 2);
                // `TIM` only reads, and the others change the byte.
                address.write(Kind::Write, out);
            }
            Self::Target(address, kind) => {
                out.separate();
                target(out, address, kind);
            }
            Self::Registers([first, sign, second, other]) => {
                for (name, sign) in [(first, sign), (second, other)] {
                    out.register(name);
                    out.push(sign);
                }
            }
            Self::Stack(0, ..) => immediate(out, 0, 2),
            Self::Stack(mask, other, push) => {
                // The order of a push. A pull has the other one.
                let mut names = [
                    (0x80, "PC"),
                    (0x40, other),
                    (0x20, "Y"),
                    (0x10, "X"),
                    (0x08, "DP"),
                    // `D` is `A` and `B`.
                    (0x06, "D"),
                    (0x04, "B"),
                    (0x02, "A"),
                    (0x01, "CC"),
                ];
                if !push {
                    names.reverse();
                }
                let both = mask & 6 == 6;
                for (bits, name) in names {
                    let half = bits == 2 || bits == 4;
                    if mask & bits == bits && !(both && half) {
                        out.register(name);
                    }
                }
            }
            Self::Bit(register, from, to, place) => {
                out.register(register);
                for bit in [from, to] {
                    out.separate();
                    out.part(Role::Immediate, |out| out.push_decimal(bit.into()));
                }
                Address::Direct(place).write(Kind::Read, out);
            }
        }
    }
}

impl Address {
    fn write(self, kind: Kind, out: &mut Instruction) {
        out.separate();
        match self {
            // Its page is in a register, so it has no target.
            Self::Direct(low) => hex(out, Role::Address, low.into(), 2),
            Self::Extended(address) => target(out, address, kind),
            Self::Indexed(index, indirect) => {
                if indirect {
                    out.push("[");
                }
                index.write(if indirect { pointer(kind) } else { kind }, out);
                if indirect {
                    out.push("]");
                }
            }
        }
    }
}

/// How an instruction uses the pointer of an indirect operand.
fn pointer(kind: Kind) -> Kind {
    match kind {
        Kind::Jump | Kind::Call => Kind::Vector,
        _ => Kind::Read,
    }
}

impl Index {
    fn write(self, kind: Kind, out: &mut Instruction) {
        match self {
            Self::Offset(distance, digits, base) => {
                if distance < 0 {
                    out.push("-");
                }
                hex(out, Role::Immediate, distance.unsigned_abs(), digits);
                out.push(",");
                register(out, base);
            }
            Self::Register(index, base) => {
                register(out, index);
                out.push(",");
                register(out, base);
            }
            Self::Step(before, base, behind) => {
                out.push(",");
                out.push(before);
                register(out, base);
                out.push(behind);
            }
            Self::Relative(address) => {
                target(out, address, kind);
                out.push(",");
                register(out, "PCR");
            }
            Self::Fixed(address) => target(out, address, kind),
        }
    }
}

const REGISTERS: [&str; 16] = [
    "D", "X", "Y", "U", "S", "PC", "W", "V", "A", "B", "CC", "DP", "0", "0", "E", "F",
];
const DIGITS: [&str; 16] = [
    "0", "1", "2", "3", "4", "5", "6", "7", "8", "9", "A", "B", "C", "D", "E", "F",
];

fn register(out: &mut Instruction, name: &str) {
    out.part(Role::Register, |out| out.push(name));
}

fn immediate(out: &mut Instruction, value: u32, digits: u32) {
    out.separate();
    out.push("#");
    hex(out, Role::Immediate, value, digits);
}

fn target(out: &mut Instruction, address: u16, kind: Kind) {
    hex(out, Role::Address, address.into(), 4);
    out.target(kind, address.into());
}

/// All `digits` of `value` and `h`, and a `0` in front of a letter.
fn hex(out: &mut Instruction, role: Role, value: u32, digits: u32) {
    out.part(role, |out| {
        if value >> (4 * (digits - 1)) & 15 > 9 {
            out.push("0");
        }
        for place in (0..digits).rev() {
            out.push(DIGITS[(value >> (4 * place) & 15) as usize]);
        }
        out.push("h");
    });
}
