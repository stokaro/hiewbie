use super::{Arrangement, scalar_register};
use crate::assembly::aarch64::{AssemblyError, operand_count, unsigned};
use crate::formats::VirtualAddress;

pub(in crate::assembly::aarch64) fn encode(
    mnemonic: &str,
    operands: &[&str],
    resolve: &mut impl FnMut(&str) -> Option<VirtualAddress>,
) -> Result<u32, AssemblyError> {
    let ([rd, immediate] | [rd, immediate, _]) = operands else {
        return operand_count();
    };
    if !immediate.starts_with('#') {
        return Err(AssemblyError::Syntax("Expected a #SIMD immediate"));
    }
    let shift = operands.get(2).copied();
    if mnemonic == "movi" && shift.is_none() && rd.starts_with(['d', 'D']) {
        let (rd, _) = scalar_register(rd)?;
        return byte_mask(rd, 0, unsigned(immediate, 64, resolve)?);
    }

    let rd = Arrangement::parse(rd)?;
    if mnemonic == "movi" && shift.is_none() && rd.size == 3 {
        return byte_mask(rd.register, rd.q(), unsigned(immediate, 64, resolve)?);
    }
    let inverted = u32::from(matches!(mnemonic, "mvni" | "bic"));
    let logical = u32::from(matches!(mnemonic, "orr" | "bic"));
    let cmode = match (rd.size, shift) {
        (0, None) if mnemonic == "movi" => 14,
        (1 | 2, _) => {
            let (kind, amount) = parse_shift(shift, resolve)?;
            match (rd.size, kind, amount) {
                (1, Shift::Lsl, 0 | 8) => 8 + (amount / 4) + logical,
                (2, Shift::Lsl, 0 | 8 | 16 | 24) => (amount / 4) + logical,
                (2, Shift::Msl, 8 | 16) if logical == 0 => 11 + amount / 8,
                _ => {
                    return Err(AssemblyError::UnsupportedForm(
                        "Invalid SIMD immediate shift",
                    ));
                }
            }
        }
        _ => {
            return Err(AssemblyError::UnsupportedForm(
                "Unsupported arrangement or shift for a SIMD modified immediate",
            ));
        }
    };
    let immediate = unsigned(immediate, 8, resolve)? as u32;
    Ok(0x0f00_0400
        | rd.q()
        | (inverted << 29)
        | (cmode << 12)
        | immediate_bits(immediate)
        | rd.register)
}

enum Shift {
    Lsl,
    Msl,
}

fn parse_shift(
    shift: Option<&str>,
    resolve: &mut impl FnMut(&str) -> Option<VirtualAddress>,
) -> Result<(Shift, u32), AssemblyError> {
    let Some(shift) = shift else {
        return Ok((Shift::Lsl, 0));
    };
    let (kind, amount) = shift
        .split_once(char::is_whitespace)
        .and_then(|(kind, amount)| amount.trim().strip_prefix('#').map(|amount| (kind, amount)))
        .ok_or(AssemblyError::Syntax("Expected LSL #amount or MSL #amount"))?;
    let kind = if kind.eq_ignore_ascii_case("lsl") {
        Shift::Lsl
    } else if kind.eq_ignore_ascii_case("msl") {
        Shift::Msl
    } else {
        return Err(AssemblyError::Syntax("Expected LSL or MSL"));
    };
    // Decode and the architectural syntax express the shift keyword's count
    // in decimal. Explicit radices and expressions use the normal parser.
    let amount = if !amount.is_empty() && amount.bytes().all(|byte| byte.is_ascii_digit()) {
        amount
            .parse::<u32>()
            .map_err(|_| AssemblyError::OutOfRange("SIMD immediate shift is out of range"))?
    } else {
        unsigned(amount, 5, resolve)? as u32
    };
    Ok((kind, amount))
}

fn byte_mask(register: u32, q: u32, mask: u64) -> Result<u32, AssemblyError> {
    let mut bits = 0;
    for (index, byte) in mask.to_le_bytes().into_iter().enumerate() {
        match byte {
            0 => (),
            0xff => bits |= 1 << index,
            _ => {
                return Err(AssemblyError::UnsupportedForm(
                    "MOVI byte mask requires each byte to be 0x00 or 0xff",
                ));
            }
        }
    }
    Ok(0x2f00_e400 | q | immediate_bits(bits) | register)
}

pub(super) fn immediate_bits(imm8: u32) -> u32 {
    ((imm8 & 0xe0) << 11) | ((imm8 & 31) << 5)
}
