//! Predicated comparisons and horizontal reductions in the SVE encoding space.

const ELEMENTS: [char; 4] = ['b', 'h', 's', 'd'];
const RESERVED_COMPARE: &str = "reserved AArch64 SVE comparison encoding";
const RESERVED_REDUCTION: &str = "reserved AArch64 SVE reduction encoding";
const RESERVED_HISTOGRAM: &str = "reserved AArch64 SVE2 histogram element width";

enum CompareOperand {
    Vector(char),
    Immediate(i64),
    FloatZero,
}

pub(super) fn decode(word: u32, render: bool) -> Option<Result<String, &'static str>> {
    match word >> 24 {
        0x24 | 0x25 => compare(word, render),
        0x45 => compare(word, render).or_else(|| histogram(word, render)),
        0x65 => compare(word, render).or_else(|| reduce(word, render)),
        0x04 => reduce(word, render),
        _ => None,
    }
}

fn compare(word: u32, render: bool) -> Option<Result<String, &'static str>> {
    let size = ((word >> 22) & 3) as usize;
    let element = ELEMENTS[size];
    let operation = ((word >> 13) & 7) as usize;
    let condition = ((word >> 4) & 1) as usize;
    let pair = |names: [&'static str; 2]| names[condition];
    let (mnemonic, operand) = match word & 0xff20_0000 {
        0x2400_0000 => {
            let (names, wide) = match operation {
                0 => (["cmphs", "cmphi"], false),
                1 => (["cmpeq", "cmpne"], true),
                2 => (["cmpge", "cmpgt"], true),
                3 => (["cmplt", "cmple"], true),
                4 => (["cmpge", "cmpgt"], false),
                5 => (["cmpeq", "cmpne"], false),
                6 => (["cmphs", "cmphi"], true),
                _ => (["cmplo", "cmpls"], true),
            };
            if wide && size == 3 {
                return Some(Err(RESERVED_COMPARE));
            }
            (
                pair(names),
                CompareOperand::Vector(if wide { 'd' } else { element }),
            )
        }
        0x2420_0000 => {
            let names = if word & (1 << 13) == 0 {
                ["cmphs", "cmphi"]
            } else {
                ["cmplo", "cmpls"]
            };
            (
                pair(names),
                CompareOperand::Immediate(i64::from((word >> 14) & 127)),
            )
        }
        0x2500_0000 => {
            let names = match operation {
                0 => ["cmpge", "cmpgt"],
                1 => ["cmplt", "cmple"],
                4 => ["cmpeq", "cmpne"],
                _ => return None,
            };
            let immediate = super::sign_extend((word >> 16) & 31, 5);
            (pair(names), CompareOperand::Immediate(immediate))
        }
        0x4520_0000 if operation == 4 => {
            if size > 1 {
                return Some(Err(RESERVED_COMPARE));
            }
            (pair(["match", "nmatch"]), CompareOperand::Vector(element))
        }
        _ if word & 0xff20_4000 == 0x6500_4000 => {
            let mnemonic = match (operation, condition) {
                (2, _) => pair(["fcmge", "fcmgt"]),
                (3, _) => pair(["fcmeq", "fcmne"]),
                (6, _) => pair(["fcmuo", "facge"]),
                (7, 1) => "facgt",
                _ => return Some(Err(RESERVED_COMPARE)),
            };
            if size == 0 {
                return Some(Err(RESERVED_COMPARE));
            }
            (mnemonic, CompareOperand::Vector(element))
        }
        _ if word & 0xff38_e000 == 0x6510_2000 => {
            let mnemonic = match ((word >> 16) & 7, condition) {
                (0, _) => pair(["fcmge", "fcmgt"]),
                (1, _) => pair(["fcmlt", "fcmle"]),
                (2, 0) => "fcmeq",
                (3, 0) => "fcmne",
                _ => return Some(Err(RESERVED_COMPARE)),
            };
            if size == 0 {
                return Some(Err(RESERVED_COMPARE));
            }
            (mnemonic, CompareOperand::FloatZero)
        }
        _ => return None,
    };
    if !render {
        return Some(Ok(String::new()));
    }

    let pg = (word >> 10) & 7;
    let zn = (word >> 5) & 31;
    let pd = word & 15;
    let tail = match operand {
        CompareOperand::Vector(element) => format!("z{}.{element}", (word >> 16) & 31),
        CompareOperand::Immediate(value) if value < 0 => format!("#-{:#x}", value.unsigned_abs()),
        CompareOperand::Immediate(value) => format!("#{value:#x}"),
        CompareOperand::FloatZero => "#0.0".to_owned(),
    };
    Some(Ok(format!(
        "{mnemonic} p{pd}.{element}, p{pg}/z, z{zn}.{element}, {tail}"
    )))
}

