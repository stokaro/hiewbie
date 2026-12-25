//! The instructions of the MSP430 and of its extension MSP430X in the syntax of
//! TI. The formats are those that TI's MSP430x5xx and MSP430x6xx Family User's
//! Guide (SLAU208) names, as GNU objdump and MSPDebug read them; README.md says
//! how far the guide could be read. This file has the instructions of both, and
//! `extended.rs` those of the MSP430X alone.

use hiewbie_decoder_guest::{Code, Instruction, Kind};

// The paths also hold where another crate includes this file.
#[path = "extended.rs"]
mod extended;
#[path = "operand.rs"]
mod operand;

use operand::{Operand, REGISTERS};

/// The position of the `cpu=` line of the MSP430X.
const MSP430X: usize = 1;
/// The value of `format` for ELF files.
const ELF: i32 = 1;

const PC: u8 = 0;
const SP: u8 = 1;
const SR: u8 = 2;
/// The second constant generator.
const CG: u8 = 3;

/// The addressing mode of a register, and of the constant 0. An extension word
/// has a repetition when all operands are in this mode, and bits 19 to 16 of the
/// addresses otherwise. The other constants have another mode, so the processor
/// does not repeat an instruction with one.
const REGISTER: u16 = 0;

/// The profile for an ELF file of the MSP430, from the flags of its header. GNU
/// tools write the number of a family in the low byte: 45 is the MSP430X, and
/// they have 26, 46, 47 and 54 for devices with that processor. mspgcc sets a
/// bit of its own and writes 1 for the MSP430X and 0 for the MSP430. The compiler
/// of TI and clang write 0 alone, which names no processor. The MSP430X decodes
/// the code of both.
pub fn profile(format: i32, _subtype: i32, flags: u32, _layout: i32) -> i32 {
    const MSPGCC: u32 = 0x1000_0000;
    if format != ELF {
        return -1;
    }
    let extended = match flags & 0xff {
        0 => flags & MSPGCC == 0,
        1 => flags & MSPGCC != 0,
        family => matches!(family, 26 | 45..=47 | 54),
    };
    if extended { MSP430X as i32 } else { 0 }
}

/// Decode the instruction at the start of `code`.
pub fn decode(code: &Code<'_>, out: &mut Instruction) {
    let extended = code.profile == Some(MSP430X);
    let mut reader = Reader {
        bytes: code.bytes,
        at: 0,
        address: code.address,
        extended,
    };
    match find(&mut reader) {
        Some(Ok(row)) if row.needs_extended && !extended => {
            out.unknown(reader.at);
            out.reason("MSP430X");
        }
        Some(Ok(row)) => row.write(reader.at, out),
        // The next word can start an instruction.
        Some(Err(reason)) => {
            out.undefined(2);
            out.reason(reason);
        }
        None => out.truncated(code.bytes.len()),
    }
}

/// An instruction, or why the first word is not one.
type Found = Result<Row, &'static str>;

/// `None` when the bytes end inside the instruction.
fn find(reader: &mut Reader<'_>) -> Option<Found> {
    let word = reader.word()?;
    match word {
        0x0000..=0x0fff => extended::address(word, reader).map(Ok),
        0x1000..=0x12ff => single(word, None, reader),
        0x1300 => Some(Ok(Row::new("RETI"))),
        0x1301..=0x13ff => extended::calla(word, reader),
        0x1400..=0x17ff => Some(extended::multiple(word)),
        0x1800..=0x1fff => extended::word(word, reader),
        0x2000..=0x3fff => Some(Ok(jump(word, reader))),
        _ => double(word, None, reader),
    }
}

/// The words of one instruction.
struct Reader<'a> {
    bytes: &'a [u8],
    at: usize,
    /// The address of the first word.
    address: u64,
    /// The processor is an MSP430X, with 20-bit addresses.
    extended: bool,
}

