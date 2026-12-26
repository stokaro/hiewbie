//! The ColdFire processors, written from the ColdFire Family Programmer's
//! Reference Manual (CFPRM Rev. 3). They have a part of the 68000 family's
//! instructions with fewer sizes and addressing modes, instructions of their
//! own, a multiply-accumulate unit and an FPU. No instruction has more than
//! three words.

use hiewbie_decoder_guest::Kind;

use super::ea::{
    ABSOLUTE, ALL, ALTERABLE, AN, CONTROL, DATA, DISPLACEMENT, DN, Ea, IMMEDIATE, INDEXED,
    INDIRECT, MEMORY, PC_DISPLACEMENT, PC_INDEXED, POST, PRE, SHORT, category, data_register,
    register,
};
use super::float;
use super::integer::{self, an, dn};
use super::text::{Insn, Operand};
use super::{Decoded, FIRST_COLDFIRE, Fail, Stream};

/// One `cpu=` line of the manifest, counted from the first one of ColdFire.
const fn line(number: usize) -> u16 {
    1 << (FIRST_COLDFIRE + number)
}

// Each instruction set has a line with the MAC and one with the EMAC.
const ISA_A: u16 = line(0) | line(1);
const ISA_A_PLUS: u16 = line(2) | line(3);
const ISA_B: u16 = line(4) | line(5);
const ISA_C: u16 = line(6) | line(7);
/// The processors with four accumulators.
const EMAC: u16 = line(1) | line(3) | line(5) | line(7);
/// The V4e core, which alone has the FPU.
pub(super) const FPU: u16 = line(5);
/// All processors of this module.
pub(super) const EVERY: u16 = ISA_A | ISA_A_PLUS | ISA_B | ISA_C;

/// What ISA_B added and ISA_C has too.
pub(super) const FROM_B: u16 = ISA_B | ISA_C;
/// What ISA_A+ added and ISA_C has too.
const BITS: u16 = ISA_A_PLUS | ISA_C;

/// `(An)` and `(d16,An)`.
const SHORT_CONTROL: u16 = INDIRECT | DISPLACEMENT;
/// The operands of memory that leave room for one more extension word.
const SHORT_MEMORY: u16 = SHORT_CONTROL | POST | PRE;
/// The destinations in memory.
const STORED: u16 = MEMORY & ALTERABLE;

pub(super) fn decode(s: &mut Stream<'_>, op: u16) -> Decoded {
    match op >> 12 {
        0x0 => zero(s, op),
        0x1..=0x3 => copy(s, op),
        0x4 => miscellaneous(s, op),
        0x5 => quick(s, op),
        0x6 => integer::branch(s, op),
        0x7 => extend(s, op),
        0x8 | 0xc => logic(s, op),
        0x9 | 0xd => arithmetic(s, op),
        0xa => accumulate(s, op),
        0xb => compare(s, op),
        0xe => shift(op),
        _ => coprocessor(s, op),
    }
}

/// An immediate and the data register that it changes, both with 32 bits.
fn immediate(s: &mut Stream<'_>, op: u16, name: &'static str) -> Decoded {
    let value = Operand::Immediate(s.immediate(4)?);
    Ok(Insn::sized(name, ".l").with(value).with(dn(op)))
}

