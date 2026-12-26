//! The integer instructions, by the lines 0 to E of the opcode map.

use hiewbie_decoder_guest::Kind;

use super::ea::{
    ALL, ALTERABLE, AN, CONTROL, DATA, DN, Ea, IMMEDIATE, MEMORY, PC, POST, PRE, address_register,
    category, data_register, register,
};
use super::text::{Amount, Insn, Operand};
use super::{
    CPU32, Decoded, FROM_68010, FROM_68020, Fail, LONG, M68020, M68030, M68040, Stream, coldfire,
};

const CONDITIONS: [&str; 16] = [
    "t", "f", "hi", "ls", "cc", "cs", "ne", "eq", "vc", "vs", "pl", "mi", "ge", "lt", "gt", "le",
];

/// The condition of `dbcc`, `scc`, `trapcc` and `bcc`.
fn condition(op: u16) -> &'static str {
    CONDITIONS[usize::from(op >> 8 & 15)]
}

/// The suffix and the bytes of the size in the low two bits of `field`.
pub(super) fn size(field: u16) -> (&'static str, u32) {
    match field & 3 {
        0 => (".b", 1),
        1 => (".w", 2),
        _ => (".l", 4),
    }
}

/// The data register of the low three bits of `number`.
pub(super) fn dn(number: u16) -> Operand {
    Operand::Register(data_register(number))
}

pub(super) fn an(number: u16) -> Operand {
    Operand::Register(address_register(number))
}

/// Line 0: bit operations, `movep` and the instructions with an immediate.
pub(super) fn zero(s: &mut Stream<'_>, op: u16) -> Decoded {
    let (high, field) = (op >> 9 & 7, op >> 6 & 3);
    if op & 0x100 != 0 {
        return if op & 0x38 == 0x08 {
            peripheral(s, op)
        } else {
            bit(s, op, dn(high), DATA)
        };
    }
    match (high, field) {
        (4, _) => {
            let number = s.word()? & 0xff;
            bit(s, op, Operand::Count(number.into()), DATA & !IMMEDIATE)
        }
        (5..=7, 3) => compare_and_swap(s, op),
        (7, _) => alternate_space(s, op),
        (3, 3) => module(s, op),
        (_, 3) => bounds(s, op),
        _ => with_immediate(s, op),
    }
}

/// `btst` and its kin. `tested` is what `btst` can read.
fn bit(s: &mut Stream<'_>, op: u16, number: Operand, tested: u16) -> Decoded {
    let altered = DATA & ALTERABLE;
    let (name, allowed, kind) = match op >> 6 & 3 {
        0 => ("btst", tested, Kind::Read),
        1 => ("bchg", altered, Kind::Write),
        2 => ("bclr", altered, Kind::Write),
        _ => ("bset", altered, Kind::Write),
    };
    Ok(Insn::new(name)
        .with(number)
        .with(s.operand(op, 1, allowed, kind)?))
}

fn peripheral(s: &mut Stream<'_>, op: u16) -> Decoded {
    let size = if op & 0x40 == 0 { ".w" } else { ".l" };
    let displacement = s.word()? as i16;
    let memory = Operand::Ea(Ea::Displacement(op & 7, displacement), Kind::Read);
    let register = dn(op >> 9);
    let (source, target) = if op & 0x80 == 0 {
        (memory, register)
    } else {
        (register, memory)
    };
    Ok(Insn::sized("movep", size).with(source).with(target))
}

/// `ori`, `andi`, `subi`, `addi`, `eori` and `cmpi`.
fn with_immediate(s: &mut Stream<'_>, op: u16) -> Decoded {
    let high = op >> 9 & 7;
    let name = match high {
        0 => "ori",
        1 => "andi",
        2 => "subi",
        3 => "addi",
        5 => "eori",
        _ => "cmpi",
    };
    let (suffix, bytes) = size(op >> 6);
    // The logical ones also have forms for the status register.
    if op & 0x3f == 0x3c {
        if !matches!(high, 0 | 1 | 5) || bytes == 4 {
            return Err(Fail::Undefined);
        }
        let register = if bytes == 1 { "ccr" } else { "sr" };
        let value = Operand::Immediate(s.immediate(bytes)?);
        return Ok(Insn::sized(name, suffix)
            .with(value)
            .with(Operand::Register(register)));
    }
    let compare = high == 6;
    let (allowed, kind) = if compare {
        (DATA & !IMMEDIATE, Kind::Read)
    } else {
        (DATA & ALTERABLE, Kind::Write)
    };
    s.check(op, allowed)?;
    if compare && category(op) & PC != 0 {
        s.need(LONG)?;
    }
    let value = Operand::Immediate(s.immediate(bytes)?);
    Ok(Insn::sized(name, suffix)
        .with(value)
        .with(s.operand(op, bytes, allowed, kind)?))
}

