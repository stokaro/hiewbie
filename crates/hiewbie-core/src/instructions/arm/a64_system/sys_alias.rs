//! Preferred spellings of the single-register SYS encoding in Arm DDI0602 2025-03.

use super::{scalar, tlbip_operation};

pub(super) fn decode(word: u32) -> Option<String> {
    let op1 = (word >> 16) & 7;
    let crn = (word >> 12) & 15;
    let crm = (word >> 8) & 15;
    let op2 = (word >> 5) & 7;
    let rt = word & 31;
    let (mnemonic, operation, takes_register, suffix) = match crn {
        7 => {
            let (mnemonic, operation, takes_register) = cache_and_control(op1, crm, op2)?;
            (mnemonic, operation, takes_register, "")
        }
        8 | 9 => {
            let (operation, takes_register) = tlbi_operation(op1, crm, op2)?;
            // Physical-address invalidations have no nXS encoding in this revision.
            if crn == 9 && matches!(operation, "paall" | "paallos" | "rpaos" | "rpalos") {
                return None;
            }
            let suffix = if crn == 9 { "nxs" } else { "" };
            ("tlbi", operation, takes_register, suffix)
        }
        _ => return None,
    };
    // These aliases have no register operand. Preserve any non-default Rt
    // field in the numeric SYS spelling supplied by the backend.
    if !takes_register && rt != 31 {
        return None;
    }
    let text = match (operation, takes_register) {
        ("", false) => mnemonic.to_owned(),
        ("", true) => format!("{mnemonic} {}", scalar('x', rt)),
        (operation, false) => format!("{mnemonic} {operation}{suffix}"),
        (operation, true) => format!("{mnemonic} {operation}{suffix}, {}", scalar('x', rt)),
    };
    Some(text)
}

