//! SVE predicate initialization, logic, and iteration over scalar ranges.

use super::a64_extensions::scalar;

pub(super) fn decode(word: u32) -> Option<String> {
    if word >> 24 != 0x25 {
        return None;
    }
    let element = ['b', 'h', 's', 'd'][((word >> 22) & 3) as usize];
    let destination = word & 15;
    let first = (word >> 5) & 15;
    let governor = (word >> 10) & 15;

    match word & 0xff3f_fc10 {
        0x2518_e000 => return Some(predicate_true("ptrue", destination, element, word)),
        0x2519_e000 => return Some(predicate_true("ptrues", destination, element, word)),
        _ => {}
    }
    if word & 0xffff_fff0 == 0x2518_e400 {
        return Some(format!("pfalse p{destination}.b"));
    }
    if word & 0xffff_fe10 == 0x2558_c000 {
        return Some(format!(
            "pfirst p{destination}.b, p{first}, p{destination}.b"
        ));
    }
    if word & 0xff3f_fe10 == 0x2519_c400 {
        return Some(format!(
            "pnext p{destination}.{element}, p{first}, p{destination}.{element}"
        ));
    }
    if word & 0xffff_c21f == 0x2550_c000 {
        return Some(format!("ptest p{governor}, p{first}.b"));
    }
    if word & 0xff3f_c200 == 0x2520_8000 {
        return Some(format!(
            "cntp {}, p{governor}, p{first}.{element}",
            scalar('x', word & 31)
        ));
    }

    predicate_logic(word, destination, governor, first)
        .or_else(|| scalar_range(word, destination, element))
}

fn predicate_true(mnemonic: &str, predicate: u32, element: char, word: u32) -> String {
    let pattern = (word >> 5) & 31;
    let operands = format!("{mnemonic} p{predicate}.{element}");
    if pattern == 31 {
        operands
    } else {
        format!("{operands}, {}", predicate_pattern(pattern))
    }
}

pub(super) fn predicate_pattern(pattern: u32) -> String {
    const LANES: [u16; 13] = [1, 2, 3, 4, 5, 6, 7, 8, 16, 32, 64, 128, 256];
    match pattern {
        31 => "all".into(),
        29 => "mul4".into(),
        30 => "mul3".into(),
        0 => "pow2".into(),
        1..=13 => format!("vl{}", LANES[pattern as usize - 1]),
        _ => format!("#{pattern}"),
    }
}

fn predicate_logic(word: u32, destination: u32, governor: u32, first: u32) -> Option<String> {
    let second = (word >> 16) & 15;
    let opcode = word & 0xfff0_c210;
    let flags = if word & (1 << 22) == 0 { "" } else { "s" };
    let mnemonic = match opcode & !(1 << 22) {
        0x2500_4000 if first == second => {
            return Some(format!(
                "mov{flags} p{destination}.b, p{governor}/z, p{first}.b"
            ));
        }
        0x2580_4000 if first == second && second == governor => {
            return Some(format!("mov{flags} p{destination}.b, p{first}.b"));
        }
        0x2500_4200 if second == governor => {
            return Some(format!(
                "not{flags} p{destination}.b, p{governor}/z, p{first}.b"
            ));
        }
        0x2500_4210 if opcode == 0x2500_4210 => {
            let text = if destination == second {
                format!("mov p{destination}.b, p{governor}/m, p{first}.b")
            } else {
                format!("sel p{destination}.b, p{governor}, p{first}.b, p{second}.b")
            };
            return Some(text);
        }
        0x2500_4000 => "and",
        0x2500_4010 => "bic",
        0x2500_4200 => "eor",
        0x2580_4000 => "orr",
        0x2580_4010 => "orn",
        0x2580_4200 => "nor",
        0x2580_4210 => "nand",
        _ => return None,
    };
    Some(format!(
        "{mnemonic}{flags} p{destination}.b, p{governor}/z, p{first}.b, p{second}.b"
    ))
}

fn scalar_range(word: u32, predicate: u32, element: char) -> Option<String> {
    let mnemonic = match word & 0xff20_ec10 {
        0x2520_0400 => "whilelt",
        0x2520_0410 => "whilele",
        0x2520_0c00 => "whilelo",
        0x2520_0c10 => "whilels",
        0x2520_0010 => "whilegt",
        0x2520_0000 => "whilege",
        0x2520_0810 => "whilehi",
        0x2520_0800 => "whilehs",
        _ => match word & 0xff20_fc10 {
            0x2520_3000 => "whilewr",
            0x2520_3010 => "whilerw",
            _ => return None,
        },
    };
    let width = if word & (1 << 12) == 0 { 'w' } else { 'x' };
    Some(format!(
        "{mnemonic} p{predicate}.{element}, {}, {}",
        scalar(width, (word >> 5) & 31),
        scalar(width, (word >> 16) & 31)
    ))
}