impl Reader<'_> {
    fn word(&mut self) -> Option<u16> {
        let bytes = self.bytes.get(self.at..)?.first_chunk()?;
        self.at += 2;
        Some(u16::from_le_bytes(*bytes))
    }

    /// The address of the next word, within the address space.
    fn here(&self) -> u32 {
        self.wrap(self.address.wrapping_add(self.at as u64))
    }

    fn wrap(&self, address: u64) -> u32 {
        let mask = if self.extended { 0xf_ffff } else { 0xffff };
        (address & mask) as u32
    }

    /// The address at a distance from the word at `from`, for an index word
    /// without an extension word. Below 64 KiB the sum wraps there.
    fn near(&self, from: u32, distance: u16) -> u32 {
        if from <= 0xffff {
            (from + u32::from(distance)) & 0xffff
        } else {
            self.wrap(u64::from(from).wrapping_add_signed((distance as i16).into()))
        }
    }

    /// The same with a signed 16-bit or a 20-bit distance over the whole
    /// address space.
    fn far(&self, from: u32, distance: u32) -> u32 {
        self.wrap(u64::from(from) + u64::from(distance))
    }
}

/// The data size of an instruction, which its suffix names.
#[derive(Clone, Copy, Eq, PartialEq)]
enum Size {
    Byte,
    Word,
    /// 20 bits.
    Address,
}

impl Size {
    const fn suffix(self) -> &'static str {
        match self {
            Self::Byte => ".B",
            Self::Word => "",
            Self::Address => ".A",
        }
    }

    const fn of(byte: bool) -> Self {
        if byte { Self::Byte } else { Self::Word }
    }
}

/// An instruction before it is written.
struct Row {
    name: &'static str,
    size: Size,
    /// The repetition in front of an instruction with an extension word.
    repeat: Option<extended::Repeat>,
    operands: [Option<Operand>; 2],
    /// The targets of code and data, in the order of the operands.
    targets: [Option<(Kind, u32)>; 2],
    /// Only the MSP430X has it.
    needs_extended: bool,
}

impl Row {
    const fn new(name: &'static str) -> Self {
        Self {
            name,
            size: Size::Word,
            repeat: None,
            operands: [None; 2],
            targets: [None; 2],
            needs_extended: false,
        }
    }

    const fn sized(mut self, size: Size) -> Self {
        self.size = size;
        self
    }

    const fn extended(mut self) -> Self {
        self.needs_extended = true;
        self
    }

    fn with(mut self, operand: Operand) -> Self {
        add(&mut self.operands, operand);
        self
    }

    /// The target of an operand that is a place in memory.
    fn uses(mut self, kind: Kind, operand: Operand) -> Self {
        if let Some(address) = operand.place() {
            add(&mut self.targets, (kind, address));
        }
        self
    }

    /// The operand with the destination of a jump or a call: an immediate has a
    /// target, a place in memory has the address of a pointer to code, and a
    /// register has neither.
    fn to(mut self, kind: Kind, operand: Operand) -> Self {
        let operand = match operand {
            Operand::Immediate(value) => Operand::Code(value),
            other => other,
        };
        // The program counter has no bit 0.
        let target = match operand {
            Operand::Code(value) => Some((kind, value & !1)),
            Operand::Constant(constant) => Some((kind, constant.value(self.size) & !1)),
            _ => operand.place().map(|address| (Kind::Vector, address)),
        };
        if let Some(target) = target {
            add(&mut self.targets, target);
        }
        self.with(operand)
    }

    fn write(self, length: usize, out: &mut Instruction) {
        let suffix = self.size.suffix();
        match self.repeat {
            Some(repeat) => {
                let [prefix, count] = repeat.text();
                out.start_with(length, &[prefix, count, " { ", self.name, suffix]);
            }
            None => out.start_with(length, &[self.name, suffix]),
        }
        for operand in self.operands.into_iter().flatten() {
            operand.write(out);
        }
        for (kind, address) in self.targets.into_iter().flatten() {
            out.target(kind, address.into());
        }
    }
}