/// Line 0: bit operations, immediates and the bit instructions of ISA_A+.
fn zero(s: &mut Stream<'_>, op: u16) -> Decoded {
    if op & 0x100 != 0 {
        let allowed = if op & 0xc0 == 0 {
            DATA & !IMMEDIATE
        } else {
            DATA & ALTERABLE
        };
        return bit(s, op, dn(op >> 9), allowed);
    }
    if op & 0xff00 == 0x0800 {
        s.check(op, DN | SHORT_MEMORY)?;
        let number = Operand::Count((s.word()? & 0xff).into());
        return bit(s, op, number, DN | SHORT_MEMORY);
    }
    if op & 0x38 != 0 {
        return Err(Fail::Undefined);
    }
    match op >> 6 {
        0x02 => immediate(s, op, "ori"),
        0x0a => immediate(s, op, "andi"),
        0x12 => immediate(s, op, "subi"),
        0x1a => immediate(s, op, "addi"),
        0x2a => immediate(s, op, "eori"),
        0x32 => immediate(s, op, "cmpi"),
        size @ (0x30 | 0x31) => {
            s.need(FROM_B)?;
            let (suffix, bytes) = integer::size(size);
            let value = Operand::Immediate(s.immediate(bytes)?);
            Ok(Insn::sized("cmpi", suffix).with(value).with(dn(op)))
        }
        which @ (0x03 | 0x0b | 0x13) => {
            s.need(BITS)?;
            let name = match which {
                0x03 => "bitrev",
                0x0b => "byterev",
                _ => "ff1",
            };
            Ok(Insn::sized(name, ".l").with(dn(op)))
        }
        _ => Err(Fail::Undefined),
    }
}

fn bit(s: &mut Stream<'_>, op: u16, number: Operand, allowed: u16) -> Decoded {
    let (name, kind) = match op >> 6 & 3 {
        0 => ("btst", Kind::Read),
        1 => ("bchg", Kind::Write),
        2 => ("bclr", Kind::Write),
        _ => ("bset", Kind::Write),
    };
    Ok(Insn::new(name)
        .with(number)
        .with(s.operand(op, 1, allowed, kind)?))
}

/// Lines 1 to 3: `move` and `movea`. The two operands share two words.
fn copy(s: &mut Stream<'_>, op: u16) -> Decoded {
    let target = category((op >> 3 & 0x38) | (op >> 9 & 7));
    let wide = INDEXED | SHORT | ABSOLUTE;
    match category(op) {
        DISPLACEMENT | PC_DISPLACEMENT if target & wide != 0 => {
            return Err(Fail::Undefined);
        }
        INDEXED | PC_INDEXED | SHORT | ABSOLUTE | IMMEDIATE
            if target & (wide | DISPLACEMENT) != 0 =>
        {
            // An immediate of one word leaves room for a displacement.
            if category(op) != IMMEDIATE || target != DISPLACEMENT || op >> 12 == 2 {
                return Err(Fail::Undefined);
            }
            s.need(FROM_B)?;
        }
        _ => {}
    }
    integer::copy(s, op)
}