/// `chk2` and `cmp2`.
fn bounds(s: &mut Stream<'_>, op: u16) -> Decoded {
    s.check(op, CONTROL)?;
    s.need(LONG)?;
    let extension = s.word()?;
    if extension & 0x7ff != 0 {
        return Err(Fail::Undefined);
    }
    let name = if extension & 0x800 == 0 {
        "cmp2"
    } else {
        "chk2"
    };
    let (suffix, bytes) = size(op >> 9);
    Ok(Insn::sized(name, suffix)
        .with(s.operand(op, bytes, CONTROL, Kind::Read)?)
        .with(Operand::Register(register(extension >> 12))))
}

/// `callm` and `rtm`, which only the 68020 has.
fn module(s: &mut Stream<'_>, op: u16) -> Decoded {
    if op & 0x30 == 0 {
        s.need(M68020)?;
        return Ok(Insn::new("rtm").with(Operand::Register(register(op & 15))));
    }
    s.check(op, CONTROL)?;
    s.need(M68020)?;
    let count = s.word()?;
    if count > 0xff {
        return Err(Fail::Undefined);
    }
    Ok(Insn::new("callm")
        .with(Operand::Immediate(count.into()))
        .with(s.operand(op, 4, CONTROL, Kind::Read)?))
}

/// `cas` and `cas2`.
fn compare_and_swap(s: &mut Stream<'_>, op: u16) -> Decoded {
    let high = op >> 9 & 7;
    let (suffix, bytes) = size(high.wrapping_sub(5));
    if op & 0x3f == 0x3c && high != 5 {
        s.need(FROM_68020)?;
        let first = s.word()?;
        let second = s.word()?;
        if (first | second) & 0x0e38 != 0 {
            return Err(Fail::Undefined);
        }
        return Ok(Insn::sized("cas2", suffix)
            .with(Operand::Pair(data_register(first), data_register(second)))
            .with(Operand::Pair(
                data_register(first >> 6),
                data_register(second >> 6),
            ))
            .with(Operand::Indirects(
                register(first >> 12),
                register(second >> 12),
            )));
    }
    let allowed = MEMORY & ALTERABLE;
    s.check(op, allowed)?;
    s.need(FROM_68020)?;
    let extension = s.word()?;
    if extension & 0xfe38 != 0 {
        return Err(Fail::Undefined);
    }
    Ok(Insn::sized("cas", suffix)
        .with(dn(extension))
        .with(dn(extension >> 6))
        .with(s.operand(op, bytes, allowed, Kind::Write)?))
}

/// `moves`.
fn alternate_space(s: &mut Stream<'_>, op: u16) -> Decoded {
    let (suffix, bytes) = size(op >> 6);
    let allowed = MEMORY & ALTERABLE;
    s.check(op, allowed)?;
    s.need(FROM_68010)?;
    let extension = s.word()?;
    if extension & 0x7ff != 0 {
        return Err(Fail::Undefined);
    }
    let register = Operand::Register(register(extension >> 12));
    let insn = Insn::sized("moves", suffix);
    Ok(if extension & 0x800 == 0 {
        insn.with(s.operand(op, bytes, allowed, Kind::Read)?)
            .with(register)
    } else {
        insn.with(register)
            .with(s.operand(op, bytes, allowed, Kind::Write)?)
    })
}

/// Lines 1 to 3: `move` and `movea`.
pub(super) fn copy(s: &mut Stream<'_>, op: u16) -> Decoded {
    let (suffix, bytes) = match op >> 12 {
        1 => (".b", 1),
        3 => (".w", 2),
        _ => (".l", 4),
    };
    // The destination has its mode and register the other way round.
    let target = (op >> 3 & 0x38) | (op >> 9 & 7);
    let barred = if bytes == 1 { AN } else { 0 };
    let (sources, targets) = (ALL & !barred, ALTERABLE & !barred);
    s.check(op, sources)?;
    s.check(target, targets)?;
    let name = if category(target) == AN {
        "movea"
    } else {
        "move"
    };
    let from = s.operand(op, bytes, sources, Kind::Read)?;
    let to = s.operand(target, bytes, targets, Kind::Write)?;
    Ok(Insn::sized(name, suffix).with(from).with(to))
}

