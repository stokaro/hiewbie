//! CHIP-8, SUPER-CHIP 1.1 and XO-CHIP with the mnemonics of Cowgod's Chip-8
//! Technical Reference. XO-CHIP has no mnemonics of that style, so its
//! instructions have names in the same way.

use hiewbie_decoder_guest::{Code, Instruction, Kind, Role};

/// The dialects, one bit for each `cpu=` line.
const CHIP8: u8 = 1;
const SUPER: u8 = 2;
const XO: u8 = 4;
const NEWER: u8 = SUPER | XO;

/// The word that XO-CHIP reads together with the next one.
const LONG: u16 = 0xf000;

/// Decode the instruction at the start of `code`. The high byte of a word comes
/// first.
pub fn decode(code: &Code<'_>, out: &mut Instruction) {
    let dialect = match code.profile {
        Some(1) => SUPER,
        Some(2) => XO,
        _ => CHIP8,
    };
    let word = |at: usize| {
        let bytes = code.bytes.get(at..)?.first_chunk()?;
        Some(u16::from_be_bytes(*bytes))
    };
    let Some(op) = word(0) else {
        return out.truncated(code.bytes.len());
    };
    let (x, y) = (op >> 8 & 15, op >> 4 & 15);
    let (n, kk, nnn) = (op & 15, op & 0xff, op & 0xfff);
    // The dialects that have the instruction. Without one it is undefined.
    let having = having(op);
    if having & dialect == 0 {
        return if having == 0 {
            out.undefined(2);
        } else {
            out.unknown(2);
        };
    }
    // A skip passes over the next instruction, which has two words when XO-CHIP
    // loads a long address.
    let next = if dialect == XO && word(2) == Some(LONG) {
        4
    } else {
        2
    };
    let row = Row {
        skipped: (code.address as u16).wrapping_add(2 + next),
        out,
    };
    match op >> 12 {
        0 => match op {
            0x00e0 => row.op("CLS"),
            0x00ee => row.op("RET"),
            0x00c0..=0x00cf if dialect != CHIP8 => row.op("SCD").count(n),
            0x00d0..=0x00df if dialect == XO => row.op("SCU").count(n),
            0x00fb if dialect != CHIP8 => row.op("SCR"),
            0x00fc if dialect != CHIP8 => row.op("SCL"),
            0x00fd if dialect != CHIP8 => row.op("EXIT"),
            0x00fe if dialect != CHIP8 => row.op("LOW"),
            0x00ff if dialect != CHIP8 => row.op("HIGH"),
            // A routine in the machine code of the host computer.
            _ => row.op("SYS").address(nnn),
        },
        1 => row.op("JP").address(nnn).to(Kind::Jump, nnn),
        2 => row.op("CALL").address(nnn).to(Kind::Call, nnn),
        3 => row.op("SE").v(x).byte(kk).skip(),
        4 => row.op("SNE").v(x).byte(kk).skip(),
        5 if n == 0 => row.op("SE").v(x).v(y).skip(),
        5 if n == 2 => row.op("LD").name("[I]").range(x, y),
        5 => row.op("LD").range(x, y).name("[I]"),
        6 => row.op("LD").v(x).byte(kk),
        7 => row.op("ADD").v(x).byte(kk),
        8 => {
            let name = match n {
                0 => "LD",
                1 => "OR",
                2 => "AND",
                3 => "XOR",
                4 => "ADD",
                5 => "SUB",
                6 => "SHR",
                7 => "SUBN",
                _ => "SHL",
            };
            let row = row.op(name).v(x);
            // SUPER-CHIP shifts Vx in place, and the others shift Vy into it.
            if dialect == SUPER && matches!(n, 6 | 14) {
                row
            } else {
                row.v(y)
            }
        }
        9 => row.op("SNE").v(x).v(y).skip(),
        10 => row.op("LD").name("I").address(nnn).to(Kind::Read, nnn),
        // SUPER-CHIP adds the register that the first digit names.
        11 if dialect == SUPER => row.op("JP").v(x).address(nnn),
        11 => row.op("JP").v(0).address(nnn),
        12 => row.op("RND").v(x).byte(kk),
        13 => row.op("DRW").v(x).v(y).count(n),
        14 if kk == 0x9e => row.op("SKP").v(x).skip(),
        14 => row.op("SKNP").v(x).skip(),
        _ => match kk {
            0x00 => {
                let Some(address) = word(2) else {
                    return row.out.truncated(code.bytes.len());
                };
                row.long("LD")
                    .name("I")
                    .wide(address)
                    .to(Kind::Read, address)
            }
            0x01 => row.op("PLANE").count(x),
            0x02 => row.op("AUDIO"),
            0x07 => row.op("LD").v(x).name("DT"),
            0x0a => row.op("LD").v(x).name("K"),
            0x15 => row.op("LD").name("DT").v(x),
            0x18 => row.op("LD").name("ST").v(x),
            0x1e => row.op("ADD").name("I").v(x),
            0x29 => row.op("LD").name("F").v(x),
            0x30 => row.op("LD").name("HF").v(x),
            0x33 => row.op("LD").name("B").v(x),
            0x3a => row.op("PITCH").v(x),
            0x55 => row.op("LD").name("[I]").v(x),
            0x65 => row.op("LD").v(x).name("[I]"),
            0x75 => row.op("LD").name("R").v(x),
            _ => row.op("LD").v(x).name("R"),
        },
    };
}

