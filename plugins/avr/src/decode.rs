//! Instructions of the classic 8-bit AVR cores. An instruction is one or two
//! 16-bit words, little-endian, and its address is a Flash byte address.
//!
//! The encodings and the spelling of the operands were checked against what
//! avr-objdump and avr-as 2.26 of GNU binutils and llvm-mc 18 do; no code of
//! these tools is used. The tables here also serve the assembler.

use hiewbie_decoder_guest::{Code, Instruction, Kind, Role, Status};

/// The positions of the `cpu=` lines.
pub const ATMEGA328P: usize = 0;
pub const FULL: usize = 1;

/// The most Flash bytes that a 22-bit word address reaches.
pub const FULL_FLASH: u64 = 1 << 23;

/// The bytes of Flash of a profile.
pub const fn flash(profile: usize) -> u64 {
    if profile == FULL { FULL_FLASH } else { 1 << 15 }
}

/// The profile of an ELF file, from the architecture in its flags: avr5 is
/// the architecture of the ATmega328P.
pub const fn profile(_format: i32, _subtype: i32, flags: u32, _layout: i32) -> i32 {
    if flags & 0x7f == 5 {
        ATMEGA328P as i32
    } else {
        FULL as i32
    }
}

/// The instructions that the ATmega328P does not have. It also has no
/// `spm Z+`.
pub const NOT_IN_ATMEGA328P: [&str; 8] =
    ["elpm", "eijmp", "eicall", "des", "xch", "las", "lac", "lat"];
/// The word of `spm Z+`.
pub const SPM_INCREMENT: u16 = 0x95f8;

/// Operations on two registers, with `Rr` in bits 9 and 3 to 0 and `Rd` in
/// bits 8 to 4.
pub const TWO_REGISTERS: [(&str, u16); 12] = [
    ("cpc", 0x0400),
    ("sbc", 0x0800),
    ("add", 0x0c00),
    ("cpse", 0x1000),
    ("cp", 0x1400),
    ("sub", 0x1800),
    ("adc", 0x1c00),
    ("and", 0x2000),
    ("eor", 0x2400),
    ("or", 0x2800),
    ("mov", 0x2c00),
    ("mul", 0x9c00),
];
/// Multiplications of two of r16 to r23.
pub const SMALL_MUL: [(&str, u16); 4] = [
    ("mulsu", 0x0300),
    ("fmul", 0x0308),
    ("fmuls", 0x0380),
    ("fmulsu", 0x0388),
];
/// Operations on one of r16 to r31 and a byte.
pub const IMMEDIATE: [(&str, u16); 6] = [
    ("cpi", 0x3000),
    ("sbci", 0x4000),
    ("subi", 0x5000),
    ("ori", 0x6000),
    ("andi", 0x7000),
    ("ldi", 0xe000),
];
/// Operations on the register in bits 8 to 4.
pub const ONE_REGISTER: [(&str, u16); 10] = [
    ("com", 0x9400),
    ("neg", 0x9401),
    ("swap", 0x9402),
    ("inc", 0x9403),
    ("asr", 0x9405),
    ("lsr", 0x9406),
    ("ror", 0x9407),
    ("dec", 0x940a),
    ("pop", 0x900f),
    ("push", 0x920f),
];
/// Instructions without operands.
pub const IMPLIED: [(&str, u16); 29] = [
    ("nop", 0x0000),
    ("sec", 0x9408),
    ("sez", 0x9418),
    ("sen", 0x9428),
    ("sev", 0x9438),
    ("ses", 0x9448),
    ("seh", 0x9458),
    ("set", 0x9468),
    ("sei", 0x9478),
    ("clc", 0x9488),
    ("clz", 0x9498),
    ("cln", 0x94a8),
    ("clv", 0x94b8),
    ("cls", 0x94c8),
    ("clh", 0x94d8),
    ("clt", 0x94e8),
    ("cli", 0x94f8),
    ("ret", 0x9508),
    ("reti", 0x9518),
    ("sleep", 0x9588),
    ("break", 0x9598),
    ("wdr", 0x95a8),
    ("lpm", 0x95c8),
    ("elpm", 0x95d8),
    ("spm", 0x95e8),
    ("ijmp", 0x9409),
    ("eijmp", 0x9419),
    ("icall", 0x9509),
    ("eicall", 0x9519),
];
/// `ld` and `st` through a pointer that stays or changes: the name of the
/// pointer and the low four bits. `Y` and `Z` without a change are `ldd` and
/// `std` with the displacement 0.
pub const POINTERS: [(&str, u16); 7] = [
    ("X", 0xc),
    ("X+", 0xd),
    ("-X", 0xe),
    ("Y+", 0x9),
    ("-Y", 0xa),
    ("Z+", 0x1),
    ("-Z", 0x2),
];
/// The instructions that exchange a byte at Z with a register.
pub const AT_Z: [(&str, u16); 4] = [
    ("xch", 0x9204),
    ("las", 0x9205),
    ("lac", 0x9206),
    ("lat", 0x9207),
];
/// The branches on a set and on a clear bit of SREG, by the bit.
pub const BRANCH_IF_SET: [&str; 8] = [
    "brcs", "breq", "brmi", "brvs", "brlt", "brhs", "brts", "brie",
];
pub const BRANCH_IF_CLEAR: [&str; 8] = [
    "brcc", "brne", "brpl", "brvc", "brge", "brhc", "brtc", "brid",
];
/// Operations on a bit of a register.
pub const REGISTER_BIT: [(&str, u16); 4] = [
    ("bld", 0xf800),
    ("bst", 0xfa00),
    ("sbrc", 0xfc00),
    ("sbrs", 0xfe00),
];
/// Operations on a bit of one of the first 32 I/O registers.
pub const IO_BIT: [(&str, u16); 4] = [
    ("cbi", 0x9800),
    ("sbic", 0x9900),
    ("sbi", 0x9a00),
    ("sbis", 0x9b00),
];
/// The data address of the I/O register 0.
const IO_BASE: u64 = 0x20;

