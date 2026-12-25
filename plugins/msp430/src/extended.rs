//! What the MSP430X adds: the address instructions, `CALLA`, `PUSHM`, `POPM`
//! and the extension words.

use hiewbie_decoder_guest::Kind;

use super::{
    CG, Found, Operand, PC, Reader, Row, SP, Size, add, double, indexed, name, register, single,
};

/// The bit of an extension word that selects words and bytes over 20 bits.
pub const WIDTH: u16 = 0x40;

/// The size of an instruction with an extension word, or `None` for the
/// reserved combination.
pub fn size(extension: u16, byte: bool) -> Option<Size> {
    match (extension & WIDTH != 0, byte) {
        (false, false) => None,
        (false, true) => Some(Size::Address),
        (true, false) => Some(Size::Word),
        (true, true) => Some(Size::Byte),
    }
}

/// The part of an extension word for registers: how often the instruction runs
/// and whether it takes the carry as 0.
#[derive(Clone, Copy)]
pub struct Repeat {
    zero_carry: bool,
    /// The register with the count, or the count itself.
    by_register: bool,
    value: u8,
}

impl Repeat {
    pub fn of(extension: u16) -> Result<Self, &'static str> {
        if extension & 0x0600 != 0 {
            return Err("extension word");
        }
        Ok(Self {
            zero_carry: extension & 0x0100 != 0,
            by_register: extension & 0x80 != 0,
            value: (extension & 15) as u8,
        })
    }

    /// Whether there is something to write in front of the instruction.
    const fn shown(self) -> bool {
        self.zero_carry || self.by_register || self.value != 0
    }

    /// Give a row its repetition. A rotate through a carry of 0 has a name of
    /// its own, `RRUX`.
    pub(super) fn apply(mut self, mut row: Row) -> Row {
        if self.zero_carry && row.name == "RRCX" {
            row.name = "RRUX";
            self.zero_carry = false;
        }
        row.repeat = self.shown().then_some(self);
        row
    }

    /// `RPT #4` or `RPTZ R5` in two parts.
    pub fn text(self) -> [&'static str; 2] {
        const COUNTS: [&str; 16] = [
            "#1", "#2", "#3", "#4", "#5", "#6", "#7", "#8", "#9", "#10", "#11", "#12", "#13",
            "#14", "#15", "#16",
        ];
        let prefix = if self.zero_carry { "RPTZ " } else { "RPT " };
        let count = if self.by_register {
            register(self.value)
        } else {
            name(&COUNTS, self.value.into())
        };
        [prefix, count]
    }
}

/// An extension word in front of an instruction with one or two operands.
pub(super) fn word(extension: u16, reader: &mut Reader<'_>) -> Option<Found> {
    const INVALID: Found = Err("extension word");
    if extension & 0x0030 != 0 {
        return Some(INVALID);
    }
    let word = reader.word()?;
    let found = match word {
        // Not `CALL` and `RETI`.
        0x1000..=0x127f => single(word, Some(extension), reader)?,
        0x4000..=0xffff => double(word, Some(extension), reader)?,
        _ => INVALID,
    };
    Some(found)
}

/// The instructions that have 0 in their first four bits.
pub(super) fn address(word: u16, reader: &mut Reader<'_>) -> Option<Row> {
    let from = (word >> 8 & 15) as u8;
    let form = word >> 4 & 15;
    let to = (word & 15) as u8;
    // Bits 19 to 16 of an address or an immediate stand in place of a register.
    let long =
        |high: u8, reader: &mut Reader<'_>| Some(u32::from(high) << 16 | u32::from(reader.word()?));
    // A signed index of 16 bits.
    let index = |number: u8, reader: &mut Reader<'_>| {
        let at = reader.here();
        let word = reader.word()?;
        Some(if number == PC {
            let distance = i32::from(word as i16) as u32 & 0xf_ffff;
            Operand::Symbolic(reader.far(at, distance))
        } else {
            Operand::Indexed {
                index: word.into(),
                wide: false,
                register: number,
            }
        })
    };
    let target = Operand::Register(to);
    Some(
        match form {
            0 => moved(Operand::Indirect(from), target),
            1 => moved(Operand::Increment(from), target),
            2 => moved(Operand::Absolute(long(from, reader)?), target),
            3 => moved(index(from, reader)?, target),
            4 | 5 => rotation(word),
            6 => moved(
                Operand::Register(from),
                Operand::Absolute(long(to, reader)?),
            ),
            7 => moved(Operand::Register(from), index(to, reader)?),
            8..=11 => arithmetic(form, Operand::Immediate(long(from, reader)?), to),
            _ => arithmetic(form, Operand::Register(from), to),
        }
        .extended(),
    )
}

