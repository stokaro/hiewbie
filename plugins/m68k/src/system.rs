//! The other coprocessor numbers of line F: the 68851 PMMU and the MMU of the
//! 68030 (0), the cache and MMU instructions of the 68040 (2), `move16` (3)
//! and `lpstop` and the table instructions of CPU32 (4).

use hiewbie_decoder_guest::Kind;

use super::ea::{
    ALL, ALTERABLE, AN, CONTROL, DATA, DN, Ea, MEMORY, POST, PRE, address_register, category,
    data_register,
};
use super::text::{Insn, Operand};
use super::{CPU32, Decoded, Fail, M68020, M68030, M68040, Stream};

const CONDITIONS: [&str; 16] = [
    "bs", "bc", "ls", "lc", "ss", "sc", "as", "ac", "ws", "wc", "is", "ic", "gs", "gc", "cs", "cc",
];
const BREAKPOINT_DATA: [&str; 8] = [
    "bad0", "bad1", "bad2", "bad3", "bad4", "bad5", "bad6", "bad7",
];
const BREAKPOINT_CONTROL: [&str; 8] = [
    "bac0", "bac1", "bac2", "bac3", "bac4", "bac5", "bac6", "bac7",
];

/// The 68020 profile has the 68851 and the 68030 has its own MMU.
const BOTH: u16 = M68020 | M68030;

/// The addresses that the MMU instructions translate.
const TRANSLATED: u16 = CONTROL & ALTERABLE;

/// The predicate `number` of the 68851, of which only the first 16 exist.
fn condition(number: u16) -> Result<&'static str, Fail> {
    CONDITIONS
        .get(usize::from(number))
        .copied()
        .ok_or(Fail::Undefined)
}

/// Coprocessor 0.
pub(super) fn paged(s: &mut Stream<'_>, op: u16) -> Decoded {
    match op >> 6 & 7 {
        0 => general(s, op),
        1 => conditional(s, op),
        2 | 3 => branch(s, op),
        4 => state(s, op, "psave", TRANSLATED | PRE, Kind::Write),
        5 => state(s, op, "prestore", CONTROL | POST, Kind::Read),
        _ => Err(Fail::Undefined),
    }
}

/// The instructions whose second word selects them.
fn general(s: &mut Stream<'_>, op: u16) -> Decoded {
    let extension = s.word()?;
    match extension >> 13 {
        0 | 2 | 3 => transfer(s, op, extension),
        1 => match extension >> 10 & 7 {
            0 => load(s, op, extension),
            1 if extension == 0x2400 && op & 0x3f == 0 => {
                s.need(BOTH)?;
                Ok(Insn::new("pflusha"))
            }
            2 if extension == 0x2800 => valid(s, op, "val"),
            3 if extension & 0x3f8 == 0 => valid(s, op, address_register(extension)),
            4.. => flush(s, op, extension),
            _ => Err(Fail::Undefined),
        },
        4 => test(s, op, extension),
        5 if extension == 0xa000 => {
            s.check(op, MEMORY)?;
            s.need(M68020)?;
            Ok(Insn::new("pflushr").with(s.operand(op, 8, MEMORY, Kind::Read)?))
        }
        _ => Err(Fail::Undefined),
    }
}

/// The function code of `pflush`, `pload` and `ptest`, and the processors that
/// have it.
fn function_code(bits: u16) -> Result<(Operand, u16), Fail> {
    Ok(match bits & 31 {
        0 => (Operand::Register("sfc"), BOTH),
        1 => (Operand::Register("dfc"), BOTH),
        8..=15 => (Operand::Register(data_register(bits)), BOTH),
        // The 68030 has three bits and the 68851 four.
        16..=23 => (Operand::Count((bits & 15).into()), BOTH),
        24..=31 => (Operand::Count((bits & 15).into()), M68020),
        _ => return Err(Fail::Undefined),
    })
}

