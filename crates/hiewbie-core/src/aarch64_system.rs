//! Shared selector tables for A64 system instruction encoding and decoding.
//!
//! The SYS and SYSP aliases follow Arm DDI0602 2025-03. Selector keys omit
//! the fixed opcode and register fields, and are sorted for Decode lookup.

#[derive(Clone, Copy)]
pub(crate) struct Alias {
    pub(crate) selector: u32,
    pub(crate) mnemonic: &'static str,
    pub(crate) operation: &'static str,
    pub(crate) takes_register: bool,
    pub(crate) suffix: &'static str,
}

pub(crate) fn decode_alias(selector: u32, pair: bool) -> Option<Alias> {
    let crn = (selector >> 12) & 15;
    if crn == 7 && !pair {
        let index = CACHE_CONTROL
            .binary_search_by_key(&selector, |entry| entry.0)
            .ok()?;
        let (_, mnemonic, operation, takes_register) = CACHE_CONTROL[index];
        return Some(Alias {
            selector,
            mnemonic,
            operation,
            takes_register,
            suffix: "",
        });
    }
    if !matches!(crn, 8 | 9) {
        return None;
    }
    let base = selector & !(1 << 12);
    let aliased_pair = PAIRED_TLBI
        .binary_search_by_key(&base, |entry| entry.0)
        .ok()
        .map(|index| (PAIRED_TLBI[index].1, true));
    let (operation, takes_register) = match aliased_pair {
        Some(alias) => alias,
        None if !pair => {
            let index = EXTRA_TLBI
                .binary_search_by_key(&base, |entry| entry.0)
                .ok()?;
            let (_, operation, takes_register) = EXTRA_TLBI[index];
            (operation, takes_register)
        }
        None => return None,
    };
    tlbi_alias(base, operation, takes_register, crn == 9, pair)
}

pub(crate) fn encode_alias(mnemonic: &str, operation: &str) -> Option<Alias> {
    if !matches!(mnemonic, "tlbi" | "tlbip") {
        let &(selector, mnemonic, operation, takes_register) = CACHE_CONTROL
            .iter()
            .find(|&&(_, name, op, _)| name == mnemonic && op.eq_ignore_ascii_case(operation))?;
        return Some(Alias {
            selector,
            mnemonic,
            operation,
            takes_register,
            suffix: "",
        });
    }
    let operation = operation.to_ascii_lowercase();
    let (name, nxs) = operation
        .strip_suffix("nxs")
        .map_or((operation.as_str(), false), |name| (name, true));
    let pair = mnemonic == "tlbip";
    if let Some(&(base, operation)) = PAIRED_TLBI.iter().find(|&&(_, op)| op == name) {
        return tlbi_alias(base, operation, true, nxs, pair);
    }
    if pair {
        return None;
    }
    let &(base, operation, takes_register) = EXTRA_TLBI.iter().find(|&&(_, op, _)| op == name)?;
    tlbi_alias(base, operation, takes_register, nxs, false)
}

fn tlbi_alias(
    base: u32,
    operation: &'static str,
    takes_register: bool,
    nxs: bool,
    pair: bool,
) -> Option<Alias> {
    // The pinned physical-address invalidations have no nXS selector.
    if nxs && matches!(operation, "paall" | "paallos" | "rpaos" | "rpalos") {
        return None;
    }
    Some(Alias {
        selector: base | (u32::from(nxs) << 12),
        mnemonic: if pair { "tlbip" } else { "tlbi" },
        operation,
        takes_register,
        suffix: if nxs { "nxs" } else { "" },
    })
}

#[derive(Clone, Copy)]
pub(crate) enum RegisterAccess {
    ReadOnly,
    ReadWrite,
    WriteOnly,
}

use RegisterAccess::{ReadOnly, ReadWrite, WriteOnly};

impl RegisterAccess {
    pub(crate) fn allows(self, read: bool) -> bool {
        matches!(
            (self, read),
            (ReadOnly, true) | (ReadWrite, _) | (WriteOnly, false)
        )
    }
}