/// Line 4.
fn miscellaneous(s: &mut Stream<'_>, op: u16) -> Decoded {
    let fixed = match op {
        0x4ac8 => Some("halt"),
        0x4acc => Some("pulse"),
        0x4afc => Some("illegal"),
        0x4e71 => Some("nop"),
        0x4e73 => Some("rte"),
        0x4e75 => Some("rts"),
        _ => None,
    };
    if let Some(name) = fixed {
        return Ok(Insn::new(name));
    }
    match op {
        0x40e7 => {
            // The second word is that of `move.w #data,sr`.
            if s.word()? != 0x46fc {
                return Err(Fail::Undefined);
            }
            s.need(BITS)?;
            return Ok(Insn::new("strldsr").with(Operand::Immediate(s.word()?.into())));
        }
        0x4e72 => {
            return Ok(Insn::new("stop").with(Operand::Immediate(s.word()?.into())));
        }
        0x4e7b => return control_register(s),
        _ => {}
    }
    if op & 0x1c0 == 0x1c0 && op & 0x38 != 0 {
        return Ok(Insn::new("lea")
            .with(s.operand(op, 4, CONTROL, Kind::Read)?)
            .with(an(op >> 9)));
    }
    let data = op & 0x38 == 0;
    let long = |name| -> Decoded { Ok(Insn::sized(name, ".l").with(dn(op))) };
    let status = |register, first| -> Decoded {
        let insn = Insn::sized("move", ".w");
        let register = Operand::Register(register);
        Ok(if first {
            insn.with(register).with(dn(op))
        } else {
            insn.with(dn(op)).with(register)
        })
    };
    match op >> 6 & 0x3f {
        0x02 if data => long("negx"),
        0x03 if data => status("sr", true),
        0x08..=0x0a => {
            let (suffix, bytes) = integer::size(op >> 6);
            Ok(Insn::sized("clr", suffix).with(s.operand(
                op,
                bytes,
                DATA & ALTERABLE,
                Kind::Write,
            )?))
        }
        0x0b if data => status("ccr", true),
        0x12 if data => long("neg"),
        0x13 => Ok(Insn::sized("move", ".b")
            .with(s.operand(op, 1, DN | IMMEDIATE, Kind::Read)?)
            .with(Operand::Register("ccr"))),
        0x1a if data => long("not"),
        0x1b => Ok(Insn::sized("move", ".w")
            .with(s.operand(op, 2, DN | IMMEDIATE, Kind::Read)?)
            .with(Operand::Register("sr"))),
        0x21 if data => Ok(Insn::new("swap").with(dn(op))),
        0x21 => Ok(Insn::new("pea").with(s.operand(op, 4, CONTROL, Kind::Read)?)),
        0x22 if data => Ok(Insn::sized("ext", ".w").with(dn(op))),
        0x23 if data => long("ext"),
        0x27 if data => long("extb"),
        0x23 => multiple(s, op, true),
        0x33 => multiple(s, op, false),
        0x28..=0x2a => {
            let (suffix, bytes) = integer::size(op >> 6);
            let allowed = if bytes == 1 { DATA } else { ALL };
            Ok(Insn::sized("tst", suffix).with(s.operand(op, bytes, allowed, Kind::Read)?))
        }
        0x2b => {
            s.check(op, STORED)?;
            s.need(FROM_B)?;
            Ok(Insn::new("tas").with(s.operand(op, 1, STORED, Kind::Write)?))
        }
        0x30 => long_multiply(s, op),
        0x31 => long_divide(s, op),
        0x32 if data => {
            s.need(FROM_B)?;
            long("sats")
        }
        0x39 => {
            // The user stack pointer came with ISA_A+.
            if op & 0x30 == 0x20 {
                s.need(BITS | ISA_B)?;
            }
            integer::system_control(s, op)
        }
        0x3a => Ok(Insn::new("jsr").with(s.operand(op, 4, CONTROL, Kind::Call)?)),
        0x3b => Ok(Insn::new("jmp").with(s.operand(op, 4, CONTROL, Kind::Jump)?)),
        _ => Err(Fail::Undefined),
    }
}

/// `movem.l`.
fn multiple(s: &mut Stream<'_>, op: u16, to_memory: bool) -> Decoded {
    s.check(op, SHORT_CONTROL)?;
    integer::multiple(s, op, to_memory)
}

/// `mulu.l` and `muls.l` with a product of 32 bits.
fn long_multiply(s: &mut Stream<'_>, op: u16) -> Decoded {
    let allowed = DN | SHORT_MEMORY;
    s.check(op, allowed)?;
    let extension = s.word()?;
    if extension & 0x87ff != 0 {
        return Err(Fail::Undefined);
    }
    let name = if extension & 0x800 == 0 {
        "mulu"
    } else {
        "muls"
    };
    Ok(Insn::sized(name, ".l")
        .with(s.operand(op, 4, allowed, Kind::Read)?)
        .with(dn(extension >> 12)))
}

/// `divu.l` and `divs.l`, and `remu.l` and `rems.l`, whose remainder has a
/// register of its own.
fn long_divide(s: &mut Stream<'_>, op: u16) -> Decoded {
    let allowed = DN | SHORT_MEMORY;
    s.check(op, allowed)?;
    let extension = s.word()?;
    if extension & 0x87f8 != 0 {
        return Err(Fail::Undefined);
    }
    let (number, rest) = (extension >> 12 & 7, extension & 7);
    let name = match (extension & 0x800 != 0, number == rest) {
        (false, true) => "divu",
        (true, true) => "divs",
        (false, false) => "remu",
        (true, false) => "rems",
    };
    let result = if number == rest {
        dn(number)
    } else {
        Operand::Pair(data_register(rest), data_register(number))
    };
    Ok(Insn::sized(name, ".l")
        .with(s.operand(op, 4, allowed, Kind::Read)?)
        .with(result))
}

