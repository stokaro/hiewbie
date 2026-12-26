//! The CDP1802 with the mnemonics of the RCA User Manual (MPM-201), and the
//! instructions behind the byte 68h that the CDP1804, CDP1805 and CDP1806 add.

use hiewbie_decoder_guest::{Code, Instruction, Kind, Role};

/// The byte in front of the instructions of the CDP1804 and its successors.
const PREFIX: u8 = 0x68;

/// Decode the instruction at the start of `code`. The second profile has the
/// instructions behind [`PREFIX`].
pub fn decode(code: &Code<'_>, out: &mut Instruction) {
    let Some(&op) = code.bytes.first() else {
        return out.truncated(code.bytes.len());
    };
    let extended = op == PREFIX;
    if extended && code.profile != Some(1) {
        // The CDP1802 has no instruction with this byte.
        return out.unknown(1);
    }
    let form = if extended {
        match code.bytes.get(1) {
            Some(&second) => prefixed(second),
            None => return out.truncated(code.bytes.len()),
        }
    } else {
        plain(op)
    };
    let Some(form) = form else {
        return out.undefined(2);
    };
    let row = Row {
        bytes: code.bytes,
        at: 1 + usize::from(extended),
        address: code.address as u16,
    };
    row.write(form, out);
}

/// An instruction: its mnemonic, the register in the low digit of the opcode and
/// what follows the opcode.
struct Form {
    name: &'static str,
    /// The number behind the mnemonic: a register or a port.
    number: Option<Number>,
    operand: Operand,
}

enum Number {
    Register(u8),
    Port(u8),
}

#[derive(Clone, Copy)]
enum Operand {
    None,
    /// A byte that the instruction uses as it is.
    Byte,
    /// The low byte of an address in the page of this byte.
    Page(Kind),
    /// An address of two bytes, the high one first.
    Address(Kind),
    /// Two bytes for a register.
    Word,
    /// A skip over this many bytes, which the text does not show.
    Skip(Kind, u16),
}

impl Form {
    fn new(name: &'static str, operand: Operand) -> Option<Self> {
        Some(Self {
            name,
            number: None,
            operand,
        })
    }

    fn register(name: &'static str, op: u8, operand: Operand) -> Option<Self> {
        Some(Self {
            name,
            number: Some(Number::Register(op & 15)),
            operand,
        })
    }

    fn port(name: &'static str, op: u8) -> Option<Self> {
        Some(Self {
            name,
            number: Some(Number::Port(op & 7)),
            operand: Operand::None,
        })
    }
}