fn histogram(word: u32, render: bool) -> Option<Result<String, &'static str>> {
    let size = ((word >> 22) & 3) as usize;
    let predicated = if word & 0xff20_e000 == 0x4520_c000 {
        if size < 2 {
            return Some(Err(RESERVED_HISTOGRAM));
        }
        true
    } else if word & 0xff20_fc00 == 0x4520_a000 {
        if size != 0 {
            return Some(Err(RESERVED_HISTOGRAM));
        }
        false
    } else {
        return None;
    };
    if !render {
        return Some(Ok(String::new()));
    }

    let element = ELEMENTS[size];
    let zd = word & 31;
    let zn = (word >> 5) & 31;
    let zm = (word >> 16) & 31;
    let text = if predicated {
        let pg = (word >> 10) & 7;
        format!("histcnt z{zd}.{element}, p{pg}/z, z{zn}.{element}, z{zm}.{element}")
    } else {
        format!("histseg z{zd}.b, z{zn}.b, z{zm}.b")
    };
    Some(Ok(text))
}

fn reduce(word: u32, render: bool) -> Option<Result<String, &'static str>> {
    let size = ((word >> 22) & 3) as usize;
    let element = ELEMENTS[size];
    let operation = (word >> 16) & 31;
    // The integer min/max and bitwise families retain the input width.
    // A widening sum always returns a D register.
    let (mnemonic, destination, quadword, accumulating) = match word & 0xff20_e000 {
        0x0400_2000 => {
            let mnemonic = match operation {
                0 if size != 3 => "saddv",
                1 => "uaddv",
                5 => "addqv",
                8 => "smaxv",
                9 => "umaxv",
                10 => "sminv",
                11 => "uminv",
                12 => "smaxqv",
                13 => "umaxqv",
                14 => "sminqv",
                15 => "uminqv",
                24 => "orv",
                25 => "eorv",
                26 => "andv",
                28 => "orqv",
                29 => "eorqv",
                30 => "andqv",
                16..=23 => return None, // Neighboring constructive prefix group.
                _ => return Some(Err(RESERVED_REDUCTION)),
            };
            let destination = if operation <= 1 { 'd' } else { element };
            let quadword = matches!(operation, 5 | 12..=15 | 28..=30);
            (mnemonic, destination, quadword, false)
        }
        0x6500_2000 => {
            let mnemonic = match operation {
                0 => "faddv",
                4 => "fmaxnmv",
                5 => "fminnmv",
                6 => "fmaxv",
                7 => "fminv",
                24 => "fadda",
                1..=3 | 25..=31 => return Some(Err(RESERVED_REDUCTION)),
                _ => return None,
            };
            if size == 0 {
                return Some(Err(RESERVED_REDUCTION));
            }
            (mnemonic, element, false, operation == 24)
        }
        _ => return None,
    };
    if !render {
        return Some(Ok(String::new()));
    }

    let rd = word & 31;
    let pg = (word >> 10) & 7;
    let zn = (word >> 5) & 31;
    let text = if quadword {
        let lanes = 16 >> size;
        format!("{mnemonic} v{rd}.{lanes}{element}, p{pg}, z{zn}.{element}")
    } else if accumulating {
        format!("{mnemonic} {destination}{rd}, p{pg}, {destination}{rd}, z{zn}.{element}")
    } else {
        format!("{mnemonic} {destination}{rd}, p{pg}, z{zn}.{element}")
    };
    Some(Ok(text))
}
