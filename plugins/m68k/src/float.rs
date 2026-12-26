//! The instructions of the 68881 and 68882 FPU, coprocessor 1, and of the FPU
//! of the 68040.

use hiewbie_decoder_guest::Kind;

use super::ea::{ALL, ALTERABLE, AN, CONTROL, DATA, DN, POST, PRE, category, data_register};
use super::text::{Amount, FLOAT_REGISTERS, Insn, Operand};
use super::{Decoded, FROM_68020, Fail, M68040, Stream, coldfire};

const CONDITIONS: [&str; 32] = [
    "f", "eq", "ogt", "oge", "olt", "ole", "ogl", "or", "un", "ueq", "ugt", "uge", "ult", "ule",
    "ne", "t", "sf", "seq", "gt", "ge", "lt", "le", "gl", "gle", "ngle", "ngl", "nle", "nlt",
    "nge", "ngt", "sne", "st",
];

/// The data formats in the order of their codes, with their suffix and their
/// bytes. Code 7 is the packed decimal with a k-factor in a register.
const FORMATS: [(&str, u32); 8] = [
    (".l", 4),
    (".s", 4),
    (".x", 12),
    (".p", 12),
    (".w", 2),
    (".d", 8),
    (".b", 1),
    (".p", 12),
];

pub(super) fn fp(number: u16) -> &'static str {
    FLOAT_REGISTERS[usize::from(number & 7)]
}

pub(super) fn format(code: u16) -> (&'static str, u32) {
    FORMATS[usize::from(code & 7)]
}

/// Whether the format fits in a data register: `.l`, `.s`, `.w` and `.b`.
pub(super) fn fits_register(code: u16) -> bool {
    matches!(code, 0 | 1 | 4 | 6)
}

/// The predicate `number`, of which only the first 32 exist.
fn condition(number: u16) -> Result<&'static str, Fail> {
    CONDITIONS
        .get(usize::from(number))
        .copied()
        .ok_or(Fail::Undefined)
}

pub(super) fn decode(s: &mut Stream<'_>, op: u16) -> Decoded {
    match op >> 6 & 7 {
        0 => general(s, op),
        1 => conditional(s, op),
        2 | 3 => branch(s, op),
        4 => state(s, op, "fsave", (CONTROL & ALTERABLE) | PRE, Kind::Write),
        5 => state(s, op, "frestore", CONTROL | POST, Kind::Read),
        _ => Err(Fail::Undefined),
    }
}

fn general(s: &mut Stream<'_>, op: u16) -> Decoded {
    s.need(FROM_68020)?;
    let extension = s.word()?;
    let source = extension >> 10 & 7;
    match extension >> 13 {
        0 => {
            if op & 0x3f != 0 {
                return Err(Fail::Undefined);
            }
            let name = operation(s, extension)?;
            Ok(finish(name, ".x", Operand::Register(fp(source)), extension))
        }
        2 if source == 7 => {
            if op & 0x3f != 0 {
                return Err(Fail::Undefined);
            }
            Ok(Insn::sized("fmovecr", ".x")
                .with(Operand::Immediate((extension & 0x7f).into()))
                .with(Operand::Register(fp(extension >> 7))))
        }
        2 => {
            let name = operation(s, extension)?;
            let allowed = if fits_register(source) {
                DATA
            } else {
                DATA & !DN
            };
            let (suffix, bytes) = format(source);
            let source = s.operand(op, bytes, allowed, Kind::Read)?;
            Ok(finish(name, suffix, source, extension))
        }
        3 => store(s, op, extension),
        4 | 5 => control(s, op, extension),
        6 | 7 => multiple(s, op, extension),
        _ => Err(Fail::Undefined),
    }
}