/// The opcodes of the CDP1802. Every byte except [`PREFIX`] has one.
fn plain(op: u8) -> Option<Form> {
    use Operand::{Address, Byte, None as Nothing, Page, Skip};

    let branch = Page(Kind::Branch);
    let far = Address(Kind::Branch);
    match op {
        0x00 => Form::new("IDL", Nothing),
        0x01..=0x0f => Form::register("LDN", op, Nothing),
        0x10..=0x1f => Form::register("INC", op, Nothing),
        0x20..=0x2f => Form::register("DEC", op, Nothing),
        0x30 => Form::new("BR", Page(Kind::Jump)),
        0x31 => Form::new("BQ", branch),
        0x32 => Form::new("BZ", branch),
        0x33 => Form::new("BDF", branch),
        0x34 => Form::new("B1", branch),
        0x35 => Form::new("B2", branch),
        0x36 => Form::new("B3", branch),
        0x37 => Form::new("B4", branch),
        0x38 => Form::new("SKP", Skip(Kind::Jump, 1)),
        0x39 => Form::new("BNQ", branch),
        0x3a => Form::new("BNZ", branch),
        0x3b => Form::new("BNF", branch),
        0x3c => Form::new("BN1", branch),
        0x3d => Form::new("BN2", branch),
        0x3e => Form::new("BN3", branch),
        0x3f => Form::new("BN4", branch),
        0x40..=0x4f => Form::register("LDA", op, Nothing),
        0x50..=0x5f => Form::register("STR", op, Nothing),
        0x60 => Form::new("IRX", Nothing),
        0x61..=0x67 => Form::port("OUT", op),
        PREFIX => None,
        0x69..=0x6f => Form::port("INP", op),
        0x70 => Form::new("RET", Nothing),
        0x71 => Form::new("DIS", Nothing),
        0x72 => Form::new("LDXA", Nothing),
        0x73 => Form::new("STXD", Nothing),
        0x74 => Form::new("ADC", Nothing),
        0x75 => Form::new("SDB", Nothing),
        0x76 => Form::new("SHRC", Nothing),
        0x77 => Form::new("SMB", Nothing),
        0x78 => Form::new("SAV", Nothing),
        0x79 => Form::new("MARK", Nothing),
        0x7a => Form::new("REQ", Nothing),
        0x7b => Form::new("SEQ", Nothing),
        0x7c => Form::new("ADCI", Byte),
        0x7d => Form::new("SDBI", Byte),
        0x7e => Form::new("SHLC", Nothing),
        0x7f => Form::new("SMBI", Byte),
        0x80..=0x8f => Form::register("GLO", op, Nothing),
        0x90..=0x9f => Form::register("GHI", op, Nothing),
        0xa0..=0xaf => Form::register("PLO", op, Nothing),
        0xb0..=0xbf => Form::register("PHI", op, Nothing),
        0xc0 => Form::new("LBR", Address(Kind::Jump)),
        0xc1 => Form::new("LBQ", far),
        0xc2 => Form::new("LBZ", far),
        0xc3 => Form::new("LBDF", far),
        0xc4 => Form::new("NOP", Nothing),
        0xc5 => Form::new("LSNQ", Skip(Kind::Branch, 2)),
        0xc6 => Form::new("LSNZ", Skip(Kind::Branch, 2)),
        0xc7 => Form::new("LSNF", Skip(Kind::Branch, 2)),
        0xc8 => Form::new("LSKP", Skip(Kind::Jump, 2)),
        0xc9 => Form::new("LBNQ", far),
        0xca => Form::new("LBNZ", far),
        0xcb => Form::new("LBNF", far),
        0xcc => Form::new("LSIE", Skip(Kind::Branch, 2)),
        0xcd => Form::new("LSQ", Skip(Kind::Branch, 2)),
        0xce => Form::new("LSZ", Skip(Kind::Branch, 2)),
        0xcf => Form::new("LSDF", Skip(Kind::Branch, 2)),
        0xd0..=0xdf => Form::register("SEP", op, Nothing),
        0xe0..=0xef => Form::register("SEX", op, Nothing),
        0xf0 => Form::new("LDX", Nothing),
        0xf1 => Form::new("OR", Nothing),
        0xf2 => Form::new("AND", Nothing),
        0xf3 => Form::new("XOR", Nothing),
        0xf4 => Form::new("ADD", Nothing),
        0xf5 => Form::new("SD", Nothing),
        0xf6 => Form::new("SHR", Nothing),
        0xf7 => Form::new("SM", Nothing),
        0xf8 => Form::new("LDI", Byte),
        0xf9 => Form::new("ORI", Byte),
        0xfa => Form::new("ANI", Byte),
        0xfb => Form::new("XRI", Byte),
        0xfc => Form::new("ADI", Byte),
        0xfd => Form::new("SDI", Byte),
        0xfe => Form::new("SHL", Nothing),
        0xff => Form::new("SMI", Byte),
    }
}

