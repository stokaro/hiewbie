//! A64 system instructions, register transfers, PSTATE writes, hints, and barriers.

use super::a64_extensions::scalar;

mod sys_alias;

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
            sys_alias::decode(word).map(Ok)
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
        (0, 3, _) => ("uao", Some(crm)),
        (0, 4, _) => ("pan", Some(crm)),
        (0, 5, _) => ("spsel", Some(crm)),
        (1, 0, 0..=1) => ("allint", Some(crm & 1)),
        (1, 0, 2..=3) => ("pm", Some(crm & 1)),
        (3, 1, _) => ("ssbs", Some(crm)),
        (3, 2, _) => ("dit", Some(crm)),
        (3, 3, 2) => ("smstop sm", None),
        (3, 3, 3) => ("smstart sm", None),
        (3, 3, 4) => ("smstop za", None),
        (3, 3, 5) => ("smstart za", None),
        (3, 3, 6) => ("smstop", None),
        (3, 3, 7) => ("smstart", None),
        (3, 4, _) => ("tco", Some(crm)),
        (3, 6, _) => ("daifset", Some(crm)),
        (3, 7, _) => ("daifclr", Some(crm)),
        _ => return Err("reserved AArch64 PSTATE immediate selector"),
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
    match immediate {
        0x00 => "nop",
        0x01 => "yield",
        0x02 => "wfe",
        0x03 => "wfi",
        0x04 => "sev",
        0x05 => "sevl",
        0x06 => "dgh",
        0x07 => "xpaclri",
        0x08 => "pacia1716",
        0x0a => "pacib1716",
        0x0c => "autia1716",
        0x0e => "autib1716",
        0x10 => "esb",
        0x11 => "psb csync",
        0x12 => "tsb csync",
        0x13 => "gcsb dsync",
        0x14 => "csdb",
        0x16 => "clrbhb",
        0x18 => "paciaz",
        0x19 => "paciasp",
        0x1a => "pacibz",
        0x1b => "pacibsp",
        0x1c => "autiaz",
        0x1d => "autiasp",
        0x1e => "autibz",
        0x1f => "autibsp",
        0x20 => "bti",
        0x22 => "bti c",
        0x24 => "bti j",
        0x26 => "bti jc",
        0x27 => "pacm",
        0x28 => "chkfeat x16",
        0x30 => "stshh keep",
        0x31 => "stshh strm",
        0x32 => "shuh",
        0x33 => "shuh ph",
        0x34 => "stcph",
        _ => return format!("hint #{immediate:#x}"),
    }
    .to_owned()
}