/// `MOVA`, or the instruction that the guide makes of it.
fn moved(source: Operand, destination: Operand) -> Row {
    if destination == Operand::Register(PC) {
        return if source == Operand::Increment(SP) {
            Row::new("RETA")
        } else {
            Row::new("BRA").to(Kind::Jump, source)
        };
    }
    Row::new("MOVA")
        .uses(Kind::Read, source)
        .uses(Kind::Write, destination)
        .with(source)
        .with(destination)
}

/// `MOVA`, `CMPA`, `ADDA` and `SUBA` with an immediate or a register.
fn arithmetic(form: u16, source: Operand, to: u8) -> Row {
    const MOVA: u16 = 0;
    const CMPA: u16 = 1;
    const ADDA: u16 = 2;
    const SUBA: u16 = 3;
    const NAMES: [&str; 4] = ["MOVA", "CMPA", "ADDA", "SUBA"];
    let operation = form & 3;
    let destination = Operand::Register(to);
    // R3 stands for 2 in `ADDA` and `SUBA` and for 0 in the others. The compiler
    // of TI writes `INCDA` and `DECDA` with it, in one word.
    let value = match source {
        Operand::Immediate(value) => Some(value),
        Operand::Register(CG) => Some(if operation >= ADDA { 2 } else { 0 }),
        _ => None,
    };
    if operation == MOVA {
        return match value {
            Some(0) if to != PC => Row::new("CLRA").with(destination),
            _ => moved(source, destination),
        };
    }
    let alias = match (operation, value) {
        (CMPA, Some(0)) => Some("TSTA"),
        (ADDA, Some(2)) => Some("INCDA"),
        (SUBA, Some(2)) => Some("DECDA"),
        _ => None,
    };
    match alias {
        Some(alias) => Row::new(alias).with(destination),
        None => Row::new(name(&NAMES, operation.into()))
            .with(source)
            .with(destination),
    }
}

/// `RRCM`, `RRAM`, `RLAM` and `RRUM` by 1 to 4 bits.
fn rotation(word: u16) -> Row {
    const NAMES: [&str; 4] = ["RRCM", "RRAM", "RLAM", "RRUM"];
    let count = (word >> 10 & 3) as u8 + 1;
    let size = if word & 0x10 == 0 {
        Size::Address
    } else {
        Size::Word
    };
    Row::new(name(&NAMES, (word >> 8 & 3).into()))
        .sized(size)
        .with(Operand::Count(count))
        .with(Operand::Register(word as u8 & 15))
}

/// `CALLA`, whose opcodes follow `RETI`.
pub(super) fn calla(word: u16, reader: &mut Reader<'_>) -> Option<Found> {
    let field = (word & 15) as u8;
    let high = Some(u32::from(field));
    let operand = match word >> 4 & 15 {
        4 => Operand::Register(field),
        5 => {
            let at = reader.here();
            let index = reader.word()?;
            if field == PC {
                let distance = i32::from(index as i16) as u32 & 0xf_ffff;
                Operand::Symbolic(reader.far(at, distance))
            } else {
                Operand::Indexed {
                    index: index.into(),
                    wide: false,
                    register: field,
                }
            }
        }
        6 => Operand::Indirect(field),
        7 => Operand::Increment(field),
        // `&ADDR` and an address relative to the program counter.
        8 => indexed(reader, super::SR, high)?,
        9 => indexed(reader, PC, high)?,
        11 => Operand::Immediate(u32::from(field) << 16 | u32::from(reader.word()?)),
        _ => return Some(Err("reserved")),
    };
    Some(Ok(Row::new("CALLA").to(Kind::Call, operand).extended()))
}

/// `PUSHM` and `POPM`, which move up to 16 registers.
pub(super) fn multiple(word: u16) -> Found {
    let pops = word & 0x0200 != 0;
    let size = if word & 0x0100 == 0 {
        Size::Address
    } else {
        Size::Word
    };
    let count = (word >> 4 & 15) as u8 + 1;
    let field = (word & 15) as u8;
    // The field has the first register that moves: the highest one of `PUSHM`
    // and the lowest one of `POPM`. The instruction names the highest.
    let highest = if pops {
        field + count - 1
    } else if field + 1 >= count {
        field
    } else {
        return Err("register range");
    };
    if highest > 15 {
        return Err("register range");
    }
    let mut row = Row::new(if pops { "POPM" } else { "PUSHM" })
        .sized(size)
        .extended();
    add(&mut row.operands, Operand::Count(count));
    add(&mut row.operands, Operand::Register(highest));
    Ok(row)
}
