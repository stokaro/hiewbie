use super::{AssemblyError, condition, reg_index, unsigned};
use crate::formats::VirtualAddress;

pub(super) mod conversion;

const SCALAR_FP: u32 = 0x1e20_0000;

pub(super) fn encode(
    mnemonic: &str,
    operands: &[&str],
    resolve: &mut impl FnMut(&str) -> Option<VirtualAddress>,
) -> Result<u32, AssemblyError> {
    match (mnemonic, operands) {
        ("fmov", [rd, immediate]) if immediate.starts_with('#') => {
            let rd = FloatRegister::parse(rd)?;
            let immediate = modified_immediate(&immediate[1..])?;
            Ok(SCALAR_FP | rd.type_field() | (immediate << 13) | 0x1000 | rd.index)
        }
        ("fmov", [rd, rn])
            if conversion::is_general_register(rd) || conversion::is_general_register(rn) =>
        {
            conversion::move_bits(rd, rn)
        }
        (
            "fmov" | "fabs" | "fneg" | "fsqrt" | "frintn" | "frintp" | "frintm" | "frintz"
            | "frinta" | "frintx" | "frinti",
            [rd, rn],
        ) => {
            let rd = FloatRegister::parse(rd)?;
            let rn = rd.matching_index(rn)?;
            let opcode = match mnemonic {
                "fmov" => 0,
                "fabs" => 1,
                "fneg" => 2,
                "fsqrt" => 3,
                "frintn" => 8,
                "frintp" => 9,
                "frintm" => 10,
                "frintz" => 11,
                "frinta" => 12,
                "frintx" => 14,
                _ => 15,
            };
            Ok(SCALAR_FP | rd.type_field() | (opcode << 15) | 0x4000 | (rn << 5) | rd.index)
        }
        (
            "fmul" | "fdiv" | "fadd" | "fsub" | "fmax" | "fmin" | "fmaxnm" | "fminnm" | "fnmul",
            [rd, rn, rm],
        ) => {
            let rd = FloatRegister::parse(rd)?;
            let rn = rd.matching_index(rn)?;
            let rm = rd.matching_index(rm)?;
            let opcode = match mnemonic {
                "fmul" => 0,
                "fdiv" => 1,
                "fadd" => 2,
                "fsub" => 3,
                "fmax" => 4,
                "fmin" => 5,
                "fmaxnm" => 6,
                "fminnm" => 7,
                _ => 8,
            };
            Ok(SCALAR_FP
                | rd.type_field()
                | (rm << 16)
                | (opcode << 12)
                | 0x0800
                | (rn << 5)
                | rd.index)
        }
        ("fmadd" | "fmsub" | "fnmadd" | "fnmsub", [rd, rn, rm, ra]) => {
            let rd = FloatRegister::parse(rd)?;
            let rn = rd.matching_index(rn)?;
            let rm = rd.matching_index(rm)?;
            let ra = rd.matching_index(ra)?;
            let negate = u32::from(mnemonic.starts_with("fn"));
            let subtract = u32::from(mnemonic.ends_with("sub"));
            Ok(0x1f00_0000
                | rd.type_field()
                | (negate << 21)
                | (rm << 16)
                | (subtract << 15)
                | (ra << 10)
                | (rn << 5)
                | rd.index)
        }
        ("fcmp" | "fcmpe", [rn, second]) => {
            let rn = FloatRegister::parse(rn)?;
            let operand = match *second {
                "#0.0" => 0x8,
                immediate if immediate.starts_with('#') => {
                    return Err(AssemblyError::UnsupportedForm(
                        "Floating-point compare requires a matching register or #0.0",
                    ));
                }
                rm => rn.matching_index(rm)? << 16,
            };
            let signal_all_nans = u32::from(mnemonic == "fcmpe");
            Ok(SCALAR_FP
                | rn.type_field()
                | 0x2000
                | (rn.index << 5)
                | (signal_all_nans << 4)
                | operand)
        }
        ("fccmp" | "fccmpe", [rn, rm, nzcv, cond]) => {
            let rn = FloatRegister::parse(rn)?;
            let rm = rn.matching_index(rm)?;
            let nzcv = unsigned(nzcv, 4, resolve)? as u32;
            let cond = condition(cond).ok_or(AssemblyError::Syntax("Invalid AArch64 condition"))?;
            let signal_all_nans = u32::from(mnemonic == "fccmpe");
            Ok(SCALAR_FP
                | rn.type_field()
                | (rm << 16)
                | (cond << 12)
                | 0x0400
                | (rn.index << 5)
                | (signal_all_nans << 4)
                | nzcv)
        }
        ("fcsel", [rd, rn, rm, cond]) => {
            let rd = FloatRegister::parse(rd)?;
            let rn = rd.matching_index(rn)?;
            let rm = rd.matching_index(rm)?;
            let cond = condition(cond).ok_or(AssemblyError::Syntax("Invalid AArch64 condition"))?;
            Ok(SCALAR_FP
                | rd.type_field()
                | (rm << 16)
                | (cond << 12)
                | 0x0c00
                | (rn << 5)
                | rd.index)
        }
        ("fcvt", [rd, rn]) => {
            let rd = FloatRegister::parse(rd)?;
            let rn = FloatRegister::parse(rn)?;
            if rd.format == rn.format {
                return Err(AssemblyError::UnsupportedForm(
                    "FCVT requires different scalar register widths",
                ));
            }
            Ok(SCALAR_FP
                | rn.type_field()
                | 0x0002_4000
                | ((rd.format as u32) << 15)
                | (rn.index << 5)
                | rd.index)
        }
        _ => conversion::encode(mnemonic, operands, resolve),
    }
}

