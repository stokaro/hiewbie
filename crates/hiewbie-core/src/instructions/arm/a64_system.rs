//! A64 system instructions, register transfers, PSTATE writes, hints, and barriers.

use super::a64_extensions::scalar;

use crate::aarch64_system::{HINTS, PSTATE_FIELDS, decode_alias, register_name};

pub(super) fn decode(word: u32, render: bool) -> Option<Result<String, &'static str>> {
    if word & 0xffd0_0000 == 0xd510_0000 {
        return Some(Ok(if render {
            system_register_transfer(word)
        } else {
            String::new()
        }));
    }
    if word & 0xffd0_0000 == 0xd550_0000 {
        return Some(system_register_pair(word, render));
    }
    if word & 0xfff8_0000 == 0xd508_0000 {
        return if render {
            single_system_alias(word).map(Ok)
        } else {
            Some(Ok(String::new()))
        };
    }
    if word & 0xfff8_0000 == 0xd548_0000 {
        return Some(system_instruction_pair(word, render));
    }
    if word & 0xfff8_f01f == 0xd500_401f {
        return Some(pstate(word, render));
    }
    if word & 0xffff_f01f == 0xd503_201f {
        let immediate = (word >> 5) & 127;
        return Some(Ok(if render {
            system_hint(immediate)
        } else {
            String::new()
        }));
    }
    if word & 0xffe0_001f == 0xd460_0000 {
        return Some(Ok(if render {
            format!("tcancel #{:#x}", (word >> 5) & 0xffff)
        } else {
            String::new()
        }));
    }
    if word & 0xffff_ffc0 == 0xd503_1000 {
        return Some(Ok(if render {
            let mnemonic = if word & 32 == 0 { "wfet" } else { "wfit" };
            format!("{mnemonic} {}", scalar('x', word & 31))
        } else {
            String::new()
        }));
    }
    let fixed = match word {
        0xd503_323f => Some("dsb oshnxs"),
        0xd503_363f => Some("dsb nshnxs"),
        0xd503_3a3f => Some("dsb ishnxs"),
        0xd503_3e3f => Some("dsb synxs"),
        _ => None,
    };
    if let Some(text) = fixed {
        return Some(Ok(if render {
            text.to_owned()
        } else {
            String::new()
        }));
    }
    if word & 0xffe0_4c18 == 0xf8a0_4818 {
        return Some(Ok(if render {
            range_prefetch(word)
        } else {
            String::new()
        }));
    }
    None
}

fn pstate(word: u32, render: bool) -> Result<String, &'static str> {
    let op1 = (word >> 16) & 7;
    let op2 = (word >> 5) & 7;
    let crm = (word >> 8) & 15;
    let (name, value) = match (op1, op2, crm) {
        // Flag manipulation ignores CRm. For ALLINT, PM, and the SME aliases,
        // the upper CRm bits select a field and bit zero supplies its value.
        (0, 0, _) => ("cfinv", None),
        (0, 1, _) => ("xaflag", None),
        (0, 2, _) => ("axflag", None),
        (1, 0, 0..=1) => ("allint", Some(crm & 1)),
        (1, 0, 2..=3) => ("pm", Some(crm & 1)),
        (3, 3, 2) => ("smstop sm", None),
        (3, 3, 3) => ("smstart sm", None),
        (3, 3, 4) => ("smstop za", None),
        (3, 3, 5) => ("smstart za", None),
        (3, 3, 6) => ("smstop", None),
        (3, 3, 7) => ("smstart", None),
        _ => {
            let field = (op1 << 3) | op2;
            let name = PSTATE_FIELDS
                .iter()
                .find_map(|&(bits, name)| (bits == field).then_some(name))
                .ok_or("reserved AArch64 PSTATE immediate selector")?;
            (name, Some(crm))
        }
    };
    Ok(if render {
        match value {
            Some(value) => format!("msr {name}, #{value}"),
            None => name.to_owned(),
        }
    } else {
        String::new()
    })
}

fn system_hint(immediate: u32) -> String {
    HINTS
        .binary_search_by_key(&immediate, |entry| entry.0)
        .map_or_else(
            |_| format!("hint #{immediate:#x}"),
            |index| HINTS[index].1.to_owned(),
        )
}