pub(crate) fn register_name(bits: u32, pair: bool, read: bool) -> Option<&'static str> {
    let registers = if pair { PAIRED_REGISTERS } else { REGISTERS };
    let start = registers.partition_point(|entry| entry.0 < bits);
    registers[start..]
        .iter()
        .take_while(|entry| entry.0 == bits)
        .find_map(|&(_, name, access)| access.allows(read).then_some(name))
}

pub(crate) fn register_encoding(name: &str, pair: bool) -> Option<(u32, RegisterAccess)> {
    let registers = if pair { PAIRED_REGISTERS } else { REGISTERS };
    registers.iter().find_map(|&(bits, spelling, access)| {
        spelling
            .eq_ignore_ascii_case(name)
            .then_some((bits, access))
    })
}

// Immediate PSTATE writes that encode a complete four-bit operand in CRm.
pub(crate) const PSTATE_FIELDS: &[(u32, &str)] = &[
    (0x03, "uao"),
    (0x04, "pan"),
    (0x05, "spsel"),
    (0x19, "ssbs"),
    (0x1a, "dit"),
    (0x1c, "tco"),
    (0x1e, "daifset"),
    (0x1f, "daifclr"),
];

const fn fields(op1: u32, crn: u32, crm: u32, op2: u32) -> u32 {
    (op1 << 16) | (crn << 12) | (crm << 8) | (op2 << 5)
}

const CACHE_CONTROL: &[(u32, &str, &str, bool)] = &[
    (fields(0, 7, 1, 0), "ic", "ialluis", false),
    (fields(0, 7, 5, 0), "ic", "iallu", false),
    (fields(0, 7, 6, 1), "dc", "ivac", true),
    (fields(0, 7, 6, 2), "dc", "isw", true),
    (fields(0, 7, 6, 3), "dc", "igvac", true),
    (fields(0, 7, 6, 4), "dc", "igsw", true),
    (fields(0, 7, 6, 5), "dc", "igdvac", true),
    (fields(0, 7, 6, 6), "dc", "igdsw", true),
    (fields(0, 7, 7, 4), "gcspushx", "", false),
    (fields(0, 7, 7, 5), "gcspopcx", "", false),
    (fields(0, 7, 7, 6), "gcspopx", "", false),
    (fields(0, 7, 8, 0), "at", "s1e1r", true),
    (fields(0, 7, 8, 1), "at", "s1e1w", true),
    (fields(0, 7, 8, 2), "at", "s1e0r", true),
    (fields(0, 7, 8, 3), "at", "s1e0w", true),
    (fields(0, 7, 9, 0), "at", "s1e1rp", true),
    (fields(0, 7, 9, 1), "at", "s1e1wp", true),
    (fields(0, 7, 9, 2), "at", "s1e1a", true),
    (fields(0, 7, 10, 2), "dc", "csw", true),
    (fields(0, 7, 10, 4), "dc", "cgsw", true),
    (fields(0, 7, 10, 6), "dc", "cgdsw", true),
    (fields(0, 7, 14, 2), "dc", "cisw", true),
    (fields(0, 7, 14, 4), "dc", "cigsw", true),
    (fields(0, 7, 14, 6), "dc", "cigdsw", true),
    (fields(0, 7, 15, 1), "dc", "civaps", true),
    (fields(0, 7, 15, 5), "dc", "cigdvaps", true),
    (fields(1, 7, 2, 4), "brb", "iall", false),
    (fields(1, 7, 2, 5), "brb", "inj", false),
    (fields(3, 7, 2, 7), "trcit", "", true),
    (fields(3, 7, 3, 4), "cfp", "rctx", true),
    (fields(3, 7, 3, 5), "dvp", "rctx", true),
    (fields(3, 7, 3, 6), "cosp", "rctx", true),
    (fields(3, 7, 3, 7), "cpp", "rctx", true),
    (fields(3, 7, 4, 1), "dc", "zva", true),
    (fields(3, 7, 4, 3), "dc", "gva", true),
    (fields(3, 7, 4, 4), "dc", "gzva", true),
    (fields(3, 7, 5, 1), "ic", "ivau", true),
    (fields(3, 7, 7, 0), "gcspushm", "", true),
    (fields(3, 7, 7, 2), "gcsss1", "", true),
    (fields(3, 7, 10, 1), "dc", "cvac", true),
    (fields(3, 7, 10, 3), "dc", "cgvac", true),
    (fields(3, 7, 10, 5), "dc", "cgdvac", true),
    (fields(3, 7, 11, 0), "dc", "cvaoc", true),
    (fields(3, 7, 11, 1), "dc", "cvau", true),
    (fields(3, 7, 11, 7), "dc", "cgdvaoc", true),
    (fields(3, 7, 12, 1), "dc", "cvap", true),
    (fields(3, 7, 12, 3), "dc", "cgvap", true),
    (fields(3, 7, 12, 5), "dc", "cgdvap", true),
    (fields(3, 7, 13, 1), "dc", "cvadp", true),
    (fields(3, 7, 13, 3), "dc", "cgvadp", true),
    (fields(3, 7, 13, 5), "dc", "cgdvadp", true),
    (fields(3, 7, 14, 1), "dc", "civac", true),
    (fields(3, 7, 14, 3), "dc", "cigvac", true),
    (fields(3, 7, 14, 5), "dc", "cigdvac", true),
    (fields(3, 7, 15, 0), "dc", "civaoc", true),
    (fields(3, 7, 15, 7), "dc", "cigdvaoc", true),
    (fields(4, 7, 8, 0), "at", "s1e2r", true),
    (fields(4, 7, 8, 1), "at", "s1e2w", true),
    (fields(4, 7, 8, 4), "at", "s12e1r", true),
    (fields(4, 7, 8, 5), "at", "s12e1w", true),
    (fields(4, 7, 8, 6), "at", "s12e0r", true),
    (fields(4, 7, 8, 7), "at", "s12e0w", true),
    (fields(4, 7, 9, 2), "at", "s1e2a", true),
    (fields(4, 7, 14, 0), "dc", "cipae", true),
    (fields(4, 7, 14, 7), "dc", "cigdpae", true),
    (fields(6, 7, 0, 0), "apas", "", true),
    (fields(6, 7, 8, 0), "at", "s1e3r", true),
    (fields(6, 7, 8, 1), "at", "s1e3w", true),
    (fields(6, 7, 9, 2), "at", "s1e3a", true),
    (fields(6, 7, 14, 1), "dc", "cipapa", true),
    (fields(6, 7, 14, 5), "dc", "cigdpapa", true),
];