/// Line 4.
pub(super) fn miscellaneous(s: &mut Stream<'_>, op: u16) -> Decoded {
    let fixed = match op {
        0x4afc => Some("illegal"),
        0x4e70 => Some("reset"),
        0x4e71 => Some("nop"),
        0x4e73 => Some("rte"),
        0x4e75 => Some("rts"),
        0x4e76 => Some("trapv"),
        0x4e77 => Some("rtr"),
        _ => None,
    };
    if let Some(name) = fixed {
        return Ok(Insn::new(name));
    }
    match op {
        0x4afa => {
            s.need(CPU32)?;
            return Ok(Insn::new("bgnd"));
        }
        0x4e72 => {
            return Ok(Insn::new("stop").with(Operand::Immediate(s.word()?.into())));
        }
        0x4e74 => {
            s.need(FROM_68010)?;
            return Ok(Insn::new("rtd").with(Operand::Signed(i32::from(s.word()? as i16))));
        }
        0x4e7a | 0x4e7b => return control_register(s, op),
        _ => {}
    }
    if op & 0x100 != 0 {
        return check_or_load(s, op);
    }
    let field = op >> 6 & 3;
    let altered = DATA & ALTERABLE;
    match (op >> 9 & 7, field) {
        (0, 3) => from_status(s, op, "sr"),
        (1, 3) => {
            s.check(op, altered)?;
            s.need(FROM_68010)?;
            from_status(s, op, "ccr")
        }
        (2, 3) => to_status(s, op, "ccr"),
        (3, 3) => to_status(s, op, "sr"),
        (0, _) => unary(s, op, "negx"),
        (1, _) => unary(s, op, "clr"),
        (2, _) => unary(s, op, "neg"),
        (3, _) => unary(s, op, "not"),
        (4, 0) if op & 0x38 == 0x08 => {
            s.need(LONG)?;
            let displacement = s.long()? as i32;
            Ok(Insn::sized("link", ".l")
                .with(an(op))
                .with(Operand::Signed(displacement)))
        }
        (4, 0) => Ok(Insn::new("nbcd").with(s.operand(op, 1, altered, Kind::Write)?)),
        (4, 1) => match op & 0x38 {
            0x00 => Ok(Insn::new("swap").with(dn(op))),
            0x08 => {
                s.need(FROM_68010)?;
                Ok(Insn::new("bkpt").with(Operand::Count((op & 7).into())))
            }
            _ => Ok(Insn::new("pea").with(s.operand(op, 4, CONTROL, Kind::Read)?)),
        },
        (4, _) if op & 0x38 == 0 => {
            let suffix = if field == 2 { ".w" } else { ".l" };
            Ok(Insn::sized("ext", suffix).with(dn(op)))
        }
        (4, _) => multiple(s, op, true),
        (5, 3) => Ok(Insn::new("tas").with(s.operand(op, 1, altered, Kind::Write)?)),
        (5, _) => test(s, op),
        (6, 0) => long_arithmetic(s, op, false),
        (6, 1) => long_arithmetic(s, op, true),
        (6, _) => multiple(s, op, false),
        (7, 1) => system_control(s, op),
        (7, 2) => Ok(Insn::new("jsr").with(s.operand(op, 4, CONTROL, Kind::Call)?)),
        (7, 3) => Ok(Insn::new("jmp").with(s.operand(op, 4, CONTROL, Kind::Jump)?)),
        _ => Err(Fail::Undefined),
    }
}

/// `chk`, `lea` and `extb.l`.
fn check_or_load(s: &mut Stream<'_>, op: u16) -> Decoded {
    if op & 0xfff8 == 0x49c0 {
        s.need(LONG)?;
        return Ok(Insn::sized("extb", ".l").with(dn(op)));
    }
    let number = op >> 9;
    let (suffix, bytes) = match op >> 6 & 3 {
        3 => {
            return Ok(Insn::new("lea")
                .with(s.operand(op, 4, CONTROL, Kind::Read)?)
                .with(an(number)));
        }
        2 => (".w", 2),
        0 => {
            s.check(op, DATA)?;
            s.need(LONG)?;
            (".l", 4)
        }
        _ => return Err(Fail::Undefined),
    };
    Ok(Insn::sized("chk", suffix)
        .with(s.operand(op, bytes, DATA, Kind::Read)?)
        .with(dn(number)))
}

