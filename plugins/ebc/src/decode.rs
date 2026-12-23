//! EFI Byte Code from the "EFI Byte Code Virtual Machine" chapter of the UEFI
//! Specification.
//!
//! An instruction has an opcode byte, an operand byte and up to two data
//! fields, so the first two bytes give its length. The two high bits of the
//! opcode byte select sizes and the presence of the fields.

use hiewbie_decoder_guest::{Code, Instruction, Kind, Role};

/// Instructions are a multiple of this length.
const UNIT: usize = 2;

const REGISTERS: [&str; 8] = ["R0", "R1", "R2", "R3", "R4", "R5", "R6", "R7"];
const CONDITIONS: [&str; 5] = ["eq", "lte", "gte", "ulte", "ugte"];
/// Opcodes 0Ah to 1Ch: operations with two operands.
const OPERATIONS: [&str; 19] = [
    "NOT", "NEG", "ADD", "SUB", "MUL", "MULU", "DIV", "DIVU", "MOD", "MODU", "AND", "OR", "XOR",
    "SHL", "SHR", "ASHR", "EXTNDB", "EXTNDW", "EXTNDD",
];
/// The letters for 1, 2, 4 and 8 bytes.
const SIZES: [&str; 4] = ["b", "w", "d", "q"];

/// Bits of the operand byte.
const INDIRECT_1: u8 = 0x08;
const INDIRECT_2: u8 = 0x80;
const RELATIVE: u8 = 0x10;
const NATIVE: u8 = 0x20;

/// A header names no version of the virtual machine, and there is only one.
pub fn profile(_format: i32, _subtype: i32, _flags: u32, _layout: i32) -> i32 {
    -1
}

/// The first two bytes of an instruction.
#[derive(Clone, Copy)]
struct Head {
    opcode: u8,
    /// Bits 7 and 6 of the opcode byte.
    high: bool,
    low: bool,
    operands: u8,
}

/// What a data field after the operand byte means.
#[derive(Clone, Copy)]
enum Field {
    None,
    /// A natural index of this many bytes.
    Index(usize),
    /// A signed number of this many bytes.
    Signed(usize),
    /// An unsigned number of 2 bytes.
    Unsigned,
}

impl Field {
    fn size(self) -> usize {
        match self {
            Self::None => 0,
            Self::Index(size) | Self::Signed(size) => size,
            Self::Unsigned => 2,
        }
    }
}

/// The value of a data field.
#[derive(Clone, Copy)]
enum Value {
    None,
    Index {
        negative: bool,
        natural: u64,
        constant: u64,
    },
    Number(i64),
}

impl Head {
    fn indirect_1(self) -> bool {
        self.operands & INDIRECT_1 != 0
    }

    fn indirect_2(self) -> bool {
        self.operands & INDIRECT_2 != 0
    }

    /// The width in bytes that bits 7 and 6 select, or `None` for the
    /// reserved value.
    fn width(self) -> Option<usize> {
        match (self.high, self.low) {
            (false, false) => None,
            (false, true) => Some(2),
            (true, false) => Some(4),
            (true, true) => Some(8),
        }
    }

