//! IA-64 instructions in the syntax of GNU objdump, written from the Intel
//! Itanium Architecture Software Developer's Manual, volume 3, revision 2.3,
//! and its Specification Update 248699-014.
//!
//! A bundle of 16 bytes holds a template and three slots of 41 bits. Each slot
//! is a row that starts at the byte with its first bit: slot 0 has the first 5
//! bytes, slot 1 the next 5 and slot 2 the last 6. An L+X instruction takes
//! the last two rows as one of 11 bytes.

use hiewbie_decoder_guest::{Code, Instruction, Kind, Role};

// The paths also hold where another crate includes this file.
#[path = "branch.rs"]
mod branch;
#[path = "float.rs"]
mod float;
#[path = "integer.rs"]
mod integer;
#[path = "memory.rs"]
mod memory;

/// There is one profile, and a header does not say more.
pub fn profile(_format: i32, _subtype: i32, _flags: u32, _layout: i32) -> i32 {
    -1
}

/// `None` is a reserved encoding.
type Known = Option<()>;

#[derive(Clone, Copy, Eq, PartialEq)]
enum Unit {
    M,
    I,
    F,
    B,
    X,
}

impl Unit {
    const fn letter(self) -> &'static str {
        match self {
            Self::M => "M ",
            Self::I => "I ",
            Self::F => "F ",
            Self::B => "B ",
            Self::X => "X ",
        }
    }
}

/// The units of a template and the slots with a stop behind them, as bits.
const fn template(number: u8) -> Option<([Unit; 3], u8)> {
    use Unit::{B, F, I, M, X};
    let end = (number & 1) << 2;
    Some(match number {
        0x00 | 0x01 => ([M, I, I], end),
        0x02 | 0x03 => ([M, I, I], end | 2),
        0x04 | 0x05 => ([M, X, X], end),
        0x08 | 0x09 => ([M, M, I], end),
        0x0a | 0x0b => ([M, M, I], end | 1),
        0x0c | 0x0d => ([M, F, I], end),
        0x0e | 0x0f => ([M, M, F], end),
        0x10 | 0x11 => ([M, I, B], end),
        0x12 | 0x13 => ([M, B, B], end),
        0x16 | 0x17 => ([B, B, B], end),
        0x18 | 0x19 => ([M, M, B], end),
        0x1c | 0x1d => ([M, F, B], end),
        _ => return None,
    })
}

const BUNDLE: usize = 16;
/// Where the row of each slot starts in the bundle.
const ROWS: [usize; 4] = [0, 5, 10, BUNDLE];

/// The 41 bits of an instruction.
#[derive(Clone, Copy)]
struct Slot(u64);

impl Slot {
    const fn field(self, low: u32, count: u32) -> u64 {
        self.0 >> low & ((1 << count) - 1)
    }

    const fn bit(self, low: u32) -> bool {
        self.field(low, 1) != 0
    }

    const fn opcode(self) -> u64 {
        self.field(37, 4)
    }

    /// The qualifying predicate.
    const fn predicate(self) -> u64 {
        self.field(0, 6)
    }

    const fn r1(self) -> u64 {
        self.field(6, 7)
    }

    const fn r2(self) -> u64 {
        self.field(13, 7)
    }

    const fn r3(self) -> u64 {
        self.field(20, 7)
    }

    const fn p1(self) -> u64 {
        self.field(6, 6)
    }

    const fn p2(self) -> u64 {
        self.field(27, 6)
    }

    /// `s` and `imm20b` in bundles, the distance of most branches.
    const fn distance(self) -> i64 {
        signed(self.field(36, 1) << 20 | self.field(13, 20), 21) << 4
    }

    /// `i` and `imm20a`.
    const fn immediate21(self) -> u64 {
        self.field(36, 1) << 20 | self.field(6, 20)
    }
}

/// The value of the low `count` bits with a sign.
const fn signed(value: u64, count: u32) -> i64 {
    ((value << (64 - count)) as i64) >> (64 - count)
}

const DIGITS: [&str; 10] = ["0", "1", "2", "3", "4", "5", "6", "7", "8", "9"];

fn digit(value: u64) -> &'static str {
    DIGITS.get(value as usize % 10).copied().unwrap_or_default()
}

