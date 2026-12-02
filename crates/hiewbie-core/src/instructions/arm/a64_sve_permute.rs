//! SVE lane and predicate permutations and their versioned extensions.

const ELEMENTS: [char; 4] = ['b', 'h', 's', 'd'];
const PERMUTATIONS: [&str; 6] = ["zip1", "zip2", "uzp1", "uzp2", "trn1", "trn2"];
const UNPACK: [&str; 4] = ["sunpklo", "sunpkhi", "uunpklo", "uunpkhi"];

pub(super) fn decode(word: u32) -> Option<String> {
    if word >> 24 != 0x05 {
        return None;
    }
    let size = ((word >> 22) & 3) as usize;
    let element = ELEMENTS[size];
    let destination = word & 31;
    let first = (word >> 5) & 31;
    let second = (word >> 16) & 31;
    let selector = ((word >> 10) & 7) as usize;
    let governor = (word >> 10) & 7;
    let next = (first + 1) & 31;
    let permutation = |mnemonic, element| {
        format!("{mnemonic} z{destination}.{element}, z{first}.{element}, z{second}.{element}")
    };

    match word & 0xff20_fc00 {
        0x0520_3000 => {
            return Some(format!(
                "tbl z{destination}.{element}, {{ z{first}.{element} }}, z{second}.{element}"
            ));
        }
        0x0520_2800 => {
            return Some(format!(
                "tbl z{destination}.{element}, {{ z{first}.{element}, z{next}.{element} }}, z{second}.{element}"
            ));
        }
        0x0520_2c00 => return Some(permutation("tbx", element)),
        _ => {}
    }
    match word & 0xffe0_e000 {
        0x0520_0000 => {
            let index = (second << 3) | selector as u32;
            return Some(format!(
                "ext z{destination}.b, z{destination}.b, z{first}.b, #{index}"
            ));
        }
        0x0560_0000 => {
            let index = (second << 3) | selector as u32;
            return Some(format!(
                "ext z{destination}.b, {{ z{first}.b, z{next}.b }}, #{index}"
            ));
        }
        0x05a0_0000 => {
            let index = match selector {
                0..=3 => selector,
                6..=7 => selector - 2,
                _ => return None,
            };
            return Some(permutation(PERMUTATIONS[index], 'q'));
        }
        _ => {}
    }
    if word & 0xff20_e000 == 0x0520_6000 {
        return Some(permutation(PERMUTATIONS.get(selector)?, element));
    }
    if word & 0xff20_c000 == 0x0520_c000 {
        let governor = (word >> 10) & 15;
        let text = if destination == second {
            format!("mov z{destination}.{element}, p{governor}/m, z{first}.{element}")
        } else {
            format!(
                "sel z{destination}.{element}, p{governor}, z{first}.{element}, z{second}.{element}"
            )
        };
        return Some(text);
    }
    match word & 0xff3f_e000 {
        0x0521_8000 => {
            return Some(format!(
                "compact z{destination}.{element}, p{governor}, z{first}.{element}"
            ));
        }
        0x052c_8000 => {
            return Some(format!(
                "splice z{destination}.{element}, p{governor}, z{destination}.{element}, z{first}.{element}"
            ));
        }
        0x052d_8000 => {
            return Some(format!(
                "splice z{destination}.{element}, p{governor}, {{ z{first}.{element}, z{next}.{element} }}"
            ));
        }
        0x052e_a000 if size == 0 => {
            return Some(format!("revd z{destination}.q, p{governor}/z, z{first}.q"));
        }
        _ => {}
    }
    if word & 0xff3f_fc00 == 0x0538_3800 {
        return Some(format!("rev z{destination}.{element}, z{first}.{element}"));
    }
    if word & 0xff3c_fc00 == 0x0530_3800 && size != 0 {
        let mnemonic = UNPACK[(second & 3) as usize];
        let source_element = ELEMENTS[size - 1];
        return Some(format!(
            "{mnemonic} z{destination}.{element}, z{first}.{source_element}"
        ));
    }
    predicated_reverse(word, size, element, destination, first, governor)
        .or_else(|| predicate_permute(word, element, selector))
}

fn predicated_reverse(
    word: u32,
    size: usize,
    element: char,
    destination: u32,
    first: u32,
    governor: u32,
) -> Option<String> {
    let predication = match word & 0xff3c_e000 {
        0x0524_8000 => 'm',
        0x0524_a000 => 'z',
        _ => return None,
    };
    let mnemonic = match (word >> 16) & 3 {
        0 if size >= 1 => "revb",
        1 if size >= 2 => "revh",
        2 if size == 3 => "revw",
        3 => "rbit",
        _ => return None,
    };
    Some(format!(
        "{mnemonic} z{destination}.{element}, p{governor}/{predication}, z{first}.{element}"
    ))
}

fn predicate_permute(word: u32, element: char, selector: usize) -> Option<String> {
    let destination = word & 15;
    let first = (word >> 5) & 15;
    if word & 0xff30_e210 == 0x0520_4000 {
        let mnemonic = PERMUTATIONS.get(selector)?;
        let second = (word >> 16) & 15;
        return Some(format!(
            "{mnemonic} p{destination}.{element}, p{first}.{element}, p{second}.{element}"
        ));
    }
    match word & 0xff3f_fe10 {
        0x0534_4000 => Some(format!("rev p{destination}.{element}, p{first}.{element}")),
        _ => match word & 0xffff_fe10 {
            0x0530_4000 => Some(format!("punpklo p{destination}.h, p{first}.b")),
            0x0531_4000 => Some(format!("punpkhi p{destination}.h, p{first}.b")),
            _ => None,
        },
    }
}