/// The opcodes behind [`PREFIX`].
fn prefixed(op: u8) -> Option<Form> {
    use Operand::{Address, Byte, None as Nothing, Page, Word};

    match op {
        0x00 => Form::new("STPC", Nothing),
        0x01 => Form::new("DTC", Nothing),
        0x02 => Form::new("SPM2", Nothing),
        0x03 => Form::new("SCM2", Nothing),
        0x04 => Form::new("SPM1", Nothing),
        0x05 => Form::new("SCM1", Nothing),
        0x06 => Form::new("LDC", Nothing),
        0x07 => Form::new("STM", Nothing),
        0x08 => Form::new("GEC", Nothing),
        0x09 => Form::new("ETQ", Nothing),
        0x0a => Form::new("XIE", Nothing),
        0x0b => Form::new("XID", Nothing),
        0x0c => Form::new("CIE", Nothing),
        0x0d => Form::new("CID", Nothing),
        0x20..=0x2f => Form::register("DBNZ", op, Address(Kind::Branch)),
        0x3e => Form::new("BCI", Page(Kind::Branch)),
        0x3f => Form::new("BXI", Page(Kind::Branch)),
        0x60..=0x6f => Form::register("RLXA", op, Nothing),
        0x74 => Form::new("DADC", Nothing),
        0x76 => Form::new("DSAV", Nothing),
        0x77 => Form::new("DSMB", Nothing),
        0x7c => Form::new("DACI", Byte),
        0x7f => Form::new("DSBI", Byte),
        0x80..=0x8f => Form::register("SCAL", op, Address(Kind::Call)),
        0x90..=0x9f => Form::register("SRET", op, Nothing),
        0xa0..=0xaf => Form::register("RSXD", op, Nothing),
        0xb0..=0xbf => Form::register("RNX", op, Nothing),
        0xc0..=0xcf => Form::register("RLDI", op, Word),
        0xf4 => Form::new("DADD", Nothing),
        0xf7 => Form::new("DSM", Nothing),
        0xfc => Form::new("DADI", Byte),
        0xff => Form::new("DSMI", Byte),
        _ => None,
    }
}

/// The bytes of one instruction.
struct Row<'a> {
    bytes: &'a [u8],
    /// The length of the opcode with its prefix.
    at: usize,
    address: u16,
}

impl Row<'_> {
    fn write(&self, form: Form, out: &mut Instruction) {
        let operand = self.bytes.get(self.at..).unwrap_or_default();
        let length = match form.operand {
            Operand::None | Operand::Skip(..) => 0,
            Operand::Byte | Operand::Page(_) => 1,
            Operand::Address(_) | Operand::Word => 2,
        };
        let Some(operand) = operand.get(..length) else {
            return out.truncated(self.bytes.len());
        };
        let value = operand
            .iter()
            .fold(0, |value, byte| value << 8 | u16::from(*byte));
        out.start(self.at + length, form.name);
        match form.number {
            Some(Number::Register(number)) => out.register(REGISTERS[usize::from(number & 15)]),
            Some(Number::Port(number)) => {
                out.separate();
                out.part(Role::Immediate, |out| out.push_decimal(number.into()));
            }
            None => {}
        }
        // The program counter is behind the opcode when the operand is read.
        let behind = self.address.wrapping_add(self.at as u16);
        let mut to = |kind: Kind, address: u16| {
            number(out, Role::Address, address, 4);
            out.target(kind, address.into());
        };
        match form.operand {
            Operand::None => {}
            Operand::Byte => number(out, Role::Immediate, value, 2),
            Operand::Word => number(out, Role::Immediate, value, 4),
            // The branch changes the low byte of the program counter, so it stays
            // in the page of its own operand.
            Operand::Page(kind) => to(kind, behind & 0xff00 | value),
            Operand::Address(kind) => to(kind, value),
            Operand::Skip(kind, count) => out.target(kind, behind.wrapping_add(count).into()),
        }
    }
}

/// All `digits` of `value` and `h`, and a `0` in front of a letter.
fn number(out: &mut Instruction, role: Role, value: u16, digits: u32) {
    out.separate();
    out.part(role, |out| {
        if value >> (4 * (digits - 1)) > 9 {
            out.push("0");
        }
        for place in (0..digits).rev() {
            out.push(DIGITS[usize::from(value >> (4 * place) & 15)]);
        }
        out.push("h");
    });
}

const DIGITS: [&str; 16] = [
    "0", "1", "2", "3", "4", "5", "6", "7", "8", "9", "A", "B", "C", "D", "E", "F",
];
const REGISTERS: [&str; 16] = [
    "R0", "R1", "R2", "R3", "R4", "R5", "R6", "R7", "R8", "R9", "RA", "RB", "RC", "RD", "RE", "RF",
];
