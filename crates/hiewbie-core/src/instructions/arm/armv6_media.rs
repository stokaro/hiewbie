//! A32 media decoding and architectural operand checks.

use std::fmt::Write;

use yaxpeax_arm::armv7::ConditionCode;

use super::{TextBuffer, condition_from_bits};

pub(super) const REGISTERS: [&str; 15] = [
    "r0", "r1", "r2", "r3", "r4", "r5", "r6", "r7", "r8", "r9", "r10", "r11", "r12", "sp", "lr",
];

pub(super) fn is_rbit(word: u32) -> bool {
    word & 0x0fff_0ff0 == 0x06ff_0f30
}

// DDI 0406C.d, table A5-21 and the A1 bit-field encodings.
pub(super) fn bit_field_mnemonic(word: u32) -> Option<&'static str> {
    match word & 0x0fe0_0070 {
        0x07c0_0010 if word & 15 == 15 => Some("bfc"),
        0x07c0_0010 => Some("bfi"),
        0x07a0_0050 => Some("sbfx"),
        0x07e0_0050 => Some("ubfx"),
        _ => None,
    }
}

pub(super) fn decode(word: u32) -> Option<Result<String, &'static str>> {
    // The all-ones condition belongs to a different A32 encoding space.
    let condition = (word >> 28) as u8;
    if condition == 0xf {
        return None;
    }
    if let Some(reason) = scalar_encoding_problem(word).or_else(|| packing_encoding_problem(word)) {
        return Some(Err(reason));
    }
    let condition = condition_from_bits(condition);
    decode_extend(word, condition)
        .or_else(|| decode_pack_saturate(word, condition))
        .or_else(|| decode_parallel(word, condition))
        .or_else(|| decode_multiply(word, condition))
        .or_else(|| decode_bit_field(word, condition))
}

fn decode_bit_field(word: u32, condition: ConditionCode) -> Option<Result<String, &'static str>> {
    let mnemonic = bit_field_mnemonic(word)?;
    let low = (word >> 7) & 31;
    let field = (word >> 16) & 31;
    let width = if matches!(mnemonic, "sbfx" | "ubfx") {
        (low + field < 32).then_some(field + 1)
    } else {
        field.checked_sub(low).map(|difference| difference + 1)
    };
    let Some(width) = width else {
        return Some(Err("invalid A32 bit-field range"));
    };

    Some(if mnemonic == "bfc" {
        registers(word, [12]).map(|[rd]| format!("bfc{condition} {rd}, 0x{low:x}, 0x{width:x}"))
    } else {
        registers(word, [12, 0])
            .map(|[rd, rn]| format!("{mnemonic}{condition} {rd}, {rn}, 0x{low:x}, 0x{width:x}"))
    })
}

// DDI 0406C.d, table A5-8 and the A1 encoding for CLZ.
fn scalar_encoding_problem(word: u32) -> Option<&'static str> {
    let destination = (word >> 12) & 15;
    let source = word & 15;
    if word & 0x0ff0_00f0 == 0x0160_0010 {
        return (word & 0x000f_0f00 != 0x000f_0f00 || destination == 15 || source == 15)
            .then_some("invalid A32 CLZ register or fixed fields");
    }
    if word & 0x0f90_00f0 == 0x0100_0050 {
        return (word & 0x0f00 != 0 || [destination, source, (word >> 16) & 15].contains(&15))
            .then_some("invalid A32 saturating arithmetic register or fixed field");
    }
    None
}

// DDI 0406C.d, table A5-19. Immediate shift and saturation fields are not
// part of the selector and can use each of their encoded values.
fn packing_encoding_problem(word: u32) -> Option<&'static str> {
    if word & 0x0f80_0010 != 0x0680_0010 {
        return None;
    }
    let opcode = (word >> 20) & 7;
    let operation = (word >> 5) & 7;
    let fixed_fields_valid = match (opcode, operation) {
        (0 | 2 | 3 | 6 | 7, 0 | 2 | 4 | 6) => return None, // PKH, SSAT, USAT
        (0 | 2 | 3 | 4 | 6 | 7, 3) => word & 0x0300 == 0,  // Extend and add or extend
        (0, 5) | (2 | 6, 1) => word & 0x0f00 == 0x0f00,    // SEL, SSAT16, USAT16
        (3 | 7, 1 | 5) => word & 0x000f_0f00 == 0x000f_0f00, // REV, REV16, RBIT, REVSH
        _ => return Some("unallocated A32 packing or reversal selector"),
    };
    (!fixed_fields_valid).then_some("invalid A32 packing or reversal fixed fields")
}

