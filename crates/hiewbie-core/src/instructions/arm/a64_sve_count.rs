//! SVE element counting and adjustments based on element or predicate counts.

use std::fmt::Write;

use super::{a64_extensions::scalar, a64_sve_predicate::predicate_pattern};

const ELEMENTS: [char; 4] = ['b', 'h', 's', 'd'];
const SIZE_SUFFIX: [char; 4] = ['b', 'h', 'w', 'd'];
const ADJUST: [&str; 2] = ["inc", "dec"];
const SATURATE: [&str; 4] = ["sqinc", "uqinc", "sqdec", "uqdec"];

#[derive(Clone, Copy)]
enum Target {
    Vector,
    Register64,
    Register32,
    SignExtended32,
}

impl Target {
    fn saturating_register(wide: bool, unsigned: bool) -> Self {
        match (wide, unsigned) {
            (true, _) => Self::Register64,
            (false, true) => Self::Register32,
            (false, false) => Self::SignExtended32,
        }
    }

    fn operands(self, index: u32, element: char) -> (String, Option<String>) {
        match self {
            Self::Vector => (format!("z{index}.{element}"), None),
            Self::Register64 => (scalar('x', index), None),
            Self::Register32 => (scalar('w', index), None),
            Self::SignExtended32 => (scalar('x', index), Some(scalar('w', index))),
        }
    }
}

pub(super) fn decode(word: u32, render: bool) -> Option<Result<String, &'static str>> {
    if word & 0xff20_c000 == 0x0420_c000 {
        Some(element_count(word, render))
    } else if word & 0xff38_f000 == 0x2528_8000 {
        Some(predicate_count(word, render))
    } else {
        None
    }
}

fn element_count(word: u32, render: bool) -> Result<String, &'static str> {
    let size = ((word >> 22) & 3) as usize;
    let wide = word & (1 << 20) != 0;
    let operation = (word >> 11) & 7;
    let selection = ((word >> 10) & 3) as usize;
    let direction = selection & 1;
    let (mnemonic, target) = match (wide, operation, direction) {
        (false, 0..=1, _) if size != 0 => (SATURATE[selection], Target::Vector),
        (true, 0, _) if size != 0 => (ADJUST[direction], Target::Vector),
        (false, 4, 0) => ("cnt", Target::Register64),
        (true, 4, _) => (ADJUST[direction], Target::Register64),
        (_, 6..=7, _) => (
            SATURATE[selection],
            Target::saturating_register(wide, direction != 0),
        ),
        _ => return Err("reserved SVE element-count selector"),
    };
    if !render {
        return Ok(String::new());
    }
    let (destination, source) = target.operands(word & 31, ELEMENTS[size]);
    let suffix = SIZE_SUFFIX[size];
    let mut text = format!("{mnemonic}{suffix} {destination}");
    if let Some(source) = source {
        let _ = write!(text, ", {source}");
    }
    let pattern = (word >> 5) & 31;
    let multiplier = ((word >> 16) & 15) + 1;
    if pattern != 31 || multiplier != 1 {
        let _ = write!(text, ", {}", predicate_pattern(pattern));
    }
    if multiplier != 1 {
        let _ = write!(text, ", mul #{multiplier}");
    }
    Ok(text)
}

fn predicate_count(word: u32, render: bool) -> Result<String, &'static str> {
    let size = ((word >> 22) & 3) as usize;
    let scalar_form = word & (1 << 11) != 0;
    let selector = (word >> 9) & 3;
    let kind = ((word >> 16) & 7) as usize;
    let (mnemonic, target) = match (kind, scalar_form, selector) {
        (0..=3, false, 0) if size != 0 => (SATURATE[kind], Target::Vector),
        (0..=3, true, 0 | 2) => (
            SATURATE[kind],
            Target::saturating_register(selector == 2, kind & 1 != 0),
        ),
        (4..=5, false, 0) if size != 0 => (ADJUST[kind & 1], Target::Vector),
        (4..=5, true, 0) => (ADJUST[kind & 1], Target::Register64),
        _ => return Err("reserved SVE predicate-count selector"),
    };
    if !render {
        return Ok(String::new());
    }
    let element = ELEMENTS[size];
    let (destination, source) = target.operands(word & 31, element);
    let predicate = (word >> 5) & 15;
    let mut text = format!("{mnemonic}p {destination}, p{predicate}.{element}");
    if let Some(source) = source {
        let _ = write!(text, ", {source}");
    }
    Ok(text)
}