struct FloatRegister {
    index: u32,
    format: FloatFormat,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum FloatFormat {
    Single = 0,
    Double = 1,
    Half = 3,
}

impl FloatFormat {
    fn width(self) -> u32 {
        match self {
            Self::Half => 16,
            Self::Single => 32,
            Self::Double => 64,
        }
    }
}

impl FloatRegister {
    fn parse(text: &str) -> Result<Self, AssemblyError> {
        let format = match text.as_bytes().first().map(u8::to_ascii_lowercase) {
            Some(b's') => FloatFormat::Single,
            Some(b'd') => FloatFormat::Double,
            Some(b'h') => FloatFormat::Half,
            _ => {
                return Err(AssemblyError::UnsupportedForm(
                    "Expected an H, S or D floating-point register",
                ));
            }
        };
        Ok(Self {
            index: reg_index(&text[1..], 31)?,
            format,
        })
    }

    fn type_field(&self) -> u32 {
        (self.format as u32) << 22
    }

    fn matching_index(&self, operand: &str) -> Result<u32, AssemblyError> {
        let register = Self::parse(operand)?;
        if self.format != register.format {
            return Err(AssemblyError::UnsupportedForm(
                "Expected matching H, S or D scalar register widths",
            ));
        }
        Ok(register.index)
    }
}

pub(in crate::assembly) fn modified_immediate(text: &str) -> Result<u32, AssemblyError> {
    let bits = text
        .parse::<f64>()
        .map_err(|_| AssemblyError::Syntax("Expected a decimal floating-point immediate"))?
        .to_bits();
    let exponent = (bits >> 52) & 0x7ff;
    if !(1020..=1027).contains(&exponent) || bits & ((1 << 48) - 1) != 0 {
        return Err(AssemblyError::OutOfRange(
            "Floating-point value is not encodable as an FMOV immediate",
        ));
    }
    // Invert VFPExpandImm: exponent -3 through 4 and four fraction bits.
    let sign = (bits >> 63) as u32;
    let exponent = (exponent as u32 - 1020) ^ 4;
    let fraction = ((bits >> 48) & 15) as u32;
    Ok((sign << 7) | (exponent << 4) | fraction)
}
