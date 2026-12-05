use super::{AssemblyError, Gpr, gpr, operand_count, unsigned};
use crate::formats::VirtualAddress;

const SIGNED: u32 = 0x1300_0000;
const MERGE: u32 = 0x3300_0000;
const UNSIGNED: u32 = 0x5300_0000;

pub(super) fn encode(
    mnemonic: &str,
    operands: &[&str],
    resolve: &mut impl FnMut(&str) -> Option<VirtualAddress>,
) -> Result<u32, AssemblyError> {
    let [rd, tail @ ..] = operands else {
        return operand_count();
    };
    let rd = gpr(rd)?.plain()?;
    let width = rd.width();
    match (mnemonic, tail) {
        ("sbfm" | "bfm" | "ubfm", [rn, immr, imms]) => {
            let rn = rd.matching_data_index(rn)?;
            let immr = unsigned(immr, 6, resolve)? as u32;
            let imms = unsigned(imms, 6, resolve)? as u32;
            if immr >= width || imms >= width {
                return Err(AssemblyError::OutOfRange(
                    "Bitfield immediate exceeds the register width",
                ));
            }
            let base = match mnemonic {
                "sbfm" => SIGNED,
                "bfm" => MERGE,
                _ => UNSIGNED,
            };
            Ok(word(base, rd, rn, immr, imms))
        }
        ("extr", [rn, rm, lsb]) => {
            let rn = rd.matching_data_index(rn)?;
            let rm = rd.matching_data_index(rm)?;
            let lsb = unsigned(lsb, 6, resolve)? as u32;
            if lsb >= width {
                return Err(AssemblyError::OutOfRange(
                    "EXTR shift exceeds the register width",
                ));
            }
            Ok(extract_word(rd, rn, rm, lsb))
        }
        ("sxtb" | "sxth" | "sxtw" | "uxtb" | "uxth" | "uxtw", [rn]) => extend(mnemonic, rd, rn),
        ("bfc", [lsb, size]) => alias_word(mnemonic, rd, 31, lsb, size, resolve),
        ("bfi" | "bfxil" | "sbfiz" | "ubfiz" | "sbfx" | "ubfx", [rn, lsb, size]) => {
            let rn = rd.matching_data_index(rn)?;
            alias_word(mnemonic, rd, rn, lsb, size, resolve)
        }
        _ => operand_count(),
    }
}

fn alias_word(
    mnemonic: &str,
    rd: Gpr,
    rn: u32,
    lsb: &str,
    size: &str,
    resolve: &mut impl FnMut(&str) -> Option<VirtualAddress>,
) -> Result<u32, AssemblyError> {
    let lsb = unsigned(lsb, 6, resolve)? as u32;
    let size = unsigned(size, 7, resolve)? as u32;
    let width = rd.width();
    if size == 0 || lsb + size > width {
        return Err(AssemblyError::OutOfRange(
            "Bitfield must have a positive width and fit the register",
        ));
    }
    let (base, insert) = match mnemonic {
        "bfc" | "bfi" => (MERGE, true),
        "bfxil" => (MERGE, false),
        "sbfiz" => (SIGNED, true),
        "ubfiz" => (UNSIGNED, true),
        "sbfx" => (SIGNED, false),
        "ubfx" => (UNSIGNED, false),
        _ => unreachable!(),
    };
    let (immr, imms) = if insert {
        ((width - lsb) % width, size - 1)
    } else {
        (lsb, lsb + size - 1)
    };
    Ok(word(base, rd, rn, immr, imms))
}

fn extend(mnemonic: &str, rd: Gpr, rn: &str) -> Result<u32, AssemblyError> {
    let rn = gpr(rn)?.plain()?;
    if rn.wide {
        return Err(AssemblyError::UnsupportedForm(
            "Extension aliases require a W source register",
        ));
    }
    let imms = match mnemonic {
        "sxtb" => 7,
        "sxth" => 15,
        "uxtb" if !rd.wide => 7,
        "uxth" if !rd.wide => 15,
        "sxtw" | "uxtw" if rd.wide => 31,
        _ => {
            return Err(AssemblyError::UnsupportedForm(
                "This extension alias does not accept the selected destination width",
            ));
        }
    };
    let base = if mnemonic.starts_with('s') {
        SIGNED
    } else {
        UNSIGNED
    };
    Ok(word(base, rd, rn.index, 0, imms))
}

pub(super) fn word(base: u32, rd: Gpr, rn: u32, immr: u32, imms: u32) -> u32 {
    base | rd.sf() | (u32::from(rd.wide) << 22) | (immr << 16) | (imms << 10) | (rn << 5) | rd.index
}

pub(super) fn extract_word(rd: Gpr, rn: u32, rm: u32, lsb: u32) -> u32 {
    0x1380_0000
        | rd.sf()
        | (u32::from(rd.wide) << 22)
        | (rm << 16)
        | (lsb << 10)
        | (rn << 5)
        | rd.index
}