fn load(s: &mut Stream<'_>, op: u16, extension: u16) -> Decoded {
    if extension & 0x1e0 != 0 {
        return Err(Fail::Undefined);
    }
    let (code, processors) = function_code(extension)?;
    s.check(op, TRANSLATED)?;
    s.need(processors)?;
    let name = if extension & 0x200 == 0 {
        "ploadw"
    } else {
        "ploadr"
    };
    Ok(Insn::new(name)
        .with(code)
        .with(s.operand(op, 4, TRANSLATED, Kind::Read)?))
}

/// `pflush` and `pflushs`.
fn flush(s: &mut Stream<'_>, op: u16, extension: u16) -> Decoded {
    let shared = extension & 0x400 != 0;
    let address = extension & 0x800 != 0;
    if extension & 0x200 != 0 {
        return Err(Fail::Undefined);
    }
    let (code, mut processors) = function_code(extension)?;
    // The mask of the 68030 has three bits.
    let mask = extension >> 5 & 15;
    if shared || mask > 7 {
        processors &= M68020;
    }
    if address {
        s.check(op, TRANSLATED)?;
    } else if op & 0x3f != 0 {
        return Err(Fail::Undefined);
    }
    s.need(processors)?;
    let insn = Insn::new(if shared { "pflushs" } else { "pflush" })
        .with(code)
        .with(Operand::Count(mask.into()));
    Ok(if address {
        insn.with(s.operand(op, 4, TRANSLATED, Kind::Read)?)
    } else {
        insn
    })
}

fn valid(s: &mut Stream<'_>, op: u16, register: &'static str) -> Decoded {
    s.check(op, TRANSLATED)?;
    s.need(M68020)?;
    Ok(Insn::new("pvalid")
        .with(Operand::Register(register))
        .with(s.operand(op, 4, TRANSLATED, Kind::Read)?))
}

/// `ptestr` and `ptestw`.
fn test(s: &mut Stream<'_>, op: u16, extension: u16) -> Decoded {
    let level = extension >> 10 & 7;
    let result = extension & 0x100 != 0;
    let number = extension >> 5 & 7;
    // A register takes the last descriptor, which level 0 does not reach.
    if (!result && number != 0) || (result && level == 0) {
        return Err(Fail::Undefined);
    }
    let (code, processors) = function_code(extension)?;
    s.check(op, TRANSLATED)?;
    s.need(processors)?;
    let name = if extension & 0x200 == 0 {
        "ptestw"
    } else {
        "ptestr"
    };
    let insn = Insn::new(name)
        .with(code)
        .with(s.operand(op, 4, TRANSLATED, Kind::Read)?)
        .with(Operand::Count(level.into()));
    Ok(if result {
        insn.with(Operand::Register(address_register(number)))
    } else {
        insn
    })
}

/// `pmove` and `pmovefd`.
fn transfer(s: &mut Stream<'_>, op: u16, extension: u16) -> Decoded {
    let number = usize::from(extension >> 10 & 7);
    let from_mmu = extension & 0x200 != 0;
    let mut flush_disable = false;
    // The register, its size and the processors that have it.
    let (register, suffix, bytes, mut processors) = match extension >> 13 {
        // The transparent translation registers of the 68030.
        0 if extension & 0xff == 0 && matches!(number, 2 | 3) => {
            flush_disable = extension & 0x100 != 0;
            let register = if number == 2 { "tt0" } else { "tt1" };
            (register, ".l", 4, M68030)
        }
        2 if extension & 0xff == 0 => {
            flush_disable = extension & 0x100 != 0;
            match number {
                0 => ("tc", ".l", 4, BOTH),
                1 => ("drp", ".d", 8, M68020),
                2 => ("srp", ".d", 8, BOTH),
                3 => ("crp", ".d", 8, BOTH),
                4 => ("cal", ".b", 1, M68020),
                5 => ("val", ".b", 1, M68020),
                6 => ("scc", ".b", 1, M68020),
                _ => ("ac", ".w", 2, M68020),
            }
        }
        3 => match number {
            0 if extension & 0x1ff == 0 => {
                // The status register has another name on the 68030.
                let register = if s.cpu == M68030 { "mmusr" } else { "psr" };
                (register, ".w", 2, BOTH)
            }
            // `pcsr` can only be read.
            1 if extension & 0x1ff == 0 && from_mmu => ("pcsr", ".w", 2, M68020),
            4 | 5 if extension & 0x1e3 == 0 => {
                let names = if number == 4 {
                    &BREAKPOINT_DATA
                } else {
                    &BREAKPOINT_CONTROL
                };
                let register = names[usize::from(extension >> 2 & 7)];
                (register, ".w", 2, M68020)
            }
            _ => return Err(Fail::Undefined),
        },
        _ => return Err(Fail::Undefined),
    };
    if flush_disable {
        if from_mmu {
            return Err(Fail::Undefined);
        }
        processors &= M68030;
    }
    // The 68851 takes most modes, the 68030 only control alterable ones.
    let mut allowed = if from_mmu { ALTERABLE } else { ALL };
    if bytes == 8 {
        allowed &= !(DN | AN);
    }
    if bytes == 1 {
        allowed &= !AN;
    }
    s.check(op, allowed)?;
    if category(op) & TRANSLATED == 0 {
        processors &= M68020;
    }
    s.need(processors)?;
    let name = if flush_disable { "pmovefd" } else { "pmove" };
    let insn = Insn::sized(name, suffix);
    let register = Operand::Register(register);
    Ok(if from_mmu {
        insn.with(register)
            .with(s.operand(op, bytes, allowed, Kind::Write)?)
    } else {
        insn.with(s.operand(op, bytes, allowed, Kind::Read)?)
            .with(register)
    })
}