fn add<T: Copy>(places: &mut [Option<T>; 2], item: T) {
    if let Some(free) = places.iter_mut().find(|place| place.is_none()) {
        *free = Some(item);
    }
}

/// `JNZ` to `JMP`, with a signed distance in words from the next instruction.
fn jump(word: u16, reader: &Reader<'_>) -> Row {
    const NAMES: [&str; 8] = ["JNZ", "JZ", "JNC", "JC", "JN", "JGE", "JL", "JMP"];
    let condition = usize::from(word >> 10 & 7);
    let distance = i64::from((word << 6) as i16 >> 6);
    let next = reader.address.wrapping_add(reader.at as u64);
    let target = reader.wrap(next.wrapping_add_signed(2 * distance));
    let kind = if condition == 7 {
        Kind::Jump
    } else {
        Kind::Branch
    };
    let mut row = Row::new(name(&NAMES, condition)).with(Operand::Address(target));
    add(&mut row.targets, (kind, target & !1));
    row
}

/// The source operand with the addressing mode `mode` and `register`. `high`
/// are bits 19 to 16 of its word from an extension word.
fn source(reader: &mut Reader<'_>, mode: u16, register: u8, high: Option<u32>) -> Option<Operand> {
    if let Some(constant) = operand::constant(mode, register) {
        return Some(Operand::Constant(constant));
    }
    Some(match (mode, register) {
        (0, _) => Operand::Register(register),
        (1, _) => indexed(reader, register, high)?,
        (2, _) => Operand::Indirect(register),
        (_, PC) => {
            let word = u32::from(reader.word()?);
            Operand::Immediate(high.unwrap_or(0) << 16 | word)
        }
        _ => Operand::Increment(register),
    })
}

/// The operand of an index word: `X(Rn)`, `&ADDR` or an address relative to
/// the program counter.
fn indexed(reader: &mut Reader<'_>, register: u8, high: Option<u32>) -> Option<Operand> {
    let from = reader.here();
    let word = reader.word()?;
    let value = high.unwrap_or(0) << 16 | u32::from(word);
    Some(match register {
        PC => Operand::Symbolic(match high {
            Some(_) => reader.far(from, value),
            None => reader.near(from, word),
        }),
        SR => Operand::Absolute(value),
        _ => Operand::Indexed {
            index: value,
            wide: high.is_some(),
            register,
        },
    })
}

/// `RRC` to `CALL`: the instructions with one operand.
fn single(word: u16, extension: Option<u16>, reader: &mut Reader<'_>) -> Option<Found> {
    const NAMES: [[&str; 2]; 6] = [
        ["RRC", "RRCX"],
        ["SWPB", "SWPBX"],
        ["RRA", "RRAX"],
        ["SXT", "SXTX"],
        ["PUSH", "PUSHX"],
        ["CALL", ""],
    ];
    const SWPB: usize = 1;
    const SXT: usize = 3;
    const PUSH: usize = 4;
    const CALL: usize = 5;
    let operation = usize::from(word >> 7 & 7);
    let byte = word & 0x40 != 0;
    let mode = word >> 4 & 3;
    let register = (word & 15) as u8;
    let constant = operand::constant(mode, register).is_some();
    let words_only = matches!(operation, SWPB | SXT | CALL);
    if byte && words_only {
        return Some(Err("no byte form"));
    }
    // The other instructions write their operand.
    if operation < PUSH && (constant || (mode, register) == (3, PC)) {
        return Some(Err("constant operand"));
    }
    let (size, repeat, high) = match extension {
        None => (Size::of(byte), None, None),
        Some(extension) => {
            // `SWPBX` and `SXTX` have words and 20-bit addresses alone.
            let size = if words_only {
                Some(if extension & extended::WIDTH == 0 {
                    Size::Address
                } else {
                    Size::Word
                })
            } else {
                extended::size(extension, byte)
            };
            let Some(size) = size else {
                return Some(Err("extension word"));
            };
            if mode == REGISTER {
                match extended::Repeat::of(extension) {
                    Ok(repeat) => (size, Some(repeat), None),
                    Err(reason) => return Some(Err(reason)),
                }
            } else {
                // The operand is the destination of the extension word.
                (size, None, Some(u32::from(extension & 15)))
            }
        }
    };
    let mut operand = source(reader, mode, register, high)?;
    // A word immediate has no upper bits.
    if let (Operand::Immediate(value), Size::Byte | Size::Word) = (operand, size) {
        operand = Operand::Immediate(value & 0xffff);
    }
    let [plain, long] = NAMES.get(operation).copied().unwrap_or_default();
    let mut row = Row::new(if extension.is_some() { long } else { plain }).sized(size);
    if let Some(repeat) = repeat {
        row = repeat.apply(row);
    }
    row.needs_extended = extension.is_some();
    Some(Ok(match operation {
        CALL => row.to(Kind::Call, operand),
        PUSH => row.uses(Kind::Read, operand).with(operand),
        _ => row.uses(Kind::Write, operand).with(operand),
    }))
}