/// `movec`, which only writes a control register.
fn control_register(s: &mut Stream<'_>) -> Decoded {
    let extension = s.word()?;
    let insn = Insn::new("movec").with(Operand::Register(register(extension >> 12)));
    let name = match extension & 0xfff {
        0x002 => "cacr",
        0x003 => "asid",
        0x004 => "acr0",
        0x005 => "acr1",
        0x006 => "acr2",
        0x007 => "acr3",
        0x008 => "mmubar",
        // The next five are not in the manual. GNU as has them for the devices
        // that added them.
        0x009 => "rgpiobar",
        0x00c => "acr4",
        0x00d => "acr5",
        0x00e => "acr6",
        0x00f => "acr7",
        0x801 => "vbr",
        0x80f => "pc",
        0xc00 => "rombar0",
        0xc01 => "rombar1",
        0xc04 => "rambar0",
        0xc05 => "rambar1",
        0xc0c => "mpcr",
        0xc0d => "edrambar",
        0xc0e => "secmbar",
        0xc0f => "mbar",
        0xd02 => "pcr1u0",
        0xd03 => "pcr1l0",
        0xd04 => "pcr2u0",
        0xd05 => "pcr2l0",
        0xd06 => "pcr3u0",
        0xd07 => "pcr3l0",
        0xd0a => "pcr1u1",
        0xd0b => "pcr1l1",
        0xd0c => "pcr2u1",
        0xd0d => "pcr2l1",
        0xd0e => "pcr3u1",
        0xd0f => "pcr3l1",
        // Each device adds its own, and the instruction stays legal.
        number => return Ok(insn.with(Operand::Space(number))),
    };
    Ok(insn.with(Operand::Register(name)))
}

/// Line 5: `addq`, `subq`, `scc` and `tpf`.
fn quick(s: &mut Stream<'_>, op: u16) -> Decoded {
    match op & 0xff {
        0xfa if op == 0x51fa => {
            Ok(Insn::sized("tpf", ".w").with(Operand::Immediate(s.word()?.into())))
        }
        0xfb if op == 0x51fb => {
            Ok(Insn::sized("tpf", ".l").with(Operand::Immediate(s.long()?.into())))
        }
        0xfc if op == 0x51fc => Ok(Insn::new("tpf")),
        // The long forms of `addq` and `subq`, and `scc` of a data register.
        0x80..=0xc7 => integer::quick(s, op),
        _ => Err(Fail::Undefined),
    }
}

/// Line 7: `moveq`, `mvs` and `mvz`.
fn extend(s: &mut Stream<'_>, op: u16) -> Decoded {
    if op & 0x100 == 0 {
        return integer::move_quick(op);
    }
    let name = if op & 0x80 == 0 { "mvs" } else { "mvz" };
    let (suffix, bytes) = integer::size(op >> 6 & 1);
    s.check(op, ALL)?;
    s.need(FROM_B)?;
    Ok(Insn::sized(name, suffix)
        .with(s.operand(op, bytes, ALL, Kind::Read)?)
        .with(dn(op >> 9)))
}

/// Lines 8 and C: `or.l`, `and.l` and the word multiplications and divisions.
fn logic(s: &mut Stream<'_>, op: u16) -> Decoded {
    match op >> 6 & 7 {
        2 | 3 | 7 => integer::logic(s, op),
        6 => {
            s.check(op, STORED)?;
            integer::logic(s, op)
        }
        _ => Err(Fail::Undefined),
    }
}

/// Lines 9 and D: `sub.l`, `add.l`, `suba.l`, `adda.l`, `subx.l` and `addx.l`.
fn arithmetic(s: &mut Stream<'_>, op: u16) -> Decoded {
    match op >> 6 & 7 {
        2 | 7 => integer::arithmetic(s, op),
        6 => {
            s.check(op, STORED | DN)?;
            integer::arithmetic(s, op)
        }
        _ => Err(Fail::Undefined),
    }
}