/// `pscc`, `pdbcc` and `ptrapcc` of the 68851.
fn conditional(s: &mut Stream<'_>, op: u16) -> Decoded {
    let field = op & 0x3f;
    let trap = matches!(field, 0x3a..=0x3c);
    let count = category(field) == AN;
    let allowed = DATA & ALTERABLE;
    if !trap && !count {
        s.check(field, allowed)?;
    }
    s.need(M68020)?;
    let condition = condition(s.word()?)?;
    Ok(if count {
        let base = s.here();
        let target = base.wrapping_add(s.word()? as i16 as u32);
        Insn::parts(["pdb", condition, ""])
            .with(Operand::Register(data_register(op)))
            .with(Operand::Branch(Kind::Branch, target))
    } else if field == 0x3a {
        Insn::parts(["ptrap", condition, ".w"]).with(Operand::Immediate(s.word()?.into()))
    } else if field == 0x3b {
        Insn::parts(["ptrap", condition, ".l"]).with(Operand::Immediate(s.long()?.into()))
    } else if field == 0x3c {
        Insn::parts(["ptrap", condition, ""])
    } else {
        Insn::parts(["ps", condition, ""]).with(s.operand(field, 1, allowed, Kind::Write)?)
    })
}

/// `pbcc` of the 68851.
fn branch(s: &mut Stream<'_>, op: u16) -> Decoded {
    let condition = condition(op & 0x3f)?;
    s.need(M68020)?;
    let base = s.here();
    let (suffix, displacement) = if op & 0x40 == 0 {
        (".w", s.word()? as i16 as u32)
    } else {
        (".l", s.long()?)
    };
    Ok(Insn::parts(["pb", condition, suffix]).with(Operand::Branch(
        Kind::Branch,
        base.wrapping_add(displacement),
    )))
}

/// `psave` and `prestore`.
fn state(s: &mut Stream<'_>, op: u16, name: &'static str, allowed: u16, kind: Kind) -> Decoded {
    s.check(op, allowed)?;
    s.need(M68020)?;
    Ok(Insn::new(name).with(s.operand(op, 4, allowed, kind)?))
}

/// `(an)` of the 68040 instructions.
fn indirect(op: u16) -> Operand {
    Operand::Ea(Ea::Indirect(op & 7), Kind::Read)
}