/// `MOV` to `AND`: the instructions with two operands.
fn double(word: u16, extension: Option<u16>, reader: &mut Reader<'_>) -> Option<Found> {
    let operation = word >> 12;
    let from = (word >> 8 & 15) as u8;
    let to_memory = word & 0x80 != 0;
    let byte = word & 0x40 != 0;
    let mode = word >> 4 & 3;
    let register = (word & 15) as u8;
    let (size, repeat, source_high, destination_high) = match extension {
        None => (Size::of(byte), None, None, None),
        Some(extension) => {
            let Some(size) = extended::size(extension, byte) else {
                return Some(Err("extension word"));
            };
            if !to_memory && mode == REGISTER {
                match extended::Repeat::of(extension) {
                    Ok(repeat) => (size, Some(repeat), None, None),
                    Err(reason) => return Some(Err(reason)),
                }
            } else {
                (
                    size,
                    None,
                    Some(u32::from(extension >> 7 & 15)),
                    Some(u32::from(extension & 15)),
                )
            }
        }
    };
    let mut first = source(reader, mode, from, source_high)?;
    if let (Operand::Immediate(value), Size::Byte | Size::Word) = (first, size) {
        first = Operand::Immediate(value & 0xffff);
    }
    let second = if to_memory {
        indexed(reader, register, destination_high)?
    } else {
        Operand::Register(register)
    };
    let mut row = two_operands(operation, extension.is_some(), size, first, second);
    if let Some(repeat) = repeat {
        row = repeat.apply(row);
    }
    row.needs_extended = extension.is_some();
    Some(Ok(row))
}