/// Line B: `cmp`, `cmpa` and `eor.l`.
fn compare(s: &mut Stream<'_>, op: u16) -> Decoded {
    match op >> 6 & 7 {
        // The byte form also takes an address register.
        0 => {
            s.check(op, ALL)?;
            s.need(FROM_B)?;
            Ok(Insn::sized("cmp", ".b")
                .with(s.operand(op, 1, ALL, Kind::Read)?)
                .with(dn(op >> 9)))
        }
        1 | 3 => {
            s.check(op, ALL)?;
            s.need(FROM_B)?;
            integer::compare(s, op)
        }
        2 | 7 => integer::compare(s, op),
        6 => {
            s.check(op, DATA & ALTERABLE)?;
            integer::compare(s, op)
        }
        _ => Err(Fail::Undefined),
    }
}

/// Line E: `asl.l`, `asr.l`, `lsl.l` and `lsr.l` of a data register.
fn shift(op: u16) -> Decoded {
    if op & 0xc0 != 0x80 || op & 0x10 != 0 {
        return Err(Fail::Undefined);
    }
    Ok(integer::shift_register(op))
}

const ACCUMULATORS: [&str; 4] = ["acc0", "acc1", "acc2", "acc3"];

/// The accumulator `number`. The MAC has one, without a number.
fn accumulator(s: &mut Stream<'_>, number: u16) -> Result<Operand, Fail> {
    if number & 3 != 0 {
        s.need(EMAC)?;
    }
    Ok(Operand::Register(if s.cpu & EMAC == 0 {
        "acc"
    } else {
        ACCUMULATORS[usize::from(number & 3)]
    }))
}

/// Line A: `mov3q` and the multiply-accumulate unit.
fn accumulate(s: &mut Stream<'_>, op: u16) -> Decoded {
    if op & 0x100 == 0 {
        return multiply_accumulate(s, op);
    }
    let number = op >> 9 & 7;
    let long = Insn::sized("move", ".l");
    match op >> 6 & 3 {
        1 => {
            let allowed = ALTERABLE;
            s.check(op, allowed)?;
            s.need(FROM_B)?;
            let value = if number == 0 { -1 } else { i32::from(number) };
            Ok(Insn::sized("mov3q", ".l")
                .with(Operand::Count(value))
                .with(s.operand(op, 4, allowed, Kind::Write)?))
        }
        0 if number < 4 && op & 0x3c == 0x10 => {
            s.need(EMAC)?;
            let from = accumulator(s, op)?;
            Ok(long.with(from).with(accumulator(s, number)?))
        }
        0 => {
            let allowed = DN | AN | IMMEDIATE;
            s.check(op, allowed)?;
            let target = unit_register(s, number)?;
            Ok(long
                .with(s.operand(op, 4, allowed, Kind::Read)?)
                .with(target))
        }
        2 if op & 0x30 == 0 => {
            let source = unit_register(s, number)?;
            Ok(long.with(source).with(Operand::Register(register(op))))
        }
        3 if op == 0xa9c0 => Ok(long
            .with(Operand::Register("macsr"))
            .with(Operand::Register("ccr"))),
        3 if number < 4 && op & 0x30 == 0 => {
            s.need(EMAC)?;
            Ok(Insn::sized("movclr", ".l")
                .with(accumulator(s, number)?)
                .with(Operand::Register(register(op))))
        }
        _ => Err(Fail::Undefined),
    }
}

/// The register `number` of the unit: the accumulators, the status register,
/// the mask and the extension words of the accumulators.
fn unit_register(s: &mut Stream<'_>, number: u16) -> Result<Operand, Fail> {
    Ok(Operand::Register(match number {
        0..=3 => return accumulator(s, number),
        4 => "macsr",
        6 => "mask",
        5 => {
            s.need(EMAC)?;
            "accext01"
        }
        _ => {
            s.need(EMAC)?;
            "accext23"
        }
    }))
}