/// Coprocessor 2: `cinv`, `cpush`, `pflush` and `ptest` of the 68040.
pub(super) fn cache(s: &mut Stream<'_>, op: u16) -> Decoded {
    const INVALIDATE: [&str; 4] = ["", "cinvl", "cinvp", "cinva"];
    const PUSH: [&str; 4] = ["", "cpushl", "cpushp", "cpusha"];
    const CACHES: [&str; 4] = ["nc", "dc", "ic", "bc"];
    let insn = if op & 0x100 == 0 {
        let scope = usize::from(op >> 3 & 3);
        if scope == 0 {
            return Err(Fail::Undefined);
        }
        let names = if op & 0x20 == 0 { &INVALIDATE } else { &PUSH };
        let insn =
            Insn::new(names[scope]).with(Operand::Register(CACHES[usize::from(op >> 6 & 3)]));
        // All lines need no address.
        if scope == 3 {
            insn
        } else {
            insn.with(indirect(op))
        }
    } else {
        match op & 0xf8 {
            0x00 => Insn::new("pflushn").with(indirect(op)),
            0x08 => Insn::new("pflush").with(indirect(op)),
            0x10 => Insn::new("pflushan"),
            0x18 => Insn::new("pflusha"),
            0x48 => Insn::new("ptestw").with(indirect(op)),
            0x68 => Insn::new("ptestr").with(indirect(op)),
            _ => return Err(Fail::Undefined),
        }
    };
    s.need(M68040)?;
    Ok(insn)
}

/// Coprocessor 3.
pub(super) fn move16(s: &mut Stream<'_>, op: u16) -> Decoded {
    let number = op & 7;
    let memory = |ea, kind| Operand::Ea(ea, kind);
    let insn = Insn::new("move16");
    match op & 0x1f8 {
        form @ (0x00 | 0x08 | 0x10 | 0x18) => {
            s.need(M68040)?;
            let absolute = Ea::Absolute(s.long()?);
            // Bit 4 keeps the address register, bit 3 turns the direction.
            let other = if form & 0x10 == 0 {
                Ea::PostIncrement(number)
            } else {
                Ea::Indirect(number)
            };
            let (source, target) = if form & 0x08 == 0 {
                (other, absolute)
            } else {
                (absolute, other)
            };
            Ok(insn
                .with(memory(source, Kind::Read))
                .with(memory(target, Kind::Write)))
        }
        0x20 => {
            s.need(M68040)?;
            let extension = s.word()?;
            if extension & 0x8fff != 0x8000 {
                return Err(Fail::Undefined);
            }
            Ok(insn
                .with(memory(Ea::PostIncrement(number), Kind::Read))
                .with(memory(Ea::PostIncrement(extension >> 12 & 7), Kind::Write)))
        }
        _ => Err(Fail::Undefined),
    }
}

/// Coprocessor 4: `lpstop` and `tblu`, `tbls`, `tblun` and `tblsn` of CPU32.
pub(super) fn table(s: &mut Stream<'_>, op: u16) -> Decoded {
    if op & 0x1c0 != 0 {
        return Err(Fail::Undefined);
    }
    let extension = s.word()?;
    if op == 0xf800 && extension == 0x01c0 {
        s.need(CPU32)?;
        return Ok(Insn::new("lpstop").with(Operand::Immediate(s.word()?.into())));
    }
    if extension & 0x8200 != 0 || extension & 0xc0 == 0xc0 {
        return Err(Fail::Undefined);
    }
    let size = match extension >> 6 & 3 {
        0 => ".b",
        1 => ".w",
        _ => ".l",
    };
    // Bit 11 is for signed numbers, bit 10 for results that are not rounded.
    let name = match extension >> 10 & 3 {
        0 => "tblu",
        1 => "tblun",
        2 => "tbls",
        _ => "tblsn",
    };
    let insn = Insn::sized(name, size);
    let result = Operand::Register(data_register(extension >> 12));
    // Bit 8 says that the table is in memory.
    if extension & 0x100 == 0 {
        if category(op) != DN || extension & 0x38 != 0 {
            return Err(Fail::Undefined);
        }
        s.need(CPU32)?;
        Ok(insn
            .with(Operand::Pair(data_register(op), data_register(extension)))
            .with(result))
    } else {
        if extension & 0x3f != 0 {
            return Err(Fail::Undefined);
        }
        s.check(op, CONTROL)?;
        s.need(CPU32)?;
        Ok(insn
            .with(s.operand(op, 4, CONTROL, Kind::Read)?)
            .with(result))
    }
}