const PAIRED_TLBI: &[(u32, &str)] = &[
    (fields(0, 8, 1, 1), "vae1os"),
    (fields(0, 8, 1, 3), "vaae1os"),
    (fields(0, 8, 1, 5), "vale1os"),
    (fields(0, 8, 1, 7), "vaale1os"),
    (fields(0, 8, 2, 1), "rvae1is"),
    (fields(0, 8, 2, 3), "rvaae1is"),
    (fields(0, 8, 2, 5), "rvale1is"),
    (fields(0, 8, 2, 7), "rvaale1is"),
    (fields(0, 8, 3, 1), "vae1is"),
    (fields(0, 8, 3, 3), "vaae1is"),
    (fields(0, 8, 3, 5), "vale1is"),
    (fields(0, 8, 3, 7), "vaale1is"),
    (fields(0, 8, 5, 1), "rvae1os"),
    (fields(0, 8, 5, 3), "rvaae1os"),
    (fields(0, 8, 5, 5), "rvale1os"),
    (fields(0, 8, 5, 7), "rvaale1os"),
    (fields(0, 8, 6, 1), "rvae1"),
    (fields(0, 8, 6, 3), "rvaae1"),
    (fields(0, 8, 6, 5), "rvale1"),
    (fields(0, 8, 6, 7), "rvaale1"),
    (fields(0, 8, 7, 1), "vae1"),
    (fields(0, 8, 7, 3), "vaae1"),
    (fields(0, 8, 7, 5), "vale1"),
    (fields(0, 8, 7, 7), "vaale1"),
    (fields(4, 8, 0, 1), "ipas2e1is"),
    (fields(4, 8, 0, 2), "ripas2e1is"),
    (fields(4, 8, 0, 5), "ipas2le1is"),
    (fields(4, 8, 0, 6), "ripas2le1is"),
    (fields(4, 8, 1, 1), "vae2os"),
    (fields(4, 8, 1, 5), "vale2os"),
    (fields(4, 8, 2, 1), "rvae2is"),
    (fields(4, 8, 2, 5), "rvale2is"),
    (fields(4, 8, 3, 1), "vae2is"),
    (fields(4, 8, 3, 5), "vale2is"),
    (fields(4, 8, 4, 0), "ipas2e1os"),
    (fields(4, 8, 4, 1), "ipas2e1"),
    (fields(4, 8, 4, 2), "ripas2e1"),
    (fields(4, 8, 4, 3), "ripas2e1os"),
    (fields(4, 8, 4, 4), "ipas2le1os"),
    (fields(4, 8, 4, 5), "ipas2le1"),
    (fields(4, 8, 4, 6), "ripas2le1"),
    (fields(4, 8, 4, 7), "ripas2le1os"),
    (fields(4, 8, 5, 1), "rvae2os"),
    (fields(4, 8, 5, 5), "rvale2os"),
    (fields(4, 8, 6, 1), "rvae2"),
    (fields(4, 8, 6, 5), "rvale2"),
    (fields(4, 8, 7, 1), "vae2"),
    (fields(4, 8, 7, 5), "vale2"),
    (fields(6, 8, 1, 1), "vae3os"),
    (fields(6, 8, 1, 5), "vale3os"),
    (fields(6, 8, 2, 1), "rvae3is"),
    (fields(6, 8, 2, 5), "rvale3is"),
    (fields(6, 8, 3, 1), "vae3is"),
    (fields(6, 8, 3, 5), "vale3is"),
    (fields(6, 8, 5, 1), "rvae3os"),
    (fields(6, 8, 5, 5), "rvale3os"),
    (fields(6, 8, 6, 1), "rvae3"),
    (fields(6, 8, 6, 5), "rvale3"),
    (fields(6, 8, 7, 1), "vae3"),
    (fields(6, 8, 7, 5), "vale3"),
];