fn from_status(s: &mut Stream<'_>, op: u16, register: &'static str) -> Decoded {
    Ok(Insn::sized("move", ".w")
        .with(Operand::Register(register))
        .with(s.operand(op, 2, DATA & ALTERABLE, Kind::Write)?))
}

fn to_status(s: &mut Stream<'_>, op: u16, register: &'static str) -> Decoded {
    Ok(Insn::sized("move", ".w")
        .with(s.operand(op, 2, DATA, Kind::Read)?)
        .with(Operand::Register(register)))
}

/// `negx`, `clr`, `neg` and `not`.
fn unary(s: &mut Stream<'_>, op: u16, name: &'static str) -> Decoded {
    let (suffix, bytes) = size(op >> 6);
    Ok(Insn::sized(name, suffix).with(s.operand(op, bytes, DATA & ALTERABLE, Kind::Write)?))
}

fn test(s: &mut Stream<'_>, op: u16) -> Decoded {
    let (suffix, bytes) = size(op >> 6);
    let allowed = if bytes == 1 { DATA } else { ALL };
    s.check(op, allowed)?;
    if category(op) & (AN | PC | IMMEDIATE) != 0 {
        s.need(LONG)?;
    }
    Ok(Insn::sized("tst", suffix).with(s.operand(op, bytes, allowed, Kind::Read)?))
}

/// `trap`, `link.w`, `unlk` and the moves of the user stack pointer.
pub(super) fn system_control(s: &mut Stream<'_>, op: u16) -> Decoded {
    let usp = Operand::Register("usp");
    Ok(match op & 0x3f {
        0x00..=0x0f => Insn::new("trap").with(Operand::Count((op & 15).into())),
        0x10..=0x17 => Insn::sized("link", ".w")
            .with(an(op))
            .with(Operand::Signed(i32::from(s.word()? as i16))),
        0x18..=0x1f => Insn::new("unlk").with(an(op)),
        0x20..=0x27 => Insn::sized("move", ".l").with(an(op)).with(usp),
        0x28..=0x2f => Insn::sized("move", ".l").with(usp).with(an(op)),
        _ => return Err(Fail::Undefined),
    })
}

/// `movec`.
fn control_register(s: &mut Stream<'_>, op: u16) -> Decoded {
    s.need(FROM_68010)?;
    let extension = s.word()?;
    let (name, processors) = match extension & 0xfff {
        0x000 => ("sfc", FROM_68010),
        0x001 => ("dfc", FROM_68010),
        0x002 => ("cacr", FROM_68020),
        0x003 => ("tc", M68040),
        0x004 => ("itt0", M68040),
        0x005 => ("itt1", M68040),
        0x006 => ("dtt0", M68040),
        0x007 => ("dtt1", M68040),
        0x800 => ("usp", FROM_68010),
        0x801 => ("vbr", FROM_68010),
        0x802 => ("caar", M68020 | M68030),
        0x803 => ("msp", FROM_68020),
        0x804 => ("isp", FROM_68020),
        0x805 => ("mmusr", M68040),
        0x806 => ("urp", M68040),
        0x807 => ("srp", M68040),
        _ => return Err(Fail::Undefined),
    };
    s.need(processors)?;
    let control = Operand::Register(name);
    let general = Operand::Register(register(extension >> 12));
    let (source, target) = if op & 1 == 0 {
        (control, general)
    } else {
        (general, control)
    };
    Ok(Insn::new("movec").with(source).with(target))
}

/// `movem`.
pub(super) fn multiple(s: &mut Stream<'_>, op: u16, to_memory: bool) -> Decoded {
    let (suffix, bytes) = if op & 0x40 == 0 { (".w", 2) } else { (".l", 4) };
    let allowed = if to_memory {
        (CONTROL & ALTERABLE) | PRE
    } else {
        CONTROL | POST
    };
    s.check(op, allowed)?;
    let mut mask = s.word()?;
    // Predecrement stores from `a7` down to `d0`.
    if category(op) == PRE {
        mask = mask.reverse_bits();
    }
    let list = Operand::Registers(mask);
    let insn = Insn::sized("movem", suffix);
    Ok(if to_memory {
        insn.with(list)
            .with(s.operand(op, bytes, allowed, Kind::Write)?)
    } else {
        insn.with(s.operand(op, bytes, allowed, Kind::Read)?)
            .with(list)
    })
}