/// The entry of a table with names; an empty one is a reserved encoding.
fn name<const N: usize>(names: &[&'static str; N], index: u64) -> Option<&'static str> {
    let name = usize::try_from(index)
        .ok()
        .and_then(|index| names.get(index))?;
    (!name.is_empty()).then_some(name)
}

/// The row that a slot is written to.
struct Row<'a> {
    out: &'a mut Instruction,
    length: usize,
    unit: Unit,
    slot: Slot,
    /// The address of the bundle, the base of all distances.
    bundle: u64,
    separator: &'static str,
}

impl Row<'_> {
    /// Start the text with the unit, the predicate and the mnemonic.
    fn start(&mut self, mnemonic: &[&str]) {
        let predicate = self.slot.predicate();
        let head = if predicate == 0 {
            ["", "", "", ""]
        } else {
            ["(p", digit(predicate / 10), digit(predicate), ") "]
        };
        let mut parts = [""; 16];
        let text = [self.unit.letter()].into_iter().chain(head);
        for (place, part) in parts.iter_mut().zip(text.chain(mnemonic.iter().copied())) {
            *place = part;
        }
        self.out.start_with(self.length, &parts);
        self.separator = " ";
    }

    /// The operands that follow are sources.
    fn from(&mut self) {
        self.separator = "=";
    }

    fn operand(&mut self) {
        self.out.push(self.separator);
        self.separator = ",";
    }

    fn register(&mut self, kind: &str, number: u64) {
        self.operand();
        self.out.part(Role::Register, |text| {
            text.push(kind);
            text.push_decimal(number as i64);
        });
    }

    fn r(&mut self, number: u64) {
        self.register("r", number);
    }

    fn f(&mut self, number: u64) {
        self.register("f", number);
    }

    fn p(&mut self, number: u64) {
        self.register("p", number);
    }

    fn b(&mut self, number: u64) {
        self.register("b", number);
    }

    /// A register with a name, or `kind` and its number.
    fn special(&mut self, kind: &str, name: Option<&str>, number: u64) {
        match name {
            None => self.register(kind, number),
            Some(name) => {
                self.operand();
                self.out.part(Role::Register, |text| {
                    text.push(kind);
                    text.push(".");
                    text.push(name);
                });
            }
        }
    }

    fn named(&mut self, name: &str) {
        self.operand();
        self.out.part(Role::Register, |text| text.push(name));
    }

    /// The memory at the address in a register, or one of an array of
    /// registers such as `pmc[r3]`.
    fn indirect(&mut self, array: &str, number: u64) {
        self.operand();
        self.out.push(array);
        self.out.push("[");
        self.out.part(Role::Register, |text| {
            text.push("r");
            text.push_decimal(number as i64);
        });
        self.out.push("]");
    }

    fn memory(&mut self, number: u64) {
        self.indirect("", number);
    }

    fn decimal(&mut self, value: i64) {
        self.operand();
        self.out
            .part(Role::Immediate, |text| text.push_decimal(value));
    }

    fn hex(&mut self, value: u64) {
        self.operand();
        self.out.part(Role::Immediate, |text| text.push_hex(value));
    }

    fn word(&mut self, word: &str) {
        self.operand();
        self.out.push(word);
    }

    /// An address without a key, such as the place of a branch in a hint.
    fn address(&mut self, distance: i64) -> u64 {
        let address = self.bundle.wrapping_add_signed(distance);
        self.operand();
        self.out.part(Role::Address, |text| text.push_hex(address));
        address
    }

    fn branch(&mut self, kind: Kind, distance: i64) {
        let address = self.address(distance);
        self.out.target(kind, address);
    }
}

pub fn decode(code: &Code<'_>, out: &mut Instruction) {
    let at = code.address as usize % BUNDLE;
    let rest = code.bytes.len();
    let Some(slot) = ROWS.iter().position(|&row| row == at) else {
        // Between two rows: go on at the next one.
        let next = ROWS.iter().find(|&&row| row > at).copied();
        let length = next.unwrap_or(BUNDLE) - at;
        return if length > rest {
            out.truncated(rest);
        } else {
            out.unknown(length);
        };
    };
    // The bytes of the bundle in front of this row.
    let front = code.before.len().checked_sub(at);
    let Some(front) = front.and_then(|start| code.before.get(start..)) else {
        let length = ROWS.get(slot + 1).copied().unwrap_or(BUNDLE) - at;
        return out.unknown(length.min(rest));
    };
    let mut bytes = [0; BUNDLE];
    for (place, byte) in bytes.iter_mut().zip(front.iter().chain(code.bytes)) {
        *place = *byte;
    }
    let number = bytes.first().copied().unwrap_or(0) & 0x1f;
    let Some((units, stops)) = template(number) else {
        // A reserved template: the bundle has no slots.
        let length = BUNDLE - at;
        return if length > rest {
            out.truncated(rest);
        } else {
            out.undefined(length);
        };
    };
    let unit = units.get(slot).copied().unwrap_or(Unit::X);
    // The row of an L+X instruction ends with slot 2.
    let last = if unit == Unit::X { 2 } else { slot };
    let length = ROWS.get(last + 1).copied().unwrap_or(BUNDLE) - at;
    // The last bits of a slot can be in the first byte of the next row.
    if (5 + 41 * (last + 1)).div_ceil(8) - at > rest {
        return out.truncated(rest);
    }
    if unit == Unit::X && slot == 2 {
        return out.unknown(length);
    }
    let bits = u128::from_le_bytes(bytes);
    let slot_bits = |slot: usize| Slot((bits >> (5 + 41 * slot)) as u64 & ((1 << 41) - 1));
    let mut row = Row {
        out,
        length,
        unit,
        slot: slot_bits(last),
        bundle: code.address.wrapping_sub(at as u64),
        separator: " ",
    };
    let known = match unit {
        Unit::M => memory::decode(&mut row),
        Unit::I => integer::decode(&mut row),
        Unit::F => float::decode(&mut row),
        Unit::B => branch::decode(&mut row),
        Unit::X => branch::long(&mut row, slot_bits(1).0),
    };
    match known {
        Some(()) if stops >> last & 1 != 0 => out.push(" ;;"),
        Some(()) => {}
        None => out.unknown(length),
    }
}