fn cache_and_control(op1: u32, crm: u32, op2: u32) -> Option<(&'static str, &'static str, bool)> {
    Some(match (op1, crm, op2) {
        (0, 1, 0) => ("ic", "ialluis", false),
        (0, 5, 0) => ("ic", "iallu", false),
        (0, 6, 1) => ("dc", "ivac", true),
        (0, 6, 2) => ("dc", "isw", true),
        (0, 6, 3) => ("dc", "igvac", true),
        (0, 6, 4) => ("dc", "igsw", true),
        (0, 6, 5) => ("dc", "igdvac", true),
        (0, 6, 6) => ("dc", "igdsw", true),
        (0, 7, 4) => ("gcspushx", "", false),
        (0, 7, 5) => ("gcspopcx", "", false),
        (0, 7, 6) => ("gcspopx", "", false),
        (0, 8, 0) => ("at", "s1e1r", true),
        (0, 8, 1) => ("at", "s1e1w", true),
        (0, 8, 2) => ("at", "s1e0r", true),
        (0, 8, 3) => ("at", "s1e0w", true),
        (0, 9, 0) => ("at", "s1e1rp", true),
        (0, 9, 1) => ("at", "s1e1wp", true),
        (0, 9, 2) => ("at", "s1e1a", true),
        (0, 10, 2) => ("dc", "csw", true),
        (0, 10, 4) => ("dc", "cgsw", true),
        (0, 10, 6) => ("dc", "cgdsw", true),
        (0, 14, 2) => ("dc", "cisw", true),
        (0, 14, 4) => ("dc", "cigsw", true),
        (0, 14, 6) => ("dc", "cigdsw", true),
        (0, 15, 1) => ("dc", "civaps", true),
        (0, 15, 5) => ("dc", "cigdvaps", true),
        (1, 2, 4) => ("brb", "iall", false),
        (1, 2, 5) => ("brb", "inj", false),
        (3, 2, 7) => ("trcit", "", true),
        (3, 3, 4) => ("cfp", "rctx", true),
        (3, 3, 5) => ("dvp", "rctx", true),
        (3, 3, 6) => ("cosp", "rctx", true),
        (3, 3, 7) => ("cpp", "rctx", true),
        (3, 4, 1) => ("dc", "zva", true),
        (3, 4, 3) => ("dc", "gva", true),
        (3, 4, 4) => ("dc", "gzva", true),
        (3, 5, 1) => ("ic", "ivau", true),
        (3, 7, 0) => ("gcspushm", "", true),
        (3, 7, 2) => ("gcsss1", "", true),
        (3, 10, 1) => ("dc", "cvac", true),
        (3, 10, 3) => ("dc", "cgvac", true),
        (3, 10, 5) => ("dc", "cgdvac", true),
        (3, 11, 0) => ("dc", "cvaoc", true),
        (3, 11, 1) => ("dc", "cvau", true),
        (3, 11, 7) => ("dc", "cgdvaoc", true),
        (3, 12, 1) => ("dc", "cvap", true),
        (3, 12, 3) => ("dc", "cgvap", true),
        (3, 12, 5) => ("dc", "cgdvap", true),
        (3, 13, 1) => ("dc", "cvadp", true),
        (3, 13, 3) => ("dc", "cgvadp", true),
        (3, 13, 5) => ("dc", "cgdvadp", true),
        (3, 14, 1) => ("dc", "civac", true),
        (3, 14, 3) => ("dc", "cigvac", true),
        (3, 14, 5) => ("dc", "cigdvac", true),
        (3, 15, 0) => ("dc", "civaoc", true),
        (3, 15, 7) => ("dc", "cigdvaoc", true),
        (4, 8, 0) => ("at", "s1e2r", true),
        (4, 8, 1) => ("at", "s1e2w", true),
        (4, 8, 4) => ("at", "s12e1r", true),
        (4, 8, 5) => ("at", "s12e1w", true),
        (4, 8, 6) => ("at", "s12e0r", true),
        (4, 8, 7) => ("at", "s12e0w", true),
        (4, 9, 2) => ("at", "s1e2a", true),
        (4, 14, 0) => ("dc", "cipae", true),
        (4, 14, 7) => ("dc", "cigdpae", true),
        (6, 0, 0) => ("apas", "", true),
        (6, 8, 0) => ("at", "s1e3r", true),
        (6, 8, 1) => ("at", "s1e3w", true),
        (6, 9, 2) => ("at", "s1e3a", true),
        (6, 14, 1) => ("dc", "cipapa", true),
        (6, 14, 5) => ("dc", "cigdpapa", true),
        _ => return None,
    })
}

fn tlbi_operation(op1: u32, crm: u32, op2: u32) -> Option<(&'static str, bool)> {
    // The pair operations have the same selector and always take registers.
    if let Some(operation) = tlbip_operation(op1, crm, op2) {
        return Some((operation, true));
    }
    Some(match (op1, crm, op2) {
        (0, 1, 0) => ("vmalle1os", false),
        (0, 1, 2) => ("aside1os", true),
        (0, 3, 0) => ("vmalle1is", false),
        (0, 3, 2) => ("aside1is", true),
        (0, 7, 0) => ("vmalle1", false),
        (0, 7, 2) => ("aside1", true),
        (4, 1, 0) => ("alle2os", false),
        (4, 1, 4) => ("alle1os", false),
        (4, 1, 6) => ("vmalls12e1os", false),
        (4, 2, 2) => ("vmallws2e1is", false),
        (4, 3, 0) => ("alle2is", false),
        (4, 3, 4) => ("alle1is", false),
        (4, 3, 6) => ("vmalls12e1is", false),
        (4, 5, 2) => ("vmallws2e1os", false),
        (4, 6, 2) => ("vmallws2e1", false),
        (4, 7, 0) => ("alle2", false),
        (4, 7, 4) => ("alle1", false),
        (4, 7, 6) => ("vmalls12e1", false),
        (6, 1, 0) => ("alle3os", false),
        (6, 1, 4) => ("paallos", false),
        (6, 3, 0) => ("alle3is", false),
        (6, 4, 3) => ("rpaos", true),
        (6, 4, 7) => ("rpalos", true),
        (6, 7, 0) => ("alle3", false),
        (6, 7, 4) => ("paall", false),
        _ => return None,
    })
}