/// The bytes of the instruction that starts with `word`.
const fn length(word: u16) -> usize {
    // LDS and STS, and JMP and CALL, have a second word.
    if word & 0xfc0f == 0x9000 || word & 0xfe0c == 0x940c {
        4
    } else {
        2
    }
}

/// The manual leaves the result of these forms undefined: a load or store
/// that changes its pointer and moves a register of that pointer.
pub const fn undefined_result(word: u16) -> bool {
    if word & 0xfc00 != 0x9000 {
        return false;
    }
    let store = word & 0x0200 != 0;
    let pointer = match word & 0x000f {
        0x1 | 0x2 => 30,
        0x9 | 0xa => 28,
        0xd | 0xe => 26,
        // LPM and ELPM with Z+. The stores there are LAS and LAT.
        0x5 | 0x7 if !store => 30,
        _ => return false,
    };
    (word >> 4 & 0x1f) & !1 == pointer
}

/// Decode the instruction at the start of `code`.
pub fn decode(code: &Code<'_>, out: &mut Instruction) {
    if !code.address.is_multiple_of(2) {
        out.unknown(1);
        return out.reason("AVR instructions start at even addresses");
    }
    let Some(&first) = code.bytes.first_chunk() else {
        return out.truncated(code.bytes.len());
    };
    let word = u16::from_le_bytes(first);
    let length = length(word);
    let Some(rest) = code.bytes.get(2..length) else {
        return out.truncated(code.bytes.len());
    };
    let second = rest
        .first_chunk()
        .map_or(0, |second| u16::from_le_bytes(*second));
    let profile = code.profile.unwrap_or(ATMEGA328P);
    if write(word, second, code.address, flash(profile), out).is_none() {
        out.undefined(2);
        return out.reason("reserved");
    }
    let mnemonic = out.text().split(' ').next().unwrap_or_default();
    let absent = profile != FULL
        && out.status() == Status::Ok
        && (NOT_IN_ATMEGA328P.contains(&mnemonic) || word == SPM_INCREMENT);
    if absent {
        out.undefined(length);
        out.reason("not in ATmega328P");
    } else if undefined_result(word) {
        out.undefined(2);
        out.reason("the result is undefined");
    }
}

fn register(out: &mut Instruction, number: u16) {
    out.separate();
    out.part(Role::Register, |text| {
        text.push("r");
        text.push_decimal(number.into());
    });
}