fn system_register_transfer(word: u32) -> String {
    let read = word & (1 << 21) != 0;
    let register = (word >> 5) & 0xffff;
    // Rt uses all five bits, including the zero-register spelling for 31.
    let operand = scalar('x', word & 31);
    let system = match register {
        0xc000 if read => "midr_el1",
        0xc080 => "sctlr_el1",
        0xc100 => "ttbr0_el1",
        0xc101 => "ttbr1_el1",
        0xc102 => "tcr_el1",
        0xc200 => "spsr_el1",
        0xc201 => "elr_el1",
        0xc208 => "sp_el0",
        0xc210 => "spsel",
        0xc212 if read => "currentel",
        0xc290 => "esr_el1",
        0xc300 => "far_el1",
        0xc600 => "vbar_el1",
        0xd801 if read => "ctr_el0",
        0xd807 if read => "dczid_el0",
        0xda10 => "nzcv",
        0xda11 => "daif",
        0xda20 => "fpcr",
        0xda21 => "fpsr",
        0xde82 => "tpidr_el0",
        0xde83 => "tpidrro_el0",
        0xdf00 => "cntfrq_el0",
        0xdf01 if read => "cntpct_el0",
        0xdf02 if read => "cntvct_el0",
        _ => "",
    };
    let generic;
    let system = if system.is_empty() {
        generic = generic_system_register(register);
        &generic
    } else {
        system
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
    let system = match register {
        0xc100 => "ttbr0_el1",
        0xc101 => "ttbr1_el1",
        0xc3a0 => "par_el1",
        0xc683 => "rcwsmask_el1",
        0xc686 => "rcwmask_el1",
        0xe100 => "ttbr0_el2",
        0xe101 => "ttbr1_el2",
        0xe108 => "vttbr_el2",
        0xe900 => "ttbr0_el12",
        0xe901 => "ttbr1_el12",
        _ => {
            generic = generic_system_register(register);
            &generic
        }
    };
    let second = scalar('x', first + 1);
    let first = scalar('x', first);
    if word & (1 << 21) != 0 {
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
    if matches!(crn, 8 | 9)
        && let Some(operation) = tlbip_operation(op1, crm, op2)
    {
        let suffix = if crn == 9 { "nxs" } else { "" };
        return Ok(format!("tlbip {operation}{suffix}, {first}, {second}"));
    }
    let text = if rt == 31 {
        format!("sysp #{op1}, c{crn}, c{crm}, #{op2}")
    } else {
        format!("sysp #{op1}, c{crn}, c{crm}, #{op2}, {first}, {second}")
    };
    Ok(text)
}

fn tlbip_operation(op1: u32, crm: u32, op2: u32) -> Option<&'static str> {
    // Arm DDI0602 2025-03 TLBIP system pair instruction group. The same
    // operation selectors use CRn=8 for ordinary aliases and CRn=9 for nXS.
    Some(match (op1, crm, op2) {
        (0, 1, 1) => "vae1os",
        (0, 1, 3) => "vaae1os",
        (0, 1, 5) => "vale1os",
        (0, 1, 7) => "vaale1os",
        (0, 2, 1) => "rvae1is",
        (0, 2, 3) => "rvaae1is",
        (0, 2, 5) => "rvale1is",
        (0, 2, 7) => "rvaale1is",
        (0, 3, 1) => "vae1is",
        (0, 3, 3) => "vaae1is",
        (0, 3, 5) => "vale1is",
        (0, 3, 7) => "vaale1is",
        (0, 5, 1) => "rvae1os",
        (0, 5, 3) => "rvaae1os",
        (0, 5, 5) => "rvale1os",
        (0, 5, 7) => "rvaale1os",
        (0, 6, 1) => "rvae1",
        (0, 6, 3) => "rvaae1",
        (0, 6, 5) => "rvale1",
        (0, 6, 7) => "rvaale1",
        (0, 7, 1) => "vae1",
        (0, 7, 3) => "vaae1",
        (0, 7, 5) => "vale1",
        (0, 7, 7) => "vaale1",

        (4, 0, 1) => "ipas2e1is",
        (4, 0, 2) => "ripas2e1is",
        (4, 0, 5) => "ipas2le1is",
        (4, 0, 6) => "ripas2le1is",
        (4, 1, 1) => "vae2os",
        (4, 1, 5) => "vale2os",
        (4, 2, 1) => "rvae2is",
        (4, 2, 5) => "rvale2is",
        (4, 3, 1) => "vae2is",
        (4, 3, 5) => "vale2is",
        (4, 4, 0) => "ipas2e1os",
        (4, 4, 1) => "ipas2e1",
        (4, 4, 2) => "ripas2e1",
        (4, 4, 3) => "ripas2e1os",
        (4, 4, 4) => "ipas2le1os",
        (4, 4, 5) => "ipas2le1",
        (4, 4, 6) => "ripas2le1",
        (4, 4, 7) => "ripas2le1os",
        (4, 5, 1) => "rvae2os",
        (4, 5, 5) => "rvale2os",
        (4, 6, 1) => "rvae2",
        (4, 6, 5) => "rvale2",
        (4, 7, 1) => "vae2",
        (4, 7, 5) => "vale2",

        (6, 1, 1) => "vae3os",
        (6, 1, 5) => "vale3os",
        (6, 2, 1) => "rvae3is",
        (6, 2, 5) => "rvale3is",
        (6, 3, 1) => "vae3is",
        (6, 3, 5) => "vale3is",
        (6, 5, 1) => "rvae3os",
        (6, 5, 5) => "rvale3os",
        (6, 6, 1) => "rvae3",
        (6, 6, 5) => "rvale3",
        (6, 7, 1) => "vae3",
        (6, 7, 5) => "vale3",
        _ => return None,
    })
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