/// The multiplications and divisions with 32 or 64 bits.
fn long_arithmetic(s: &mut Stream<'_>, op: u16, divide: bool) -> Decoded {
    s.check(op, DATA)?;
    s.need(LONG)?;
    let extension = s.word()?;
    if extension & 0x83f8 != 0 {
        return Err(Fail::Undefined);
    }
    let signed = extension & 0x800 != 0;
    let wide = extension & 0x400 != 0;
    let (low, high) = (extension >> 12 & 7, extension & 7);
    // A 32-bit dividend with a quotient and a remainder.
    let split = divide && !wide && low != high;
    let name = match (divide, signed, split) {
        (false, false, _) => "mulu",
        (false, true, _) => "muls",
        (true, false, false) => "divu",
        (true, false, true) => "divul",
        (true, true, false) => "divs",
        (true, true, true) => "divsl",
    };
    let result = if wide || split {
        Operand::Pair(data_register(high), data_register(low))
    } else {
        dn(low)
    };
    Ok(Insn::sized(name, ".l")
        .with(s.operand(op, 4, DATA, Kind::Read)?)
        .with(result))
}

/// Line 5: `addq`, `subq`, `scc`, `dbcc` and `trapcc`.
pub(super) fn quick(s: &mut Stream<'_>, op: u16) -> Decoded {
    if op & 0xc0 != 0xc0 {
        let (suffix, bytes) = size(op >> 6);
        let name = if op & 0x100 == 0 { "addq" } else { "subq" };
        let count = match op >> 9 & 7 {
            0 => 8,
            count => count,
        };
        let allowed = if bytes == 1 {
            ALTERABLE & !AN
        } else {
            ALTERABLE
        };
        return Ok(Insn::sized(name, suffix)
            .with(Operand::Count(count.into()))
            .with(s.operand(op, bytes, allowed, Kind::Write)?));
    }
    let condition = condition(op);
    Ok(match op & 0x3f {
        0x08..=0x0f => {
            let base = s.here();
            let target = base.wrapping_add(s.word()? as i16 as u32);
            Insn::parts(["db", condition, ""])
                .with(dn(op))
                .with(Operand::Branch(Kind::Branch, target))
        }
        0x3a => {
            s.need(LONG)?;
            Insn::parts(["trap", condition, ".w"]).with(Operand::Immediate(s.word()?.into()))
        }
        0x3b => {
            s.need(LONG)?;
            Insn::parts(["trap", condition, ".l"]).with(Operand::Immediate(s.long()?.into()))
        }
        0x3c => {
            s.need(LONG)?;
            Insn::parts(["trap", condition, ""])
        }
        _ => Insn::parts(["s", condition, ""]).with(s.operand(
            op,
            1,
            DATA & ALTERABLE,
            Kind::Write,
        )?),
    })
}

/// Line 6: `bra`, `bsr` and `bcc`.
pub(super) fn branch(s: &mut Stream<'_>, op: u16) -> Decoded {
    let (name, condition, kind) = match op >> 8 & 15 {
        0 => ("bra", "", Kind::Jump),
        1 => ("bsr", "", Kind::Call),
        _ => ("b", condition(op), Kind::Branch),
    };
    let base = s.here();
    let (suffix, displacement) = match op & 0xff {
        0 => (".w", s.word()? as i16 as u32),
        0xff => {
            s.need(LONG | coldfire::FROM_B)?;
            (".l", s.long()?)
        }
        byte => (".s", byte as u8 as i8 as u32),
    };
    Ok(Insn::parts([name, condition, suffix])
        .with(Operand::Branch(kind, base.wrapping_add(displacement))))
}

/// Line 7.
pub(super) fn move_quick(op: u16) -> Decoded {
    if op & 0x100 != 0 {
        return Err(Fail::Undefined);
    }
    Ok(Insn::new("moveq")
        .with(Operand::Signed(i32::from(op as u8 as i8)))
        .with(dn(op >> 9)))
}

