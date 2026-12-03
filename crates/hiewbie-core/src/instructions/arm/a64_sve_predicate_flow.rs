//! SVE first-fault, partition break, and extended predicate iteration operations.

use super::a64_extensions::scalar;

const ELEMENTS: [char; 4] = ['b', 'h', 's', 'd'];
const RELATIONS: [&str; 8] = ["ge", "gt", "lt", "le", "hs", "hi", "lo", "ls"];

pub(super) fn decode(word: u32, render: bool) -> Option<Result<String, &'static str>> {
    if word >> 24 != 0x25 {
        return None;
    }
    partition_break(word, render).or_else(|| {
        let destination = word & 15;
        let first = (word >> 5) & 15;
        let element = ELEMENTS[((word >> 22) & 3) as usize];
        let with_text = |text| Some(Ok(text));
        if word == 0x252c_9000 {
            return with_text(if render {
                "setffr".into()
            } else {
                String::new()
            });
        }
        if word & 0xffff_fe1f == 0x2528_9000 {
            return with_text(if render {
                format!("wrffr p{first}.b")
            } else {
                String::new()
            });
        }
        if word & 0xffff_fff0 == 0x2519_f000 {
            return with_text(if render {
                format!("rdffr p{destination}.b")
            } else {
                String::new()
            });
        }
        if word & 0xffbf_fe10 == 0x2518_f000 {
            let mnemonic = if word & (1 << 22) == 0 {
                "rdffr"
            } else {
                "rdffrs"
            };
            return with_text(if render {
                format!("{mnemonic} p{destination}.b, p{first}/z")
            } else {
                String::new()
            });
        }
        if word & 0xff20_c210 == 0x2520_4000 {
            return Some(select_predicate(word, render));
        }
        if word & 0xff20_d010 == 0x2520_4010 {
            return with_text(if render {
                while_range(word, element, false)
            } else {
                String::new()
            });
        }
        if word & 0xff20_f010 == 0x2520_5010 {
            return with_text(if render {
                while_range(word, element, true)
            } else {
                String::new()
            });
        }
        if word & 0xff3f_f810 == 0x2520_7010 {
            return Some(extract_predicate(word, element, render));
        }
        if word & 0xff3f_fff8 == 0x2520_7810 {
            let counter = 8 + (word & 7);
            return with_text(if render {
                format!("ptrue pn{counter}.{element}")
            } else {
                String::new()
            });
        }
        if word & 0xff3f_fa00 == 0x2520_8200 {
            let counter = (word >> 5) & 15;
            let vectors = if word & (1 << 10) == 0 { 2 } else { 4 };
            return with_text(if render {
                format!(
                    "cntp {}, pn{counter}.{element}, vlx{vectors}",
                    scalar('x', word & 31)
                )
            } else {
                String::new()
            });
        }
        None
    })
}

fn partition_break(word: u32, render: bool) -> Option<Result<String, &'static str>> {
    let destination = word & 15;
    let first = (word >> 5) & 15;
    let governor = (word >> 10) & 15;
    let flags = word & (1 << 22) != 0;
    let suffix = if flags { "s" } else { "" };
    let option = word & 16 != 0;
    if word & 0xffb0_c200 == 0x2500_c000 {
        let second = (word >> 16) & 15;
        let position = if option { 'b' } else { 'a' };
        return Some(Ok(if render {
            format!(
                "brkp{position}{suffix} p{destination}.b, p{governor}/z, p{first}.b, p{second}.b"
            )
        } else {
            String::new()
        }));
    }
    let result = match word & 0xff3f_c200 {
        0x2510_4000 => {
            if flags && option {
                return Some(Err(
                    "reserved merging mode for SVE flag-setting partition break",
                ));
            }
            let position = if word & (1 << 23) == 0 { 'a' } else { 'b' };
            let predication = if option { 'm' } else { 'z' };
            render.then(|| {
                format!(
                    "brk{position}{suffix} p{destination}.b, p{governor}/{predication}, p{first}.b"
                )
            })
        }
        0x2518_4000 if word & (1 << 23) == 0 => {
            if option {
                return Some(Err("reserved SVE next-partition break operand bit"));
            }
            render.then(|| {
                format!(
                    "brkn{suffix} p{destination}.b, p{governor}/z, p{first}.b, p{destination}.b"
                )
            })
        }
        _ => return None,
    };
    Some(Ok(result.unwrap_or_default()))
}

fn select_predicate(word: u32, render: bool) -> Result<String, &'static str> {
    // The packed selector stores the size marker below the immediate bits.
    let encoded = ((word >> 19) & 0x18) | ((word >> 18) & 7);
    let size = encoded.trailing_zeros() as usize;
    let Some(element) = ELEMENTS.get(size) else {
        return Err("reserved SVE indexed predicate size selector");
    };
    if !render {
        return Ok(String::new());
    }
    let index = encoded >> (size + 1);
    let index_register = 12 + ((word >> 16) & 3);
    let first = (word >> 10) & 15;
    let second = (word >> 5) & 15;
    let destination = word & 15;
    Ok(format!(
        "psel p{destination}, p{first}, p{second}.{element}[w{index_register}, {index}]"
    ))
}

fn while_range(word: u32, element: char, pair: bool) -> String {
    let variant = if pair { word & 1 } else { (word >> 3) & 1 };
    let relation = RELATIONS[(((word >> 9) & 6) | variant) as usize];
    let first = scalar('x', (word >> 5) & 31);
    let second = scalar('x', (word >> 16) & 31);
    if pair {
        let destination = word & 14;
        format!(
            "while{relation} {{ p{destination}.{element}, p{}.{element} }}, {first}, {second}",
            destination + 1
        )
    } else {
        let destination = 8 + (word & 7);
        let vectors = if word & (1 << 13) == 0 { 2 } else { 4 };
        format!("while{relation} pn{destination}.{element}, {first}, {second}, vlx{vectors}")
    }
}

fn extract_predicate(word: u32, element: char, render: bool) -> Result<String, &'static str> {
    let pair = word & (1 << 10) != 0;
    let index = (word >> 8) & 3;
    if pair && index >= 2 {
        return Err("reserved SVE predicate-pair extract index");
    }
    if !render {
        return Ok(String::new());
    }
    let destination = word & 15;
    let counter = 8 + ((word >> 5) & 7);
    if pair {
        let second = (destination + 1) & 15;
        Ok(format!(
            "pext {{ p{destination}.{element}, p{second}.{element} }}, pn{counter}[{index}]"
        ))
    } else {
        Ok(format!(
            "pext p{destination}.{element}, pn{counter}[{index}]"
        ))
    }
}