fn single_system_alias(word: u32) -> Option<String> {
    let alias = decode_alias(word & 0x0007_ffe0, false)?;
    let rt = word & 31;
    if !alias.takes_register && rt != 31 {
        // Keep the numeric SYS spelling for non-default bits in a registerless alias.
        return None;
    }
    let mnemonic = alias.mnemonic;
    let suffix = alias.suffix;
    Some(match (alias.operation, alias.takes_register) {
        ("", false) => mnemonic.to_owned(),
        ("", true) => format!("{mnemonic} {}", scalar('x', rt)),
        (operation, false) => format!("{mnemonic} {operation}{suffix}"),
        (operation, true) => format!("{mnemonic} {operation}{suffix}, {}", scalar('x', rt)),
    })
}

fn system_register_transfer(word: u32) -> String {
    let read = word & (1 << 21) != 0;
    let register = (word >> 5) & 0xffff;
    // Rt uses all five bits, including the zero-register spelling for 31.
    let operand = scalar('x', word & 31);
    let generic;
    let system = match register_name(register, false, read) {
        Some(name) => name,
        None => {
            generic = generic_system_register(register);
            &generic
        }
    };
    if read {
        format!("mrs {operand}, {system}")
    } else {
        format!("msr {system}, {operand}")
    }
}

fn system_register_pair(word: u32, render: bool) -> Result<String, &'static str> {
    let first = word & 31;
    if first & 1 != 0 {
        return Err("AArch64 128-bit system transfer requires an even first register");
    }
    if !render {
        return Ok(String::new());
    }
    let register = (word >> 5) & 0xffff;
    let generic;
    let read = word & (1 << 21) != 0;
    let system = match register_name(register, true, read) {
        Some(name) => name,
        None => {
            generic = generic_system_register(register);
            &generic
        }
    };
    let second = scalar('x', first + 1);
    let first = scalar('x', first);
    if read {
        Ok(format!("mrrs {first}, {second}, {system}"))
    } else {
        Ok(format!("msrr {system}, {first}, {second}"))
    }
}

fn system_instruction_pair(word: u32, render: bool) -> Result<String, &'static str> {
    let rt = word & 31;
    if rt & 1 != 0 && rt != 31 {
        return Err("AArch64 paired system instruction requires an even first register or xzr");
    }
    if !render {
        return Ok(String::new());
    }

    let op1 = (word >> 16) & 7;
    let crn = (word >> 12) & 15;
    let crm = (word >> 8) & 15;
    let op2 = (word >> 5) & 7;
    let first = scalar('x', rt);
    let second = scalar('x', (rt + 1).min(31));
    if let Some(alias) = decode_alias(word & 0x0007_ffe0, true) {
        let operation = alias.operation;
        let suffix = alias.suffix;
        return Ok(format!("tlbip {operation}{suffix}, {first}, {second}"));
    }
    let text = if rt == 31 {
        format!("sysp #{op1}, c{crn}, c{crm}, #{op2}")
    } else {
        format!("sysp #{op1}, c{crn}, c{crm}, #{op2}, {first}, {second}")
    };
    Ok(text)
}

fn generic_system_register(register: u32) -> String {
    let op0 = register >> 14;
    let op1 = (register >> 11) & 7;
    let crn = (register >> 7) & 15;
    let crm = (register >> 3) & 15;
    let op2 = register & 7;
    format!("s{op0}_{op1}_c{crn}_c{crm}_{op2}")
}

fn range_prefetch(word: u32) -> String {
    // The operation is split across S, option[1:0], and Rt[2:0].
    let operation = ((word >> 10) & 32) | ((word >> 9) & 24) | (word & 7);
    let hint = match operation {
        0 => "pldkeep",
        1 => "pstkeep",
        4 => "pldstrm",
        5 => "pststrm",
        _ => "",
    };
    let numeric;
    let hint = if hint.is_empty() {
        numeric = format!("#{operation}");
        &numeric
    } else {
        hint
    };
    let range = scalar('x', (word >> 16) & 31);
    let base = match (word >> 5) & 31 {
        31 => "sp".to_owned(),
        register => scalar('x', register),
    };
    format!("rprfm {hint}, {range}, [{base}]")
}