/// The two operands of `abcd`, `addx` and the like: data registers, or memory
/// with predecrement.
fn register_pair(op: u16) -> (Operand, Operand) {
    let (number, other) = (op >> 9 & 7, op & 7);
    if op & 8 == 0 {
        (dn(other), dn(number))
    } else {
        let memory = |number| Operand::Ea(Ea::PreDecrement(number), Kind::Write);
        (memory(other), memory(number))
    }
}

/// Lines 8 and C: `or`, `and`, the word multiplications and divisions, `sbcd`,
/// `abcd`, `pack`, `unpk` and `exg`.
pub(super) fn logic(s: &mut Stream<'_>, op: u16) -> Decoded {
    let and = op >> 12 == 12;
    let opmode = op >> 6 & 7;
    let number = op >> 9 & 7;
    let (suffix, bytes) = size(opmode);
    let name = if and { "and" } else { "or" };
    Ok(match opmode {
        3 | 7 => {
            let name = match (and, opmode) {
                (true, 3) => "mulu",
                (true, _) => "muls",
                (false, 3) => "divu",
                (false, _) => "divs",
            };
            Insn::sized(name, ".w")
                .with(s.operand(op, 2, DATA, Kind::Read)?)
                .with(dn(number))
        }
        0..=2 => Insn::sized(name, suffix)
            .with(s.operand(op, bytes, DATA, Kind::Read)?)
            .with(dn(number)),
        _ if op & 0x30 == 0 => return decimal_or_exchange(s, op),
        _ => Insn::sized(name, suffix).with(dn(number)).with(s.operand(
            op,
            bytes,
            MEMORY & ALTERABLE,
            Kind::Write,
        )?),
    })
}

/// Lines 8 and C where the other operand would be a register.
fn decimal_or_exchange(s: &mut Stream<'_>, op: u16) -> Decoded {
    let and = op >> 12 == 12;
    let (number, other) = (op >> 9, op);
    let memory = op & 8 != 0;
    let (source, target) = register_pair(op);
    Ok(match (and, op >> 6 & 7) {
        (false, 4) => Insn::new("sbcd").with(source).with(target),
        (true, 4) => Insn::new("abcd").with(source).with(target),
        (false, opmode) => {
            s.need(FROM_68020)?;
            let name = if opmode == 5 { "pack" } else { "unpk" };
            Insn::new(name)
                .with(source)
                .with(target)
                .with(Operand::Immediate(s.word()?.into()))
        }
        (true, 5) if memory => Insn::new("exg").with(an(number)).with(an(other)),
        (true, 5) => Insn::new("exg").with(dn(number)).with(dn(other)),
        (true, 6) if memory => Insn::new("exg").with(dn(number)).with(an(other)),
        _ => return Err(Fail::Undefined),
    })
}

/// Lines 9 and D: `sub`, `add` and their forms with an address register and
/// with the extend bit.
pub(super) fn arithmetic(s: &mut Stream<'_>, op: u16) -> Decoded {
    let add = op >> 12 == 13;
    let opmode = op >> 6 & 7;
    let number = op >> 9 & 7;
    let (suffix, bytes) = size(opmode);
    let name = if add { "add" } else { "sub" };
    Ok(match opmode {
        3 | 7 => {
            let (suffix, bytes) = if opmode == 3 { (".w", 2) } else { (".l", 4) };
            let name = if add { "adda" } else { "suba" };
            Insn::sized(name, suffix)
                .with(s.operand(op, bytes, ALL, Kind::Read)?)
                .with(an(number))
        }
        0..=2 => {
            let allowed = if bytes == 1 { DATA } else { ALL };
            Insn::sized(name, suffix)
                .with(s.operand(op, bytes, allowed, Kind::Read)?)
                .with(dn(number))
        }
        _ if op & 0x30 == 0 => {
            let name = if add { "addx" } else { "subx" };
            let (source, target) = register_pair(op);
            Insn::sized(name, suffix).with(source).with(target)
        }
        _ => Insn::sized(name, suffix).with(dn(number)).with(s.operand(
            op,
            bytes,
            MEMORY & ALTERABLE,
            Kind::Write,
        )?),
    })
}