/// `mac` and `msac` with and without a load, and the instructions of EMAC_B
/// with a second accumulator.
fn multiply_accumulate(s: &mut Stream<'_>, op: u16) -> Decoded {
    let load = op & 0x30 != 0;
    if load {
        s.check(op, SHORT_MEMORY)?;
    }
    let extension = s.word()?;
    let long = extension & 0x800 != 0;
    let shift = match extension >> 9 & 3 {
        0 => "",
        1 => "<<1",
        3 => ">>1",
        _ => return Err(Fail::Undefined),
    };
    let half = |upper: bool| match (long, upper) {
        (true, _) => "",
        (false, true) => ".u",
        (false, false) => ".l",
    };
    // The register that bit 6 and bits 11 to 9 name: the second factor, or
    // the one that a load fills.
    let named = register((op >> 3 & 8) | (op >> 9 & 7));
    let (first, second) = if load {
        (register(extension), register(extension >> 12))
    } else {
        (register(op), named)
    };
    // The low bit of the accumulator is inverted in an instruction that loads.
    let number = (extension >> 3 & 2) | ((op >> 7 & 1) ^ u16::from(load));
    let subtract = extension & 0x100 != 0;
    let (name, other) = match (load, extension & 3) {
        (false, 1) => (["maaac", "msaac"][usize::from(subtract)], true),
        (false, 3) => (["masac", "mssac"][usize::from(subtract)], true),
        (false, 2) => return Err(Fail::Undefined),
        _ => (["mac", "msac"][usize::from(subtract)], false),
    };
    if other {
        s.need(EMAC)?;
    }
    let mut insn = Insn::sized(name, if long { ".l" } else { ".w" })
        .with(Operand::Half(first, half(extension & 0x40 != 0), ""))
        .with(Operand::Half(second, half(extension & 0x80 != 0), shift));
    if load {
        let source = s.operand(op, 4, SHORT_MEMORY, Kind::Read)?;
        insn = insn
            .with(match source {
                Operand::Ea(ea, _) if extension & 0x20 != 0 => Operand::Masked(ea),
                source => source,
            })
            .with(Operand::Register(named));
    }
    let target = accumulator(s, number)?;
    if s.cpu & EMAC != 0 {
        insn = insn.with(target);
    }
    if other {
        insn = insn.with(accumulator(s, extension >> 2)?);
    }
    Ok(insn)
}

/// Line F: the FPU, the caches and the debug module.
fn coprocessor(s: &mut Stream<'_>, op: u16) -> Decoded {
    match op >> 6 & 0x3f {
        // The interface of an external coprocessor, such as the cryptographic
        // unit of the MCF5235. The manual does not describe its instructions.
        0x30..=0x3f => Err(Fail::Unknown),
        0x08 => general(s, op),
        0x0a | 0x0b => float::branch(s, op),
        0x0c => state(s, op, "fsave", SHORT_CONTROL, Kind::Write),
        0x0d => state(
            s,
            op,
            "frestore",
            SHORT_CONTROL | PC_DISPLACEMENT,
            Kind::Read,
        ),
        cache @ 0x10..=0x13 if op & 0x38 == 0x28 => {
            let address = Operand::Ea(Ea::Indirect(op & 7), Kind::Read);
            let name = match cache {
                0x11 => "dc",
                0x12 => "ic",
                0x13 => "bc",
                _ => {
                    s.need(FROM_B)?;
                    return Ok(Insn::new("intouch").with(address));
                }
            };
            Ok(Insn::new("cpushl")
                .with(Operand::Register(name))
                .with(address))
        }
        0x2c..=0x2e => {
            let (suffix, bytes) = integer::size(op >> 6);
            Ok(Insn::sized("wddata", suffix).with(s.operand(op, bytes, STORED, Kind::Read)?))
        }
        0x2f => {
            s.check(op, SHORT_CONTROL)?;
            if s.word()? != 3 {
                return Err(Fail::Undefined);
            }
            Ok(Insn::sized("wdebug", ".l").with(s.operand(op, 4, SHORT_CONTROL, Kind::Read)?))
        }
        _ => Err(Fail::Undefined),
    }
}