const EXTRA_TLBI: &[(u32, &str, bool)] = &[
    (fields(0, 8, 1, 0), "vmalle1os", false),
    (fields(0, 8, 1, 2), "aside1os", true),
    (fields(0, 8, 3, 0), "vmalle1is", false),
    (fields(0, 8, 3, 2), "aside1is", true),
    (fields(0, 8, 7, 0), "vmalle1", false),
    (fields(0, 8, 7, 2), "aside1", true),
    (fields(4, 8, 1, 0), "alle2os", false),
    (fields(4, 8, 1, 4), "alle1os", false),
    (fields(4, 8, 1, 6), "vmalls12e1os", false),
    (fields(4, 8, 2, 2), "vmallws2e1is", false),
    (fields(4, 8, 3, 0), "alle2is", false),
    (fields(4, 8, 3, 4), "alle1is", false),
    (fields(4, 8, 3, 6), "vmalls12e1is", false),
    (fields(4, 8, 5, 2), "vmallws2e1os", false),
    (fields(4, 8, 6, 2), "vmallws2e1", false),
    (fields(4, 8, 7, 0), "alle2", false),
    (fields(4, 8, 7, 4), "alle1", false),
    (fields(4, 8, 7, 6), "vmalls12e1", false),
    (fields(6, 8, 1, 0), "alle3os", false),
    (fields(6, 8, 1, 4), "paallos", false),
    (fields(6, 8, 3, 0), "alle3is", false),
    (fields(6, 8, 4, 3), "rpaos", true),
    (fields(6, 8, 4, 7), "rpalos", true),
    (fields(6, 8, 7, 0), "alle3", false),
    (fields(6, 8, 7, 4), "paall", false),
];

