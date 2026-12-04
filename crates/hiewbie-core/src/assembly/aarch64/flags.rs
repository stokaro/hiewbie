use super::{AssemblyError, condition, gpr, operand_count, unsigned};
use crate::formats::VirtualAddress;

pub(super) fn carry(mnemonic: &str, operands: &[&str]) -> Result<u32, AssemblyError> {
    let alias = matches!(mnemonic, "ngc" | "ngcs");
    let (rd, rn, rm) = match operands {
        [rd, rn, rm] if !alias => (rd, Some(rn), rm),
        [rd, rm] if alias => (rd, None, rm),
        _ => return operand_count(),
    };
    let rd = gpr(rd)?.plain()?;
    let rn = rn.map_or(Ok(31), |rn| rd.matching_data_index(rn))?;
    let rm = rd.matching_data_index(rm)?;
    let subtract = matches!(mnemonic, "sbc" | "sbcs" | "ngc" | "ngcs");
    let set_flags = mnemonic.ends_with('s');
    Ok(0x1a00_0000
        | rd.sf()
        | (u32::from(subtract) << 30)
        | (u32::from(set_flags) << 29)
        | (rm << 16)
        | (rn << 5)
        | rd.index)
}

pub(super) fn select(mnemonic: &str, operands: &[&str]) -> Result<u32, AssemblyError> {
    let [rd, tail @ ..] = operands else {
        return operand_count();
    };
    let rd = gpr(rd)?.plain()?;
    let (rn, rm, cond) = match (mnemonic, tail) {
        ("csel" | "csinc" | "csinv" | "csneg", [rn, rm, cond]) => (
            rd.matching_data_index(rn)?,
            rd.matching_data_index(rm)?,
            condition_field(cond, false)?,
        ),
        ("cinc" | "cinv" | "cneg", [rn, cond]) => {
            let index = rd.matching_data_index(rn)?;
            (index, index, condition_field(cond, true)?)
        }
        ("cset" | "csetm", [cond]) => (31, 31, condition_field(cond, true)?),
        _ => return operand_count(),
    };
    let base = match mnemonic {
        "csel" => 0x1a80_0000,
        "csinc" | "cinc" | "cset" => 0x1a80_0400,
        "csinv" | "cinv" | "csetm" => 0x5a80_0000,
        "csneg" | "cneg" => 0x5a80_0400,
        _ => unreachable!(),
    };
    Ok(base | rd.sf() | (rm << 16) | (cond << 12) | (rn << 5) | rd.index)
}

pub(super) fn compare(
    mnemonic: &str,
    operands: &[&str],
    resolve: &mut impl FnMut(&str) -> Option<VirtualAddress>,
) -> Result<u32, AssemblyError> {
    let [rn, rhs, nzcv, cond] = operands else {
        return operand_count();
    };
    let rn = gpr(rn)?.plain()?;
    let (rhs, immediate) = if rhs.starts_with('#') {
        (unsigned(rhs, 5, resolve)? as u32, 1 << 11)
    } else {
        (rn.matching_data_index(rhs)?, 0)
    };
    let nzcv = unsigned(nzcv, 4, resolve)? as u32;
    let cond = condition_field(cond, false)?;
    let base = if mnemonic == "ccmp" {
        0x7a40_0000
    } else {
        0x3a40_0000
    };
    Ok(base | rn.sf() | (rhs << 16) | (cond << 12) | immediate | (rn.index << 5) | nzcv)
}

fn condition_field(text: &str, invert: bool) -> Result<u32, AssemblyError> {
    let cond = condition(text).ok_or(AssemblyError::Syntax("Unknown AArch64 condition"))?;
    if invert && cond >= 14 {
        return Err(AssemblyError::UnsupportedForm(
            "Conditional select aliases cannot invert AL or NV",
        ));
    }
    Ok(cond ^ u32::from(invert))
}