/// The mnemonic of the operation in the low seven bits.
fn operation(s: &mut Stream<'_>, extension: u16) -> Result<&'static str, Fail> {
    let name = match extension & 0x7f {
        0x00 => "fmove",
        0x01 => "fint",
        0x02 => "fsinh",
        0x03 => "fintrz",
        0x04 => "fsqrt",
        0x06 => "flognp1",
        0x08 => "fetoxm1",
        0x09 => "ftanh",
        0x0a => "fatan",
        0x0c => "fasin",
        0x0d => "fatanh",
        0x0e => "fsin",
        0x0f => "ftan",
        0x10 => "fetox",
        0x11 => "ftwotox",
        0x12 => "ftentox",
        0x14 => "flogn",
        0x15 => "flog10",
        0x16 => "flog2",
        0x18 => "fabs",
        0x19 => "fcosh",
        0x1a => "fneg",
        0x1c => "facos",
        0x1d => "fcos",
        0x1e => "fgetexp",
        0x1f => "fgetman",
        0x20 => "fdiv",
        0x21 => "fmod",
        0x22 => "fadd",
        0x23 => "fmul",
        0x24 => "fsgldiv",
        0x25 => "frem",
        0x26 => "fscale",
        0x27 => "fsglmul",
        0x28 => "fsub",
        0x30..=0x37 => "fsincos",
        0x38 => "fcmp",
        0x3a => "ftst",
        opmode => {
            let name = rounded(opmode).ok_or(Fail::Undefined)?;
            s.need(M68040)?;
            name
        }
    };
    Ok(name)
}

/// The operations that round to single or double precision, which the 68040
/// and ColdFire have.
pub(super) fn rounded(opmode: u16) -> Option<&'static str> {
    Some(match opmode {
        0x40 => "fsmove",
        0x41 => "fssqrt",
        0x44 => "fdmove",
        0x45 => "fdsqrt",
        0x58 => "fsabs",
        0x5a => "fsneg",
        0x5c => "fdabs",
        0x5e => "fdneg",
        0x60 => "fsdiv",
        0x62 => "fsadd",
        0x63 => "fsmul",
        0x64 => "fddiv",
        0x66 => "fdadd",
        0x67 => "fdmul",
        0x68 => "fssub",
        0x6c => "fdsub",
        _ => return None,
    })
}

/// Put the destination of the operation behind its source.
pub(super) fn finish(
    name: &'static str,
    size: &'static str,
    source: Operand,
    extension: u16,
) -> Insn {
    let destination = fp(extension >> 7);
    let insn = Insn::sized(name, size).with(source);
    match extension & 0x7f {
        0x3a => insn,
        // The cosine and the sine.
        0x30..=0x37 => insn.with(Operand::Pair(fp(extension), destination)),
        _ => insn.with(Operand::Register(destination)),
    }
}

/// `fmove` from a floating point register to an effective address.
fn store(s: &mut Stream<'_>, op: u16, extension: u16) -> Decoded {
    let code = extension >> 10 & 7;
    let factor = extension & 0x7f;
    let factor = match code {
        // Seven bits with a sign.
        3 => Some(Amount::Number((i32::from(factor) ^ 0x40) - 0x40)),
        7 if factor & 0x0f == 0 => Some(Amount::Register(data_register(factor >> 4))),
        7 => return Err(Fail::Undefined),
        _ if factor == 0 => None,
        _ => return Err(Fail::Undefined),
    };
    let allowed = if fits_register(code) {
        DATA & ALTERABLE
    } else {
        DATA & ALTERABLE & !DN
    };
    let (suffix, bytes) = format(code);
    let insn = Insn::sized("fmove", suffix)
        .with(Operand::Register(fp(extension >> 7)))
        .with(s.operand(op, bytes, allowed, Kind::Write)?);
    Ok(match factor {
        Some(factor) => insn.with(Operand::Factor(factor)),
        None => insn,
    })
}

/// `fmove` and `fmovem` of the control registers.
fn control(s: &mut Stream<'_>, op: u16, extension: u16) -> Decoded {
    let list = extension >> 10 & 7;
    if extension & 0x3ff != 0 || list == 0 {
        return Err(Fail::Undefined);
    }
    let to_memory = extension & 0x2000 != 0;
    let count = list.count_ones();
    let mut allowed = if to_memory { ALTERABLE } else { ALL };
    // One register fits in a data register, and `fpiar` in an address register.
    if count > 1 {
        allowed &= !DN;
    }
    if list != 1 {
        allowed &= !AN;
    }
    let name = if count == 1 { "fmove" } else { "fmovem" };
    let insn = Insn::sized(name, ".l");
    let registers = Operand::Controls(list);
    Ok(if to_memory {
        insn.with(registers)
            .with(s.operand(op, 4 * count, allowed, Kind::Write)?)
    } else {
        insn.with(s.operand(op, 4 * count, allowed, Kind::Read)?)
            .with(registers)
    })
}