    /// `32` or `64` from bit 6.
    fn bits(self) -> &'static str {
        if self.low { "64" } else { "32" }
    }

    /// The field of 2 bytes that bit 7 announces: an index of an indirect
    /// operand or a number that the VM adds to a direct one.
    fn optional(self, indirect: bool) -> Field {
        match (self.high, indirect) {
            (false, _) => Field::None,
            (true, true) => Field::Index(2),
            (true, false) => Field::Signed(2),
        }
    }

    /// The index of 2 bytes of operand 1 in the instructions with an
    /// immediate. A direct operand has none.
    fn index_1(self, present: u8) -> Option<Field> {
        match (self.operands & present != 0, self.indirect_1()) {
            (false, _) => Some(Field::None),
            (true, true) => Some(Field::Index(2)),
            (true, false) => None,
        }
    }

    /// The data fields, or `None` for an encoding that the specification
    /// reserves.
    fn fields(self) -> Option<[Field; 2]> {
        let reserved = |bits: u8| self.operands & bits != 0;
        let fields = match self.opcode {
            0x00 if !self.high && !self.low && matches!(self.operands, 0 | 1 | 3..=6) => {
                [Field::None; 2]
            }
            0x01 | 0x03 => {
                let unused = if self.opcode == 0x01 { 0x20 } else { 0xc0 };
                if reserved(unused) {
                    return None;
                }
                let field = match (self.high, self.low) {
                    (true, true) => Field::Signed(8),
                    (true, false) if self.indirect_1() => Field::Index(4),
                    (true, false) => Field::Signed(4),
                    (false, false) => Field::None,
                    // The 64-bit form needs its immediate.
                    (false, true) => return None,
                };
                [field, Field::None]
            }
            0x02 => [Field::None; 2],
            0x04 if !self.high && !self.low && self.operands == 0 => [Field::None; 2],
            0x05..=0x09 if !reserved(INDIRECT_1) => [Field::None, self.optional(self.indirect_2())],
            // DIVU and MODU add an unsigned number.
            0x11 | 0x13 if self.high && !self.indirect_2() => [Field::None, Field::Unsigned],
            0x0a..=0x1c => [Field::None, self.optional(self.indirect_2())],
            0x1d..=0x26 | 0x28 | 0x32 | 0x33 => {
                let size = match self.opcode {
                    0x1d..=0x20 | 0x25 | 0x32 => 2,
                    0x28 => 8,
                    _ => 4,
                };
                let first = match (self.high, self.indirect_1()) {
                    (false, _) => Field::None,
                    (true, true) => Field::Index(size),
                    (true, false) => return None,
                };
                let signed = matches!(self.opcode, 0x25 | 0x26) && !self.indirect_2();
                let second = match (self.low, signed) {
                    (false, _) => Field::None,
                    (true, false) => Field::Index(size),
                    (true, true) => Field::Signed(size),
                };
                [first, second]
            }
            // Only the flags can be loaded.
            0x29 if !self.high && !self.low && !reserved(0x8f) => [Field::None; 2],
            0x2a if !self.high && !self.low && !reserved(0xe8) => [Field::None; 2],
            0x2b | 0x2c if !reserved(0xf0) => [self.optional(self.indirect_1()), Field::None],
            0x35 | 0x36 if !self.low && !reserved(0xf0) => {
                [self.optional(self.indirect_1()), Field::None]
            }
            0x2d..=0x31 if !reserved(0xe0) => [
                self.index_1(0x10)?,
                Field::Signed(if self.high { 4 } else { 2 }),
            ],
            0x37 if !reserved(0x80) => [self.index_1(0x40)?, Field::Signed(self.width()?)],
            0x38 if !reserved(0xb0) => [self.index_1(0x40)?, Field::Index(self.width()?)],
            0x39 if !reserved(0xb0) => [self.index_1(0x40)?, Field::Signed(self.width()?)],
            _ => return None,
        };
        Some(fields)
    }
}

/// Read a field at `offset`. `None` is a reserved index encoding.
fn read(bytes: &[u8], offset: usize, field: Field) -> Option<Value> {
    let size = field.size();
    let mut raw = 0u64;
    for &byte in bytes.get(offset..offset + size)?.iter().rev() {
        raw = raw << 8 | u64::from(byte);
    }
    let bits = 8 * size as u32;
    Some(match field {
        Field::None => Value::None,
        Field::Unsigned => Value::Number(raw as i64),
        Field::Signed(_) => Value::Number((raw << (64 - bits)) as i64 >> (64 - bits)),
        Field::Index(_) => {
            // From the top: the sign, three bits with the width of the
            // natural units, the constant units and the natural units.
            let room = bits - 4;
            let width = (raw >> room & 7) as u32 * size as u32;
            if width > room {
                return None;
            }
            let units = raw & ((1 << room) - 1);
            Value::Index {
                negative: raw >> (bits - 1) != 0,
                natural: units & ((1 << width) - 1),
                constant: units >> width,
            }
        }
    })
}

fn register(number: u8) -> &'static str {
    REGISTERS
        .get(usize::from(number & 7))
        .copied()
        .unwrap_or_default()
}

