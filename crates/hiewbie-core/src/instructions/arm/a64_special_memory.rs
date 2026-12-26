//! Memory instructions absent from the bundled decoder: 64-byte transfers
//! (FEAT_LS64), stores to a guarded control stack (FEAT_GCS), and updates of
//! translation table entries with a software check (FEAT_THE).

use super::{a64_extensions::scalar, a64_sve_memory::scalar_base};

const ORDER: [&str; 4] = ["", "l", "a", "al"];

pub(super) fn decode(word: u32, render: bool) -> Option<Result<String, &'static str>> {
    match word & 0xffff_fc00 {
        0xf83f_d000 => return Some(block("ld64b", word, render)),
        0xf83f_9000 => return Some(block("st64b", word, render)),
        0xd91f_0c00 => return Some(Ok(guarded_store("gcsstr", word, render))),
        0xd91f_1c00 => return Some(Ok(guarded_store("gcssttr", word, render))),
        _ => {}
    }
    match word & 0xffe0_fc00 {
        0xf820_b000 => return Some(block("st64bv", word, render)),
        0xf820_a000 => return Some(block("st64bv0", word, render)),
        _ => {}
    }
    checked_update(word, render)
}

/// The eight registers begin with an even one, and the last can be X29 at most.
fn block(mnemonic: &str, word: u32, render: bool) -> Result<String, &'static str> {
    let data = word & 31;
    if data & 1 != 0 || data > 22 {
        return Err("reserved first register of an AArch64 64-byte transfer");
    }
    if !render {
        return Ok(String::new());
    }
    let base = scalar_base(word);
    let data = scalar('x', data);
    Ok(if mnemonic.starts_with("st64bv") {
        let status = scalar('x', (word >> 16) & 31);
        format!("{mnemonic} {status}, {data}, [{base}]")
    } else {
        format!("{mnemonic} {data}, [{base}]")
    })
}

fn guarded_store(mnemonic: &str, word: u32, render: bool) -> String {
    if !render {
        return String::new();
    }
    let data = scalar('x', word & 31);
    let base = scalar_base(word);
    format!("{mnemonic} {data}, [{base}]")
}

/// `RCW` and `RCWS`, the form that also checks the state of the entry.
fn checked_update(word: u32, render: bool) -> Option<Result<String, &'static str>> {
    let second = (word >> 16) & 31;
    let target = word & 31;
    // Bit 30 selects RCWS, and bits 23 and 22 the ordering.
    let (name, pair, consecutive) = match word & 0xbf20_fc00 {
        0x1920_0800 => ("cas", false, false),
        0x1920_0c00 => ("cas", true, true),
        0x3820_9000 => ("clr", false, false),
        0x3820_b000 => ("set", false, false),
        0x3820_a000 => ("swp", false, false),
        0x1920_9000 => ("clr", true, false),
        0x1920_b000 => ("set", true, false),
        0x1920_a000 => ("swp", true, false),
        _ => return None,
    };
    if consecutive && (second | target) & 1 != 0 {
        return Some(Err(
            "odd first register in AArch64 RCW compare-and-swap pair",
        ));
    }
    if pair && !consecutive && (second == 31 || target == 31) {
        return Some(Err("unallocated AArch64 RCW data register"));
    }
    if !render {
        return Some(Ok(String::new()));
    }
    let state = if word & (1 << 30) != 0 { "s" } else { "" };
    let width = if pair { "p" } else { "" };
    let order = ORDER[((word >> 22) & 3) as usize];
    let base = scalar_base(word);
    let register = |number| scalar('x', number);
    let operands = if consecutive {
        [second, second + 1, target, target + 1]
            .map(register)
            .join(", ")
    } else if pair {
        // The first operand is Rt here, and Rs in the single forms.
        format!("{}, {}", register(target), register(second))
    } else {
        format!("{}, {}", register(second), register(target))
    };
    Some(Ok(format!(
        "rcw{state}{name}{width}{order} {operands}, [{base}]"
    )))
}