/// Line B: `cmp`, `cmpa`, `cmpm` and `eor`.
pub(super) fn compare(s: &mut Stream<'_>, op: u16) -> Decoded {
    let opmode = op >> 6 & 7;
    let number = op >> 9 & 7;
    let (suffix, bytes) = size(opmode);
    Ok(match opmode {
        3 | 7 => {
            let (suffix, bytes) = if opmode == 3 { (".w", 2) } else { (".l", 4) };
            Insn::sized("cmpa", suffix)
                .with(s.operand(op, bytes, ALL, Kind::Read)?)
                .with(an(number))
        }
        0..=2 => {
            let allowed = if bytes == 1 { DATA } else { ALL };
            Insn::sized("cmp", suffix)
                .with(s.operand(op, bytes, allowed, Kind::Read)?)
                .with(dn(number))
        }
        _ if op & 0x38 == 0x08 => {
            let memory = |number| Operand::Ea(Ea::PostIncrement(number), Kind::Read);
            Insn::sized("cmpm", suffix)
                .with(memory(op & 7))
                .with(memory(number))
        }
        _ => Insn::sized("eor", suffix).with(dn(number)).with(s.operand(
            op,
            bytes,
            DATA & ALTERABLE,
            Kind::Write,
        )?),
    })
}

const SHIFTS: [[&str; 2]; 4] = [
    ["asr", "asl"],
    ["lsr", "lsl"],
    ["roxr", "roxl"],
    ["ror", "rol"],
];

/// A shift or rotate of a data register.
pub(super) fn shift_register(op: u16) -> Insn {
    let name = SHIFTS[usize::from(op >> 3 & 3)][usize::from(op >> 8 & 1)];
    let (suffix, _) = size(op >> 6);
    let count = if op & 0x20 != 0 {
        dn(op >> 9)
    } else {
        Operand::Count(match op >> 9 & 7 {
            0 => 8,
            count => count.into(),
        })
    };
    Insn::sized(name, suffix).with(count).with(dn(op))
}

/// Line E: shifts, rotates and bit fields.
pub(super) fn shift(s: &mut Stream<'_>, op: u16) -> Decoded {
    if op & 0xc0 != 0xc0 {
        Ok(shift_register(op))
    } else if op & 0x800 == 0 {
        let name = SHIFTS[usize::from(op >> 9 & 3)][usize::from(op >> 8 & 1)];
        Ok(Insn::sized(name, ".w").with(s.operand(op, 2, MEMORY & ALTERABLE, Kind::Write)?))
    } else {
        bit_field(s, op)
    }
}

fn bit_field(s: &mut Stream<'_>, op: u16) -> Decoded {
    const NAMES: [&str; 8] = [
        "bftst", "bfextu", "bfchg", "bfexts", "bfclr", "bfffo", "bfset", "bfins",
    ];
    let which = usize::from(op >> 8 & 7);
    // `bfchg`, `bfclr`, `bfset` and `bfins`.
    let writes = matches!(which, 2 | 4 | 6 | 7);
    // `bfextu`, `bfexts`, `bfffo` and `bfins` have a data register.
    let registers = which & 1 != 0;
    let allowed = if writes {
        DN | (CONTROL & ALTERABLE)
    } else {
        DN | CONTROL
    };
    s.check(op, allowed)?;
    s.need(FROM_68020)?;
    let extension = s.word()?;
    let number = extension >> 12 & 7;
    if extension & 0x8000 != 0 || (!registers && number != 0) {
        return Err(Fail::Undefined);
    }
    let offset = if extension & 0x800 == 0 {
        Amount::Number((extension >> 6 & 31).into())
    } else if extension & 0x600 == 0 {
        Amount::Register(data_register(extension >> 6))
    } else {
        return Err(Fail::Undefined);
    };
    let width = if extension & 0x20 == 0 {
        Amount::Number(match extension & 31 {
            0 => 32,
            width => width.into(),
        })
    } else if extension & 0x18 == 0 {
        Amount::Register(data_register(extension))
    } else {
        return Err(Fail::Undefined);
    };
    let kind = if writes { Kind::Write } else { Kind::Read };
    let target = s.operand(op, 4, allowed, kind)?;
    let field = Operand::Field(offset, width);
    let insn = Insn::new(NAMES[which]);
    Ok(match which {
        7 => insn.with(dn(number)).with(target).with(field),
        1 | 3 | 5 => insn.with(target).with(field).with(dn(number)),
        _ => insn.with(target).with(field),
    })
}