/// `@R1(+1,+8)`, `R1(-16)` or `R1`.
fn operand(out: &mut Instruction, number: u8, indirect: bool, value: Value) {
    out.separate();
    if indirect {
        out.push("@");
    }
    out.part(Role::Register, |out| out.push(register(number)));
    if !matches!(value, Value::None) {
        out.push("(");
        out.part(Role::Immediate, |out| signed(out, value));
        out.push(")");
    }
}

/// `+1,+8` or `-16`.
fn signed(out: &mut Instruction, value: Value) {
    let (negative, units) = match value {
        Value::None => return,
        Value::Number(number) => (number < 0, [number.unsigned_abs(), 0]),
        Value::Index {
            negative,
            natural,
            constant,
        } => (negative, [natural, constant]),
    };
    let count = if matches!(value, Value::Index { .. }) {
        2
    } else {
        1
    };
    for (position, &unit) in units.iter().take(count).enumerate() {
        if position > 0 {
            out.push(",");
        }
        out.push(if negative { "-" } else { "+" });
        // The units of an index have at most 60 bits, and the numbers of
        // operands at most 32.
        out.push_decimal(unit as i64);
    }
}

pub fn decode(code: &Code<'_>, out: &mut Instruction) {
    let &[first, operands, ..] = code.bytes else {
        return out.truncated(code.bytes.len());
    };
    let head = Head {
        opcode: first & 0x3f,
        high: first & 0x80 != 0,
        low: first & 0x40 != 0,
        operands,
    };
    let Some(fields) = head.fields() else {
        return out.unknown(UNIT);
    };
    let [one, two] = fields;
    let length = UNIT + one.size() + two.size();
    if code.bytes.len() < length {
        return out.truncated(code.bytes.len());
    }
    let (Some(one), Some(two)) = (
        read(code.bytes, UNIT, one),
        read(code.bytes, UNIT + one.size(), two),
    ) else {
        return out.unknown(UNIT);
    };
    write(code, head, length, [one, two], out);
}