/// `fmovem` of the data registers.
fn multiple(s: &mut Stream<'_>, op: u16, extension: u16) -> Decoded {
    if extension & 0x700 != 0 {
        return Err(Fail::Undefined);
    }
    let to_memory = extension & 0x2000 != 0;
    let dynamic = extension & 0x800 != 0;
    // Whether the mode is not predecrement, which turns the order of the mask.
    let forward = extension & 0x1000 != 0;
    let allowed = match (to_memory, forward) {
        (false, true) => CONTROL | POST,
        (true, true) => CONTROL & ALTERABLE,
        (true, false) => PRE,
        (false, false) => 0,
    };
    s.check(op, allowed)?;
    let list = if !dynamic {
        let [mask, _] = extension.to_le_bytes();
        Operand::Floats(if forward { mask.reverse_bits() } else { mask })
    } else if extension & 0x8f == 0 {
        Operand::Register(data_register(extension >> 4))
    } else {
        return Err(Fail::Undefined);
    };
    let insn = Insn::sized("fmovem", ".x");
    Ok(if to_memory {
        insn.with(list)
            .with(s.operand(op, 12, allowed, Kind::Write)?)
    } else {
        insn.with(s.operand(op, 12, allowed, Kind::Read)?)
            .with(list)
    })
}

/// `fscc`, `fdbcc` and `ftrapcc`.
fn conditional(s: &mut Stream<'_>, op: u16) -> Decoded {
    let field = op & 0x3f;
    let trap = matches!(field, 0x3a..=0x3c);
    let count = category(field) == AN;
    let allowed = DATA & ALTERABLE;
    if !trap && !count {
        s.check(field, allowed)?;
    }
    s.need(FROM_68020)?;
    let condition = condition(s.word()?)?;
    Ok(if count {
        let base = s.here();
        let target = base.wrapping_add(s.word()? as i16 as u32);
        Insn::parts(["fdb", condition, ""])
            .with(Operand::Register(data_register(op)))
            .with(Operand::Branch(Kind::Branch, target))
    } else if field == 0x3a {
        Insn::parts(["ftrap", condition, ".w"]).with(Operand::Immediate(s.word()?.into()))
    } else if field == 0x3b {
        Insn::parts(["ftrap", condition, ".l"]).with(Operand::Immediate(s.long()?.into()))
    } else if field == 0x3c {
        Insn::parts(["ftrap", condition, ""])
    } else {
        Insn::parts(["fs", condition, ""]).with(s.operand(field, 1, allowed, Kind::Write)?)
    })
}

/// `fbcc` and `fnop`.
pub(super) fn branch(s: &mut Stream<'_>, op: u16) -> Decoded {
    let condition = condition(op & 0x3f)?;
    s.need(FROM_68020 | coldfire::FPU)?;
    let base = s.here();
    let (suffix, displacement) = if op & 0x40 == 0 {
        (".w", s.word()? as i16 as u32)
    } else {
        (".l", s.long()?)
    };
    // `fbf.w` to the next instruction.
    if op & 0x7f == 0 && displacement == 0 {
        return Ok(Insn::new("fnop"));
    }
    Ok(Insn::parts(["fb", condition, suffix]).with(Operand::Branch(
        Kind::Branch,
        base.wrapping_add(displacement),
    )))
}

/// `fsave` and `frestore`.
fn state(s: &mut Stream<'_>, op: u16, name: &'static str, allowed: u16, kind: Kind) -> Decoded {
    s.check(op, allowed)?;
    s.need(FROM_68020)?;
    Ok(Insn::new(name).with(s.operand(op, 4, allowed, kind)?))
}