/// The dialects that have the instruction `op`.
fn having(op: u16) -> u8 {
    let (x, n, kk) = (op >> 8 & 15, op & 15, op & 0xff);
    match op >> 12 {
        5 => match n {
            0 => CHIP8 | NEWER,
            2 | 3 => XO,
            _ => 0,
        },
        8 if !matches!(n, 0..=7 | 14) => 0,
        9 if n != 0 => 0,
        14 if !matches!(kk, 0x9e | 0xa1) => 0,
        15 => match kk {
            0x00 | 0x02 if x == 0 => XO,
            0x01 if x <= 3 => XO,
            0x3a => XO,
            0x30 => NEWER,
            // The HP 48 has eight registers for these.
            0x75 | 0x85 if x > 7 => XO,
            0x75 | 0x85 => NEWER,
            0x07 | 0x0a | 0x15 | 0x18 | 0x1e | 0x29 | 0x33 | 0x55 | 0x65 => CHIP8 | NEWER,
            _ => 0,
        },
        _ => CHIP8 | NEWER,
    }
}

/// The row that is being written.
struct Row<'a> {
    out: &'a mut Instruction,
    /// Where a skip goes.
    skipped: u16,
}

impl Row<'_> {
    fn op(self, mnemonic: &str) -> Self {
        self.out.start(2, mnemonic);
        self
    }

    /// The instruction with two words.
    fn long(self, mnemonic: &str) -> Self {
        self.out.start(4, mnemonic);
        self
    }

    fn name(self, name: &str) -> Self {
        self.out.register(name);
        self
    }

    /// A register from `V0` to `VF`.
    fn v(self, number: u16) -> Self {
        self.name(register(number))
    }

    /// `V1-V4`, the registers that XO-CHIP loads or stores.
    fn range(self, first: u16, last: u16) -> Self {
        self.out.separate();
        self.out.part(Role::Register, |out| {
            out.push(register(first));
            out.push("-");
            out.push(register(last));
        });
        self
    }

    fn byte(self, value: u16) -> Self {
        self.number(Role::Immediate, value, 2)
    }

    fn address(self, value: u16) -> Self {
        self.number(Role::Address, value, 3)
    }

    /// An address of 16 bits.
    fn wide(self, value: u16) -> Self {
        self.number(Role::Address, value, 4)
    }

    /// A number of pixels or drawing planes.
    fn count(self, value: u16) -> Self {
        self.out.separate();
        self.out
            .part(Role::Immediate, |out| out.push_decimal(value.into()));
        self
    }

    /// All `digits` of `value` and `h`, and a `0` in front of a letter.
    fn number(self, role: Role, value: u16, digits: u32) -> Self {
        self.out.separate();
        self.out.part(role, |out| {
            if value >> (4 * (digits - 1)) > 9 {
                out.push("0");
            }
            for place in (0..digits).rev() {
                out.push(DIGITS[usize::from(value >> (4 * place) & 15)]);
            }
            out.push("h");
        });
        self
    }

    fn to(self, kind: Kind, address: u16) -> Self {
        self.out.target(kind, address.into());
        self
    }

    /// The target of a skip. The text does not have it.
    fn skip(self) -> Self {
        let skipped = self.skipped;
        self.to(Kind::Branch, skipped)
    }
}

const DIGITS: [&str; 16] = [
    "0", "1", "2", "3", "4", "5", "6", "7", "8", "9", "A", "B", "C", "D", "E", "F",
];
const REGISTERS: [&str; 16] = [
    "V0", "V1", "V2", "V3", "V4", "V5", "V6", "V7", "V8", "V9", "VA", "VB", "VC", "VD", "VE", "VF",
];

fn register(number: u16) -> &'static str {
    REGISTERS[usize::from(number & 15)]
}