fn write(code: &Code<'_>, head: Head, length: usize, values: [Value; 2], out: &mut Instruction) {
    let Head {
        opcode, operands, ..
    } = head;
    let [one, two] = values;
    let next = code.address.wrapping_add(length as u64);
    let list = |names: &[&'static str], first: u8| {
        names
            .get(usize::from(opcode.wrapping_sub(first)))
            .copied()
            .unwrap_or_default()
    };
    let first = |out: &mut Instruction| operand(out, operands, head.indirect_1(), one);
    let second = |out: &mut Instruction| operand(out, operands >> 4, head.indirect_2(), two);
    match opcode {
        0x00 => {
            out.start(length, "BREAK");
            out.decimal(operands.into());
        }
        0x01 => {
            let condition = condition(operands);
            let absolute = operands & RELATIVE == 0;
            out.start_with(
                length,
                &[
                    "JMP",
                    head.bits(),
                    condition,
                    if absolute { "a" } else { "" },
                ],
            );
            let kind = if condition.is_empty() {
                Kind::Jump
            } else {
                Kind::Branch
            };
            destination(head, one, next, absolute, Some(kind), out);
        }
        0x02 => {
            // The conditions are in the opcode byte.
            let condition = condition(u8::from(head.high) << 7 | u8::from(head.low) << 6);
            out.start_with(length, &["JMP8", condition]);
            let distance = i64::from(operands as i8) * 2;
            let kind = if condition.is_empty() {
                Kind::Jump
            } else {
                Kind::Branch
            };
            out.branch(kind, next.wrapping_add_signed(distance));
        }
        0x03 => {
            let native = operands & NATIVE != 0;
            // CALL64 has only absolute addresses.
            let absolute = head.low || operands & RELATIVE == 0;
            out.start_with(
                length,
                &[
                    "CALL",
                    head.bits(),
                    if native { "EX" } else { "" },
                    if absolute { "a" } else { "" },
                ],
            );
            // Native code is not EFI Byte Code, so there is nothing to follow.
            let kind = (!native).then_some(Kind::Call);
            destination(head, one, next, absolute, kind, out);
        }
        0x04 => out.start(length, "RET"),
        0x05..=0x09 => {
            out.start_with(length, &["CMP", head.bits(), list(&CONDITIONS, 0x05)]);
            first(out);
            second(out);
        }
        0x0a..=0x1c => {
            out.start_with(length, &[list(&OPERATIONS, 0x0a), head.bits()]);
            first(out);
            second(out);
        }
        0x1d..=0x28 | 0x32 | 0x33 => {
            let size = match opcode {
                0x1d | 0x21 => "b",
                0x1e | 0x22 => "w",
                0x1f | 0x23 => "d",
                0x20 | 0x24 | 0x28 => "q",
                0x25 | 0x26 => "sn",
                _ => "n",
            };
            // The specification writes the size of the index when there is
            // one, and always for MOVqq.
            let index = match opcode {
                0x28 => "q",
                _ if !head.high && !head.low => "",
                0x1d..=0x20 | 0x25 | 0x32 => "w",
                _ => "d",
            };
            out.start_with(length, &["MOV", size, index]);
            first(out);
            second(out);
        }
        0x29 => {
            out.start(length, "LOADSP");
            out.register("Flags");
            out.register(register(operands >> 4));
        }
        0x2a => {
            out.start(length, "STORESP");
            out.register(register(operands));
            out.register(if operands & 0x10 == 0 { "Flags" } else { "IP" });
        }
        0x2b | 0x2c => {
            let name = if opcode == 0x2b { "PUSH" } else { "POP" };
            out.start_with(length, &[name, head.bits()]);
            first(out);
        }
        0x35 | 0x36 => {
            out.start(length, if opcode == 0x35 { "PUSHn" } else { "POPn" });
            first(out);
        }
        0x2d..=0x31 => {
            let size = if head.high { "d" } else { "w" };
            out.start_with(
                length,
                &["CMPI", head.bits(), size, list(&CONDITIONS, 0x2d)],
            );
            first(out);
            immediate(out, two, if head.low { 8 } else { 4 });
        }
        0x37 => {
            let size = operands >> 4 & 3;
            out.start_with(length, &["MOVI", letter(size), field_letter(head)]);
            first(out);
            // The VM cuts an immediate that is longer than the move. Show all
            // of it.
            let width = head.width().unwrap_or_default();
            immediate(out, two, width.max(1 << size));
        }
        0x38 => {
            out.start_with(length, &["MOVIn", field_letter(head)]);
            first(out);
            out.separate();
            out.push("(");
            out.part(Role::Immediate, |out| signed(out, two));
            out.push(")");
        }
        _ => {
            out.start_with(length, &["MOVREL", field_letter(head)]);
            first(out);
            if let Value::Number(distance) = two {
                out.branch(Kind::Read, next.wrapping_add_signed(distance));
            }
        }
    }
}

/// `cs`, `cc` or nothing from bits 7 and 6.
fn condition(bits: u8) -> &'static str {
    match bits >> 6 {
        2 => "cc",
        3 => "cs",
        _ => "",
    }
}

fn letter(size: u8) -> &'static str {
    SIZES.get(usize::from(size)).copied().unwrap_or_default()
}

/// The letter for the size of the immediate or index in bits 7 and 6.
fn field_letter(head: Head) -> &'static str {
    letter(u8::from(head.high) << 1 | u8::from(head.low))
}

/// An immediate with its sign extended to `width` bytes.
fn immediate(out: &mut Instruction, value: Value, width: usize) {
    if let Value::Number(number) = value {
        let unused = 64 - 8 * width as u32;
        out.hex((number as u64) << unused >> unused);
    }
}

/// The operand of JMP and CALL. The VM reads R0 as zero here, so R0 with an
/// immediate is an address. `kind` is `None` for a call of native code.
fn destination(
    head: Head,
    value: Value,
    next: u64,
    absolute: bool,
    kind: Option<Kind>,
    out: &mut Instruction,
) {
    let static_target = head.low || !head.indirect_1() && head.operands & 7 == 0;
    match value {
        Value::Number(number) if static_target => {
            let address = if absolute {
                number as u64
            } else {
                next.wrapping_add_signed(number)
            };
            match kind {
                Some(kind) => out.branch(kind, address),
                None => {
                    out.separate();
                    out.part(Role::Address, |out| out.push_hex(address));
                }
            }
        }
        _ => operand(out, head.operands, head.indirect_1(), value),
    }
}
