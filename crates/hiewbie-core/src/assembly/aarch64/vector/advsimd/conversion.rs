use super::{Arrangement, scalar_register, shaped_as};
use crate::assembly::aarch64::{AssemblyError, float, is_simd_register, operand_count};
use crate::formats::VirtualAddress;
use float::{FloatFormat, conversion::Conversion};

pub(in crate::assembly::aarch64) fn encode(
    mnemonic: &str,
    operands: &[&str],
    resolve: &mut impl FnMut(&str) -> Option<VirtualAddress>,
) -> Option<Result<u32, AssemblyError>> {
    if let Some((operation, unsigned)) = Conversion::parse(mnemonic) {
        return Some(match operands {
            [rd, rn] => integer(operation, unsigned, rd, rn, None, resolve),
            [rd, rn, fraction] => integer(operation, unsigned, rd, rn, Some(fraction), resolve),
            _ => operand_count(),
        });
    }

    let upper = mnemonic.ends_with('2');
    let base = mnemonic.strip_suffix('2').unwrap_or(mnemonic);
    match (base, operands) {
        ("bfcvt", [rd, rn]) if !upper => Some(scalar_precision(rd, rn, 1, 2, 0x1e63_4000)),
        ("fcvtxn", [rd, rn]) if !upper && !is_simd_register(rd) => {
            Some(scalar_precision(rd, rn, 2, 3, 0x7e61_6800))
        }
        ("fcvtn" | "fcvtl" | "fcvtxn" | "bfcvtn", [rd, rn]) => Some(precision(base, upper, rd, rn)),
        ("fcvtn", [rd, rn, rm]) => Some(fp8_narrow(upper, rd, rn, rm)),
        ("f1cvtl" | "f2cvtl" | "bf1cvtl" | "bf2cvtl", [rd, rn]) => {
            let format = match base {
                "f1cvtl" => 0,
                "f2cvtl" => 1,
                "bf1cvtl" => 2,
                _ => 3,
            };
            Some(fp8_widen(format, upper, rd, rn))
        }
        _ => None,
    }
}

fn integer(
    operation: Conversion,
    unsigned: u32,
    rd: &str,
    rn: &str,
    fraction: Option<&str>,
    resolve: &mut impl FnMut(&str) -> Option<VirtualAddress>,
) -> Result<u32, AssemblyError> {
    let rd = Arrangement::parse(rd)?;
    let rn = rd.matching(rn)?;
    let format = match rd.size {
        1 => FloatFormat::Half,
        2 => FloatFormat::Single,
        3 => FloatFormat::Double,
        _ => {
            return Err(AssemblyError::UnsupportedForm(
                "SIMD integer/FP conversion requires an H, S or D arrangement",
            ));
        }
    };
    let opcode = match fraction {
        Some(fraction) => operation.simd_fixed(format, fraction, resolve)?,
        None => operation.simd_integer(format),
    };
    Ok(opcode | (unsigned << 29) | rd.q() | (rn << 5) | rd.register)
}

fn scalar_precision(
    rd: &str,
    rn: &str,
    destination_size: u32,
    source_size: u32,
    opcode: u32,
) -> Result<u32, AssemblyError> {
    let (rd, rd_size) = scalar_register(rd)?;
    let (rn, rn_size) = scalar_register(rn)?;
    if (rd_size, rn_size) != (destination_size, source_size) {
        return Err(AssemblyError::UnsupportedForm(
            "Scalar precision conversion requires H from S for BFCVT or S from D for FCVTXN",
        ));
    }
    Ok(opcode | (rn << 5) | rd)
}

fn precision(mnemonic: &str, upper: bool, rd: &str, rn: &str) -> Result<u32, AssemblyError> {
    let rd = Arrangement::parse(rd)?;
    let rn = Arrangement::parse(rn)?;
    let (narrow, wide) = if mnemonic == "fcvtl" {
        (&rn, &rd)
    } else {
        (&rd, &rn)
    };
    let opcode = match (mnemonic, narrow.size, wide.size) {
        ("fcvtn", 1, 2) => 0x0e21_6800,
        ("fcvtn", 2, 3) => 0x0e61_6800,
        ("fcvtl", 1, 2) => 0x0e21_7800,
        ("fcvtl", 2, 3) => 0x0e61_7800,
        ("fcvtxn", 2, 3) => 0x2e61_6800,
        ("bfcvtn", 1, 2) => 0x0ea1_6800,
        _ => {
            return Err(AssemblyError::UnsupportedForm(
                "Unsupported SIMD precision conversion widths",
            ));
        }
    };
    // Q selects the half of the narrow register. The wide one always uses 128 bits.
    if wide.q() == 0 || (narrow.q() != 0) != upper {
        return Err(AssemblyError::UnsupportedForm(
            "SIMD precision conversion requires a full wide register and the selected narrow half",
        ));
    }
    Ok(opcode | narrow.q() | (rn.register << 5) | rd.register)
}

fn fp8_widen(format: u32, upper: bool, rd: &str, rn: &str) -> Result<u32, AssemblyError> {
    let rd = shaped_as(rd, 'v', "8h")?;
    let rn = shaped_as(rn, 'v', if upper { "16b" } else { "8b" })?;
    Ok(0x2e21_7800 | (u32::from(upper) << 30) | (format << 22) | (rn << 5) | rd)
}

fn fp8_narrow(upper: bool, rd: &str, rn: &str, rm: &str) -> Result<u32, AssemblyError> {
    let rd = Arrangement::parse(rd)?.bytes()?;
    let rn = Arrangement::parse(rn)?;
    let rm = rn.matching(rm)?;
    let format = match (upper, rd.count, rn.count, rn.size) {
        (false, 8, 4, 1) | (false, 16, 8, 1) => 1 << 22,
        (false, 8, 4, 2) | (true, 16, 4, 2) => 0,
        _ => {
            return Err(AssemblyError::UnsupportedForm(
                "Unsupported FP8 narrowing arrangement for FCVTN or FCVTN2",
            ));
        }
    };
    Ok(0x0e00_f400 | rd.q() | format | (rm << 16) | (rn.register << 5) | rd.register)
}