// Direction selects the name when one encoding serves two debug transfers.
const REGISTERS: &[(u32, &str, RegisterAccess)] = &[
    (0x8002, "osdtrrx_el1", ReadWrite),
    (0x8004, "dbgbvr0_el1", ReadWrite),
    (0x8005, "dbgbcr0_el1", ReadWrite),
    (0x8006, "dbgwvr0_el1", ReadWrite),
    (0x8007, "dbgwcr0_el1", ReadWrite),
    (0x800c, "dbgbvr1_el1", ReadWrite),
    (0x800d, "dbgbcr1_el1", ReadWrite),
    (0x800e, "dbgwvr1_el1", ReadWrite),
    (0x800f, "dbgwcr1_el1", ReadWrite),
    (0x8010, "mdccint_el1", ReadWrite),
    (0x8012, "mdscr_el1", ReadWrite),
    (0x8014, "dbgbvr2_el1", ReadWrite),
    (0x8015, "dbgbcr2_el1", ReadWrite),
    (0x8016, "dbgwvr2_el1", ReadWrite),
    (0x8017, "dbgwcr2_el1", ReadWrite),
    (0x801a, "osdtrtx_el1", ReadWrite),
    (0x801c, "dbgbvr3_el1", ReadWrite),
    (0x801d, "dbgbcr3_el1", ReadWrite),
    (0x801e, "dbgwvr3_el1", ReadWrite),
    (0x801f, "dbgwcr3_el1", ReadWrite),
    (0x8024, "dbgbvr4_el1", ReadWrite),
    (0x8025, "dbgbcr4_el1", ReadWrite),
    (0x8026, "dbgwvr4_el1", ReadWrite),
    (0x8027, "dbgwcr4_el1", ReadWrite),
    (0x802c, "dbgbvr5_el1", ReadWrite),
    (0x802d, "dbgbcr5_el1", ReadWrite),
    (0x802e, "dbgwvr5_el1", ReadWrite),
    (0x802f, "dbgwcr5_el1", ReadWrite),
    (0x8032, "oseccr_el1", ReadWrite),
    (0x8034, "dbgbvr6_el1", ReadWrite),
    (0x8035, "dbgbcr6_el1", ReadWrite),
    (0x8036, "dbgwvr6_el1", ReadWrite),
    (0x8037, "dbgwcr6_el1", ReadWrite),
    (0x803c, "dbgbvr7_el1", ReadWrite),
    (0x803d, "dbgbcr7_el1", ReadWrite),
    (0x803e, "dbgwvr7_el1", ReadWrite),
    (0x803f, "dbgwcr7_el1", ReadWrite),
    (0x8044, "dbgbvr8_el1", ReadWrite),
    (0x8045, "dbgbcr8_el1", ReadWrite),
    (0x8046, "dbgwvr8_el1", ReadWrite),
    (0x8047, "dbgwcr8_el1", ReadWrite),
    (0x804c, "dbgbvr9_el1", ReadWrite),
    (0x804d, "dbgbcr9_el1", ReadWrite),
    (0x804e, "dbgwvr9_el1", ReadWrite),
    (0x804f, "dbgwcr9_el1", ReadWrite),
    (0x8054, "dbgbvr10_el1", ReadWrite),
    (0x8055, "dbgbcr10_el1", ReadWrite),
    (0x8056, "dbgwvr10_el1", ReadWrite),
    (0x8057, "dbgwcr10_el1", ReadWrite),
    (0x805c, "dbgbvr11_el1", ReadWrite),
    (0x805d, "dbgbcr11_el1", ReadWrite),
    (0x805e, "dbgwvr11_el1", ReadWrite),
    (0x805f, "dbgwcr11_el1", ReadWrite),
    (0x8064, "dbgbvr12_el1", ReadWrite),
    (0x8065, "dbgbcr12_el1", ReadWrite),
    (0x8066, "dbgwvr12_el1", ReadWrite),
    (0x8067, "dbgwcr12_el1", ReadWrite),
    (0x806c, "dbgbvr13_el1", ReadWrite),
    (0x806d, "dbgbcr13_el1", ReadWrite),
    (0x806e, "dbgwvr13_el1", ReadWrite),
    (0x806f, "dbgwcr13_el1", ReadWrite),
    (0x8074, "dbgbvr14_el1", ReadWrite),
    (0x8075, "dbgbcr14_el1", ReadWrite),
    (0x8076, "dbgwvr14_el1", ReadWrite),
    (0x8077, "dbgwcr14_el1", ReadWrite),
    (0x807c, "dbgbvr15_el1", ReadWrite),
    (0x807d, "dbgbcr15_el1", ReadWrite),
    (0x807e, "dbgwvr15_el1", ReadWrite),
    (0x807f, "dbgwcr15_el1", ReadWrite),
    (0x8080, "mdrar_el1", ReadOnly),
    (0x8084, "oslar_el1", WriteOnly),
    (0x808c, "oslsr_el1", ReadOnly),
    (0x809c, "osdlr_el1", ReadWrite),
    (0x80a4, "dbgprcr_el1", ReadWrite),
    (0x83c6, "dbgclaimset_el1", ReadWrite),
    (0x83ce, "dbgclaimclr_el1", ReadWrite),
    (0x83f6, "dbgauthstatus_el1", ReadOnly),
    (0x9808, "mdccsr_el0", ReadOnly),
    (0x9820, "dbgdtr_el0", ReadWrite),
    (0x9828, "dbgdtrrx_el0", ReadOnly),
    (0x9828, "dbgdtrtx_el0", WriteOnly),
    (0xc000, "midr_el1", ReadOnly),
    (0xc005, "mpidr_el1", ReadOnly),
    (0xc006, "revidr_el1", ReadOnly),
    (0xc008, "id_pfr0_el1", ReadOnly),
    (0xc009, "id_pfr1_el1", ReadOnly),
    (0xc00a, "id_dfr0_el1", ReadOnly),
    (0xc00b, "id_afr0_el1", ReadOnly),
    (0xc00c, "id_mmfr0_el1", ReadOnly),
    (0xc00d, "id_mmfr1_el1", ReadOnly),
    (0xc00e, "id_mmfr2_el1", ReadOnly),
    (0xc00f, "id_mmfr3_el1", ReadOnly),
    (0xc010, "id_isar0_el1", ReadOnly),
    (0xc011, "id_isar1_el1", ReadOnly),
    (0xc012, "id_isar2_el1", ReadOnly),
    (0xc013, "id_isar3_el1", ReadOnly),
    (0xc014, "id_isar4_el1", ReadOnly),
    (0xc015, "id_isar5_el1", ReadOnly),
    (0xc018, "mvfr0_el1", ReadOnly),
    (0xc019, "mvfr1_el1", ReadOnly),
    (0xc01a, "mvfr2_el1", ReadOnly),
    (0xc020, "id_aa64pfr0_el1", ReadOnly),
    (0xc021, "id_aa64pfr1_el1", ReadOnly),
    (0xc028, "id_aa64dfr0_el1", ReadOnly),
    (0xc029, "id_aa64dfr1_el1", ReadOnly),
    (0xc02c, "id_aa64afr0_el1", ReadOnly),
    (0xc02d, "id_aa64afr1_el1", ReadOnly),
    (0xc030, "id_aa64isar0_el1", ReadOnly),
    (0xc031, "id_aa64isar1_el1", ReadOnly),
    (0xc038, "id_aa64mmfr0_el1", ReadOnly),
    (0xc039, "id_aa64mmfr1_el1", ReadOnly),
    (0xc080, "sctlr_el1", ReadWrite),
    (0xc081, "actlr_el1", ReadWrite),
    (0xc082, "cpacr_el1", ReadWrite),
    (0xc100, "ttbr0_el1", ReadWrite),
    (0xc101, "ttbr1_el1", ReadWrite),
    (0xc102, "tcr_el1", ReadWrite),
    (0xc200, "spsr_el1", ReadWrite),
    (0xc201, "elr_el1", ReadWrite),
    (0xc208, "sp_el0", ReadWrite),
    (0xc210, "spsel", ReadWrite),
    (0xc212, "currentel", ReadOnly),
    (0xc288, "afsr0_el1", ReadWrite),
    (0xc289, "afsr1_el1", ReadWrite),
    (0xc290, "esr_el1", ReadWrite),
    (0xc300, "far_el1", ReadWrite),
    (0xc3a0, "par_el1", ReadWrite),
    (0xc510, "mair_el1", ReadWrite),
    (0xc518, "amair_el1", ReadWrite),
    (0xc600, "vbar_el1", ReadWrite),
    (0xc601, "rvbar_el1", ReadOnly),
    (0xc602, "rmr_el1", ReadWrite),
    (0xc608, "isr_el1", ReadOnly),
    (0xc681, "contextidr_el1", ReadWrite),
    (0xc684, "tpidr_el1", ReadWrite),
    (0xc708, "cntkctl_el1", ReadWrite),
    (0xc800, "ccsidr_el1", ReadOnly),
    (0xc801, "clidr_el1", ReadOnly),
    (0xc807, "aidr_el1", ReadOnly),
    (0xd000, "csselr_el1", ReadWrite),
    (0xd801, "ctr_el0", ReadOnly),
    (0xd807, "dczid_el0", ReadOnly),
    (0xda10, "nzcv", ReadWrite),
    (0xda11, "daif", ReadWrite),
    (0xda20, "fpcr", ReadWrite),
    (0xda21, "fpsr", ReadWrite),
    (0xda28, "dspsr_el0", ReadWrite),
    (0xda29, "dlr_el0", ReadWrite),
    (0xde82, "tpidr_el0", ReadWrite),
    (0xde83, "tpidrro_el0", ReadWrite),
    (0xdf00, "cntfrq_el0", ReadWrite),
    (0xdf01, "cntpct_el0", ReadOnly),
    (0xdf02, "cntvct_el0", ReadOnly),
    (0xdf10, "cntp_tval_el0", ReadWrite),
    (0xdf11, "cntp_ctl_el0", ReadWrite),
    (0xdf12, "cntp_cval_el0", ReadWrite),
    (0xdf18, "cntv_tval_el0", ReadWrite),
    (0xdf19, "cntv_ctl_el0", ReadWrite),
    (0xdf1a, "cntv_cval_el0", ReadWrite),
    (0xe000, "vpidr_el2", ReadWrite),
    (0xe005, "vmpidr_el2", ReadWrite),
    (0xe080, "sctlr_el2", ReadWrite),
    (0xe081, "actlr_el2", ReadWrite),
    (0xe088, "hcr_el2", ReadWrite),
    (0xe089, "mdcr_el2", ReadWrite),
    (0xe08a, "cptr_el2", ReadWrite),
    (0xe08b, "hstr_el2", ReadWrite),
    (0xe08f, "hacr_el2", ReadWrite),
    (0xe100, "ttbr0_el2", ReadWrite),
    (0xe102, "tcr_el2", ReadWrite),
    (0xe108, "vttbr_el2", ReadWrite),
    (0xe10a, "vtcr_el2", ReadWrite),
    (0xe200, "spsr_el2", ReadWrite),
    (0xe201, "elr_el2", ReadWrite),
    (0xe208, "sp_el1", ReadWrite),
    (0xe218, "spsr_irq", ReadWrite),
    (0xe219, "spsr_abt", ReadWrite),
    (0xe21a, "spsr_und", ReadWrite),
    (0xe21b, "spsr_fiq", ReadWrite),
    (0xe288, "afsr0_el2", ReadWrite),
    (0xe289, "afsr1_el2", ReadWrite),
    (0xe290, "esr_el2", ReadWrite),
    (0xe300, "far_el2", ReadWrite),
    (0xe304, "hpfar_el2", ReadWrite),
    (0xe510, "mair_el2", ReadWrite),
    (0xe518, "amair_el2", ReadWrite),
    (0xe600, "vbar_el2", ReadWrite),
    (0xe601, "rvbar_el2", ReadOnly),
    (0xe602, "rmr_el2", ReadWrite),
    (0xe682, "tpidr_el2", ReadWrite),
    (0xe703, "cntvoff_el2", ReadWrite),
    (0xe708, "cnthctl_el2", ReadWrite),
    (0xe710, "cnthp_tval_el2", ReadWrite),
    (0xe711, "cnthp_ctl_el2", ReadWrite),
    (0xe712, "cnthp_cval_el2", ReadWrite),
    (0xf080, "sctlr_el3", ReadWrite),
    (0xf081, "actlr_el3", ReadWrite),
    (0xf088, "scr_el3", ReadWrite),
    (0xf089, "sder32_el3", ReadWrite),
    (0xf08a, "cptr_el3", ReadWrite),
    (0xf099, "mdcr_el3", ReadWrite),
    (0xf100, "ttbr0_el3", ReadWrite),
    (0xf102, "tcr_el3", ReadWrite),
    (0xf200, "spsr_el3", ReadWrite),
    (0xf201, "elr_el3", ReadWrite),
    (0xf208, "sp_el2", ReadWrite),
    (0xf288, "afsr0_el3", ReadWrite),
    (0xf289, "afsr1_el3", ReadWrite),
    (0xf290, "esr_el3", ReadWrite),
    (0xf300, "far_el3", ReadWrite),
    (0xf510, "mair_el3", ReadWrite),
    (0xf518, "amair_el3", ReadWrite),
    (0xf600, "vbar_el3", ReadWrite),
    (0xf601, "rvbar_el3", ReadOnly),
    (0xf602, "rmr_el3", ReadWrite),
    (0xf682, "tpidr_el3", ReadWrite),
    (0xff10, "cntps_tval_el1", ReadWrite),
    (0xff11, "cntps_ctl_el1", ReadWrite),
    (0xff12, "cntps_cval_el1", ReadWrite),
];