fn decode_extend(word: u32, condition: ConditionCode) -> Option<Result<String, &'static str>> {
    let reverse = match word & 0x0fff_0ff0 {
        0x06bf_0f30 => Some("rev"),
        0x06bf_0fb0 => Some("rev16"),
        0x06ff_0fb0 => Some("revsh"),
        _ if is_rbit(word) => Some("rbit"),
        _ => None,
    };
    let (mnemonic, add_register, rotate) = if let Some(reverse) = reverse {
        (reverse, None, 0)
    } else {
        let (plain, add) = match word & 0x0ff0_03f0 {
            0x0680_0070 => ("sxtb16", "sxtab16"),
            0x06a0_0070 => ("sxtb", "sxtab"),
            0x06b0_0070 => ("sxth", "sxtah"),
            0x06c0_0070 => ("uxtb16", "uxtab16"),
            0x06e0_0070 => ("uxtb", "uxtab"),
            0x06f0_0070 => ("uxth", "uxtah"),
            _ => return None,
        };
        let rn = ((word >> 16) & 0xf) as u8;
        let (name, register) = if rn == 15 {
            (plain, None)
        } else {
            (add, Some(REGISTERS[usize::from(rn)]))
        };
        (name, register, ((word >> 10) & 3) * 8)
    };
    let rd = ((word >> 12) & 0xf) as u8;
    let rm = (word & 0xf) as u8;
    if rd == 15 || rm == 15 {
        return Some(Err(INVALID_REGISTER));
    }
    let mut text = TextBuffer::new();
    let _ = write!(
        text,
        "{mnemonic}{condition} {}, ",
        REGISTERS[usize::from(rd)]
    );
    if let Some(register) = add_register {
        let _ = write!(text, "{register}, ");
    }
    text.append(REGISTERS[usize::from(rm)]);
    if rotate != 0 {
        let _ = write!(text, ", ror 0x{rotate:x}");
    }
    Some(Ok(text.finish()))
}

const INVALID_REGISTER: &str = "invalid ARM media instruction register";

fn registers<const N: usize>(
    word: u32,
    shifts: [u32; N],
) -> Result<[&'static str; N], &'static str> {
    let mut names = [""; N];
    for (name, shift) in names.iter_mut().zip(shifts) {
        *name = *REGISTERS
            .get(((word >> shift) & 0xf) as usize)
            .ok_or(INVALID_REGISTER)?;
    }
    Ok(names)
}

fn decode_pack_saturate(
    word: u32,
    condition: ConditionCode,
) -> Option<Result<String, &'static str>> {
    let shifted = word & 0x40 != 0;
    let shift = (word >> 7) & 0x1f;
    if word & 0x0ff0_0030 == 0x0680_0010 {
        let name = if shifted { "pkhtb" } else { "pkhbt" };
        return Some(registers(word, [12, 16, 0]).map(|[rd, rn, rm]| {
            let text = format!("{name}{condition} {rd}, {rn}, {rm}");
            append_shift(text, shifted, shift)
        }));
    }
    if word & 0x0ff0_0ff0 == 0x0680_0fb0 {
        return Some(
            registers(word, [12, 16, 0])
                .map(|[rd, rn, rm]| format!("sel{condition} {rd}, {rn}, {rm}")),
        );
    }

    let halfwords = word & 0x0fb0_0ff0 == 0x06a0_0f30;
    if !halfwords && word & 0x0fa0_0030 != 0x06a0_0010 {
        return None;
    }
    let signed = word & 0x0040_0000 == 0;
    let (name, width_mask) = match (signed, halfwords) {
        (true, false) => ("ssat", 0x1f),
        (true, true) => ("ssat16", 0xf),
        (false, false) => ("usat", 0x1f),
        (false, true) => ("usat16", 0xf),
    };
    let width = ((word >> 16) & width_mask) + u32::from(signed);
    Some(registers(word, [12, 0]).map(|[rd, rn]| {
        let text = format!("{name}{condition} {rd}, 0x{width:x}, {rn}");
        if halfwords {
            text
        } else {
            append_shift(text, shifted, shift)
        }
    }))
}