/// The row of an instruction with two operands, or of the instruction that the
/// guide makes of it, for example `RET` of `MOV @SP+,PC`.
fn two_operands(
    operation: u16,
    long: bool,
    size: Size,
    source: Operand,
    destination: Operand,
) -> Row {
    const MOV: u16 = 4;
    const ADD: u16 = 5;
    const ADDC: u16 = 6;
    const SUBC: u16 = 7;
    const SUB: u16 = 8;
    const CMP: u16 = 9;
    const DADD: u16 = 10;
    const BIT: u16 = 11;
    const BIC: u16 = 12;
    const BIS: u16 = 13;
    const XOR: u16 = 14;
    const NAMES: [[&str; 2]; 12] = [
        ["MOV", "MOVX"],
        ["ADD", "ADDX"],
        ["ADDC", "ADDCX"],
        ["SUBC", "SUBCX"],
        ["SUB", "SUBX"],
        ["CMP", "CMPX"],
        ["DADD", "DADDX"],
        ["BIT", "BITX"],
        ["BIC", "BICX"],
        ["BIS", "BISX"],
        ["XOR", "XORX"],
        ["AND", "ANDX"],
    ];
    let pick = |names: [&'static str; 2]| if long { names[1] } else { names[0] };
    let row = |names| Row::new(pick(names)).sized(size);
    let constant = match source {
        Operand::Constant(constant) => Some(constant),
        _ => None,
    };
    let stack = source == Operand::Increment(SP);
    let counter = destination == Operand::Register(PC);
    let branches = operation == MOV && counter && size != Size::Byte;
    // The instructions of the status register have no extended and no byte
    // form.
    let status = !long && size == Size::Word && destination == Operand::Register(SR);

    let moves_word = !long && operation == MOV && size == Size::Word;
    if moves_word && stack && counter {
        return Row::new("RET");
    }
    if moves_word && constant == Some(operand::ZERO) && destination == Operand::Register(CG) {
        return Row::new("NOP");
    }
    // What the destination reads and writes.
    let kind = if matches!(operation, CMP | BIT) {
        Kind::Read
    } else {
        Kind::Write
    };
    // One operand: the other one is a part of the mnemonic.
    let one = |names| row(names).uses(kind, destination).with(destination);
    if branches && !long {
        return Row::new("BR").to(Kind::Jump, source);
    }
    if operation == MOV && stack {
        return one(["POP", "POPX"]);
    }
    if status && let Some(constant) = constant {
        let name = match (operation, constant.value(Size::Word)) {
            (BIC, 1) => "CLRC",
            (BIC, 4) => "CLRN",
            (BIC, 2) => "CLRZ",
            (BIC, 8) => "DINT",
            (BIS, 1) => "SETC",
            (BIS, 4) => "SETN",
            (BIS, 2) => "SETZ",
            (BIS, 8) => "EINT",
            _ => "",
        };
        if !name.is_empty() {
            return Row::new(name);
        }
    }
    if let Some(constant) = constant {
        let names = match (operation, constant) {
            (MOV, operand::ZERO) => Some(["CLR", "CLRX"]),
            (ADD, operand::ONE) => Some(["INC", "INCX"]),
            (ADD, operand::TWO) => Some(["INCD", "INCDX"]),
            (ADDC, operand::ZERO) => Some(["ADC", "ADCX"]),
            (SUBC, operand::ZERO) => Some(["SBC", "SBCX"]),
            (SUB, operand::ONE) => Some(["DEC", "DECX"]),
            (SUB, operand::TWO) => Some(["DECD", "DECDX"]),
            (CMP, operand::ZERO) => Some(["TST", "TSTX"]),
            (DADD, operand::ZERO) => Some(["DADC", "DADCX"]),
            (XOR, operand::MINUS_ONE) => Some(["INV", "INVX"]),
            _ => None,
        };
        if let Some(names) = names {
            let mut row = one(names);
            // `CLRX PC` is a jump to 0.
            if branches {
                add(&mut row.targets, (Kind::Jump, 0));
            }
            return row;
        }
    }
    // A shift to the left adds an operand to itself. `@Rn+` changes its
    // register in between.
    if source == destination && !matches!(source, Operand::Increment(_)) {
        match operation {
            ADD => return one(["RLA", "RLAX"]),
            ADDC => return one(["RLC", "RLCX"]),
            _ => {}
        }
    }
    let names = NAMES
        .get(usize::from(operation - MOV))
        .copied()
        .unwrap_or_default();
    // `MOVX` to the program counter is a jump too.
    if branches {
        return row(names).to(Kind::Jump, source).with(destination);
    }
    row(names)
        .uses(Kind::Read, source)
        .uses(kind, destination)
        .with(source)
        .with(destination)
}

/// The entry of a table for a field, which always has one.
fn name(names: &[&'static str], field: usize) -> &'static str {
    names.get(field).copied().unwrap_or_default()
}

/// The name of a register.
fn register(number: u8) -> &'static str {
    name(&REGISTERS, number.into())
}