const PAIRED_REGISTERS: &[(u32, &str, RegisterAccess)] = &[
    (0xc100, "ttbr0_el1", ReadWrite),
    (0xc101, "ttbr1_el1", ReadWrite),
    (0xc3a0, "par_el1", ReadWrite),
    (0xc683, "rcwsmask_el1", ReadWrite),
    (0xc686, "rcwmask_el1", ReadWrite),
    (0xe100, "ttbr0_el2", ReadWrite),
    (0xe101, "ttbr1_el2", ReadWrite),
    (0xe108, "vttbr_el2", ReadWrite),
    (0xe900, "ttbr0_el12", ReadWrite),
    (0xe901, "ttbr1_el12", ReadWrite),
];

pub(crate) const HINTS: &[(u32, &str)] = &[
    (0x00, "nop"),
    (0x01, "yield"),
    (0x02, "wfe"),
    (0x03, "wfi"),
    (0x04, "sev"),
    (0x05, "sevl"),
    (0x06, "dgh"),
    (0x07, "xpaclri"),
    (0x08, "pacia1716"),
    (0x0a, "pacib1716"),
    (0x0c, "autia1716"),
    (0x0e, "autib1716"),
    (0x10, "esb"),
    (0x11, "psb csync"),
    (0x12, "tsb csync"),
    (0x13, "gcsb dsync"),
    (0x14, "csdb"),
    (0x16, "clrbhb"),
    (0x18, "paciaz"),
    (0x19, "paciasp"),
    (0x1a, "pacibz"),
    (0x1b, "pacibsp"),
    (0x1c, "autiaz"),
    (0x1d, "autiasp"),
    (0x1e, "autibz"),
    (0x1f, "autibsp"),
    (0x20, "bti"),
    (0x22, "bti c"),
    (0x24, "bti j"),
    (0x26, "bti jc"),
    (0x27, "pacm"),
    (0x28, "chkfeat x16"),
    (0x30, "stshh keep"),
    (0x31, "stshh strm"),
    (0x32, "shuh"),
    (0x33, "shuh ph"),
    (0x34, "stcph"),
];
