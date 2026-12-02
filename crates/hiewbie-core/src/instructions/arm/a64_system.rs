//! A64 system-register transfers, PSTATE writes, hints, and barriers.

use super::a64_extensions::scalar;

pub(super) fn decode(word: u32, render: bool) -> Option<String> {
    if word & 0xffd0_0000 == 0xd510_0000 {
        return Some(if render {
            system_register_transfer(word)
        } else {
            String::new()
        });
    }
    if word & 0xffff_f01f == 0xd503_201f {
        let immediate = (word >> 5) & 127;
        return Some(if render {
            system_hint(immediate)
        } else {
            String::new()
        });
    }
    if word & 0xffff_ffc0 == 0xd503_1000 {
        return Some(if render {
            let mnemonic = if word & 32 == 0 { "wfet" } else { "wfit" };
            format!("{mnemonic} {}", scalar('x', word & 31))
        } else {
            String::new()
        });
    }
    let fixed = match word {
        0xd500_401f => Some("cfinv"),
        0xd500_403f => Some("xaflag"),
        0xd500_405f => Some("axflag"),
        0xd503_323f => Some("dsb oshnxs"),
        0xd503_363f => Some("dsb nshnxs"),
        0xd503_3a3f => Some("dsb ishnxs"),
        0xd503_3e3f => Some("dsb synxs"),
        _ => None,
    };
    if let Some(text) = fixed {
        return Some(if render {
            text.to_owned()
        } else {
            String::new()
        });
    }
    let field = match word & 0xffff_f0ff {
        0xd500_407f => Some("uao"),
        0xd500_409f => Some("pan"),
        0xd500_40bf => Some("spsel"),
        0xd503_403f => Some("ssbs"),
        0xd503_405f => Some("dit"),
        0xd503_409f => Some("tco"),
        0xd503_40df => Some("daifset"),
        0xd503_40ff => Some("daifclr"),
        _ => None,
    };
    if let Some(field) = field {
        let immediate = (word >> 8) & 15;
        return Some(if render {
            format!("msr {field}, #{immediate}")
        } else {
            String::new()
        });
    }
    if word & 0xffe0_4c18 == 0xf8a0_4818 {
        return Some(if render {
            range_prefetch(word)
        } else {
            String::new()
        });
    }
    None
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
        let op0 = register >> 14;
        let op1 = (register >> 11) & 7;
        let crn = (register >> 7) & 15;
        let crm = (register >> 3) & 15;
        let op2 = register & 7;
        generic = format!("s{op0}_{op1}_c{crn}_c{crm}_{op2}");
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