fn append_shift(mut text: String, arithmetic: bool, amount: u32) -> String {
    match (arithmetic, amount) {
        (true, 0) => text.push_str(", asr 0x20"),
        (true, amount) => {
            let _ = write!(text, ", asr 0x{amount:x}");
        }
        (false, 0) => {}
        (false, amount) => {
            let _ = write!(text, ", lsl 0x{amount:x}");
        }
    }
    text
}

fn decode_parallel(word: u32, condition: ConditionCode) -> Option<Result<String, &'static str>> {
    if word & 0x0f80_0010 != 0x0600_0010 {
        return None;
    }
    if word & 0x0f00 != 0x0f00 {
        return Some(Err("invalid A32 parallel arithmetic fixed field"));
    }
    let group = match (word >> 20) & 7 {
        1 => "s",
        2 => "q",
        3 => "sh",
        5 => "u",
        6 => "uq",
        7 => "uh",
        _ => return Some(Err("unallocated A32 parallel arithmetic group")),
    };
    let lane = match (word >> 5) & 7 {
        0 => "add16",
        1 => "asx",
        2 => "sax",
        3 => "sub16",
        4 => "add8",
        7 => "sub8",
        _ => return Some(Err("unallocated A32 parallel arithmetic operation")),
    };
    Some(
        registers(word, [12, 16, 0])
            .map(|[rd, rn, rm]| format!("{group}{lane}{condition} {rd}, {rn}, {rm}")),
    )
}

fn decode_multiply(word: u32, condition: ConditionCode) -> Option<Result<String, &'static str>> {
    let accumulator = ((word >> 12) & 0xf) as usize;
    let alias = accumulator == 15;
    let subtract = word & 0x40 != 0;
    let modified = word & 0x20 != 0;
    let (name, modifier) = match word & 0x0ff0_0090 {
        0x0700_0010 => {
            let name = match (subtract, alias) {
                (false, false) => "smlad",
                (false, true) => "smuad",
                (true, false) => "smlsd",
                (true, true) => "smusd",
            };
            (name, if modified { "x" } else { "" })
        }
        0x0740_0010 => {
            let name = if subtract { "smlsld" } else { "smlald" };
            let modifier = if modified { "x" } else { "" };
            return Some(
                registers(word, [12, 16, 0, 8]).and_then(|[lo, hi, rn, rm]| {
                    if lo == hi {
                        return Err(INVALID_REGISTER);
                    }
                    Ok(format!(
                        "{name}{modifier}{condition} {lo}, {hi}, {rn}, {rm}"
                    ))
                }),
            );
        }
        _ => {
            let name = match word & 0x0ff0_00d0 {
                0x0750_0010 if alias => "smmul",
                0x0750_0010 => "smmla",
                0x0750_00d0 if alias => return Some(Err(INVALID_REGISTER)),
                0x0750_00d0 => "smmls",
                _ if word & 0x0ff0_00f0 == 0x0780_0010 => {
                    if alias {
                        "usad8"
                    } else {
                        "usada8"
                    }
                }
                _ => return None,
            };
            (name, if modified { "r" } else { "" })
        }
    };
    Some(registers(word, [16, 0, 8]).map(|[rd, rn, rm]| {
        let mut text = format!("{name}{modifier}{condition} {rd}, {rn}, {rm}");
        if let Some(register) = REGISTERS.get(accumulator) {
            let _ = write!(text, ", {register}");
        }
        text
    }))
}