/// `fsave` and `frestore`.
fn state(s: &mut Stream<'_>, op: u16, name: &'static str, allowed: u16, kind: Kind) -> Decoded {
    s.check(op, allowed)?;
    s.need(FPU)?;
    Ok(Insn::new(name).with(s.operand(op, 4, allowed, kind)?))
}

/// The FPU instructions with a command word. Registers hold 64 bits.
fn general(s: &mut Stream<'_>, op: u16) -> Decoded {
    s.need(FPU)?;
    let extension = s.word()?;
    let field = extension >> 10 & 7;
    let sources = SHORT_MEMORY | PC_DISPLACEMENT;
    match extension >> 13 {
        0 => {
            if op & 0x3f != 0 {
                return Err(Fail::Undefined);
            }
            let source = Operand::Register(float::fp(field));
            let name = operation(extension)?;
            Ok(float::finish(name, ".d", source, extension))
        }
        form @ (2 | 3) => {
            // The formats of 96 bits are those of the 68881 alone.
            if matches!(field, 2 | 3 | 7) {
                return Err(Fail::Undefined);
            }
            let register = if float::fits_register(field) { DN } else { 0 };
            let (suffix, bytes) = float::format(field);
            if form == 2 {
                let name = operation(extension)?;
                let source = s.operand(op, bytes, register | sources, Kind::Read)?;
                return Ok(float::finish(name, suffix, source, extension));
            }
            if extension & 0x7f != 0 {
                return Err(Fail::Undefined);
            }
            Ok(Insn::sized("fmove", suffix)
                .with(Operand::Register(float::fp(extension >> 7)))
                .with(s.operand(op, bytes, register | SHORT_MEMORY, Kind::Write)?))
        }
        form @ (4 | 5) => {
            // One control register: `fpcr`, `fpsr` or `fpiar`.
            if extension & 0x3ff != 0 || !matches!(field, 1 | 2 | 4) {
                return Err(Fail::Undefined);
            }
            let registers = if field == 1 { DN | AN } else { DN };
            let insn = Insn::sized("fmove", ".l");
            let control = Operand::Controls(field);
            Ok(if form == 4 {
                insn.with(s.operand(op, 4, registers | sources, Kind::Read)?)
                    .with(control)
            } else {
                insn.with(control)
                    .with(s.operand(op, 4, registers | SHORT_MEMORY, Kind::Write)?)
            })
        }
        form @ (6 | 7) => {
            if extension & 0x1f00 != 0x1000 {
                return Err(Fail::Undefined);
            }
            // Bit 7 is `fp0`.
            let [mask, _] = extension.to_le_bytes();
            let list = Operand::Floats(mask.reverse_bits());
            let insn = Insn::sized("fmovem", ".d");
            let load = SHORT_CONTROL | PC_DISPLACEMENT;
            Ok(if form == 6 {
                insn.with(s.operand(op, 8, load, Kind::Read)?).with(list)
            } else {
                insn.with(list)
                    .with(s.operand(op, 8, SHORT_CONTROL, Kind::Write)?)
            })
        }
        _ => Err(Fail::Undefined),
    }
}

/// The mnemonic of the operation in the low seven bits.
fn operation(extension: u16) -> Result<&'static str, Fail> {
    Ok(match extension & 0x7f {
        0x00 => "fmove",
        0x01 => "fint",
        0x03 => "fintrz",
        0x04 => "fsqrt",
        0x18 => "fabs",
        0x1a => "fneg",
        0x20 => "fdiv",
        0x22 => "fadd",
        0x23 => "fmul",
        0x28 => "fsub",
        0x38 => "fcmp",
        0x3a => "ftst",
        opmode => float::rounded(opmode).ok_or(Fail::Undefined)?,
    })
}