/// `; word` or `; data` with an address of another kind than the operand.
fn comment(out: &mut Instruction, kind: &str, address: u64) {
    out.push(" ; ");
    out.push(kind);
    out.push(" ");
    out.push_hex(address);
}

/// A jump, call or branch to a Flash byte address.
fn to(out: &mut Instruction, kind: Kind, target: u64) {
    out.branch(kind, target);
    comment(out, "word", target / 2);
}

/// The target of a relative jump: `words` behind the next instruction. The
/// program counter wraps at the end of the Flash.
fn relative(address: u64, words: i32, flash: u64) -> u64 {
    let modulus = if address < flash { flash } else { FULL_FLASH };
    // The modulus is a power of two, so a negative offset wraps right.
    address
        .wrapping_add(2)
        .wrapping_add((i64::from(words) * 2) as u64)
        & (modulus - 1)
}

fn named(table: &[(&'static str, u16)], word: u16) -> Option<&'static str> {
    let found = table.iter().find(|(_, code)| *code == word);
    found.map(|&(name, _)| name)
}

/// Write the instruction of `word`, or `None` for a reserved word.
fn write(word: u16, second: u16, address: u64, flash: u64, out: &mut Instruction) -> Option<()> {
    // `Rd`, or the only register, and `Rr` of the two register forms.
    let d = word >> 4 & 0x1f;
    let r = word & 0x0f | word >> 5 & 0x10;
    match word >> 12 {
        0x0..=0x2 => match word >> 8 {
            0x00 if word == 0 => out.start(2, "nop"),
            0x00 => return None,
            0x01 => {
                out.start(2, "movw");
                register(out, (word >> 4 & 0x0f) * 2);
                register(out, (word & 0x0f) * 2);
            }
            0x02 => {
                out.start(2, "muls");
                register(out, 16 + (word >> 4 & 0x0f));
                register(out, 16 + (word & 0x0f));
            }
            0x03 => {
                out.start(2, named(&SMALL_MUL, word & 0xff88)?);
                register(out, 16 + (word >> 4 & 0x07));
                register(out, 16 + (word & 0x07));
            }
            _ => {
                out.start(2, named(&TWO_REGISTERS, word & 0xfc00)?);
                register(out, d);
                register(out, r);
            }
        },
        0x3..=0x7 | 0xe => {
            out.start(2, named(&IMMEDIATE, word & 0xf000)?);
            register(out, 16 + (word >> 4 & 0x0f));
            out.hex((word >> 4 & 0xf0 | word & 0x0f).into());
        }
        0x8 | 0xa => displacement(word, d, out),
        0x9 => return write_9(word, second, out, flash),
        0xb => {
            let port = word >> 5 & 0x30 | word & 0x0f;
            if word & 0x0800 == 0 {
                out.start(2, "in");
                register(out, d);
                out.hex(port.into());
            } else {
                out.start(2, "out");
                out.hex(port.into());
                register(out, d);
            }
            comment(out, "data", IO_BASE + u64::from(port));
        }
        0xc | 0xd => {
            let call = word & 0x1000 != 0;
            let words = (i32::from(word & 0x0fff) ^ 0x800) - 0x800;
            out.start(2, if call { "rcall" } else { "rjmp" });
            let kind = if call { Kind::Call } else { Kind::Jump };
            to(out, kind, relative(address, words, flash));
        }
        _ if word & 0x0800 == 0 => {
            let names = if word & 0x0400 == 0 {
                BRANCH_IF_SET
            } else {
                BRANCH_IF_CLEAR
            };
            let words = (i32::from(word >> 3 & 0x7f) ^ 0x40) - 0x40;
            out.start(2, names.get(usize::from(word & 7))?);
            to(out, Kind::Branch, relative(address, words, flash));
        }
        _ if word & 0x0008 == 0 => {
            out.start(2, named(&REGISTER_BIT, word & 0xfe00)?);
            register(out, d);
            out.decimal((word & 7).into());
        }
        _ => return None,
    }
    Some(())
}

/// `ldd` and `std` through Y or Z. Without a displacement they are `ld` and
/// `st`.
fn displacement(word: u16, d: u16, out: &mut Instruction) {
    let q = word >> 8 & 0x20 | word >> 7 & 0x18 | word & 7;
    let store = word & 0x0200 != 0;
    let base = if word & 0x0008 == 0 { "Z" } else { "Y" };
    let name = match (store, q) {
        (false, 0) => "ld",
        (false, _) => "ldd",
        (true, 0) => "st",
        (true, _) => "std",
    };
    out.start(2, name);
    if !store {
        register(out, d);
    }
    out.separate();
    out.part(Role::Register, |text| {
        text.push(base);
        if q != 0 {
            text.push("+");
            text.push_hex(q.into());
        }
    });
    if store {
        register(out, d);
    }
}

/// The words from 9000h to 9FFFh.
fn write_9(word: u16, second: u16, out: &mut Instruction, flash: u64) -> Option<()> {
    let d = word >> 4 & 0x1f;
    let low = word & 0x0f;
    match word >> 8 {
        0x90..=0x93 => return memory(word, second, out),
        0x94 | 0x95 => return control(word, second, out, flash),
        0x96 | 0x97 => {
            out.start(2, if word & 0x0100 == 0 { "adiw" } else { "sbiw" });
            register(out, 24 + 2 * (word >> 4 & 3));
            out.hex((word >> 2 & 0x30 | low).into());
        }
        0x98..=0x9b => {
            let port = word >> 3 & 0x1f;
            out.start(2, named(&IO_BIT, word & 0xff00)?);
            out.hex(port.into());
            out.decimal((word & 7).into());
            comment(out, "data", IO_BASE + u64::from(port));
        }
        _ => {
            out.start(2, "mul");
            register(out, d);
            register(out, word & 0x0f | word >> 5 & 0x10);
        }
    }
    Some(())
}

/// Loads and stores of the data and program memory.
fn memory(word: u16, second: u16, out: &mut Instruction) -> Option<()> {
    let d = word >> 4 & 0x1f;
    let store = word & 0x0200 != 0;
    let pointer = |out: &mut Instruction, name: &str| {
        out.separate();
        out.part(Role::Register, |text| text.push(name));
    };
    match word & 0x0f {
        0x0 if store => {
            out.start(4, "sts");
            out.hex(second.into());
            register(out, d);
        }
        0x0 => {
            out.start(4, "lds");
            register(out, d);
            out.hex(second.into());
        }
        0x4..=0x7 if store => {
            out.start(2, named(&AT_Z, word & 0xfe0f)?);
            pointer(out, "Z");
            register(out, d);
        }
        low @ 0x4..=0x7 => {
            out.start(2, if low < 6 { "lpm" } else { "elpm" });
            register(out, d);
            pointer(out, if low & 1 == 0 { "Z" } else { "Z+" });
        }
        0xf => {
            out.start(2, if store { "push" } else { "pop" });
            register(out, d);
        }
        low => {
            let name = named(&POINTERS, low)?;
            if store {
                out.start(2, "st");
                pointer(out, name);
                register(out, d);
            } else {
                out.start(2, "ld");
                register(out, d);
                pointer(out, name);
            }
        }
    }
    Some(())
}

/// The words from 9400h to 95FFh: one register, SREG, jumps and the implied
/// instructions.
fn control(word: u16, second: u16, out: &mut Instruction, flash: u64) -> Option<()> {
    let d = word >> 4 & 0x1f;
    if let Some(name) = named(&ONE_REGISTER, word & 0xfe0f) {
        out.start(2, name);
        register(out, d);
    } else if word & 0x000c == 0x000c {
        let call = word & 0x0002 != 0;
        let words = u64::from(word & 0x01f0) << 13 | u64::from(word & 1) << 16 | u64::from(second);
        let target = 2 * words;
        if target >= flash {
            // Only the 32 KiB Flash is smaller than what the address reaches.
            out.undefined(4);
            out.reason("the target is beyond the 32 KiB flash");
        } else {
            out.start(4, if call { "call" } else { "jmp" });
            to(out, if call { Kind::Call } else { Kind::Jump }, target);
        }
    } else if word & 0xff0f == 0x940b {
        out.start(2, "des");
        out.hex((word >> 4 & 0x0f).into());
    } else if word == SPM_INCREMENT {
        out.start(2, "spm");
        out.separate();
        out.part(Role::Register, |text| text.push("Z+"));
    } else {
        out.start(2, named(&IMPLIED, word)?);
    }
    Some(())
}
