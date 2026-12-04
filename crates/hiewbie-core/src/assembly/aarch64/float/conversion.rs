use super::super::{AssemblyError, gpr, operand_count, reg_index, unsigned};
use super::FloatFormat::{Double, Half, Single};
use super::{FloatFormat, FloatRegister, SCALAR_FP};
use crate::formats::VirtualAddress;

pub(super) fn encode(
    mnemonic: &str,
    operands: &[&str],
    resolve: &mut impl FnMut(&str) -> Option<VirtualAddress>,
) -> Result<u32, AssemblyError> {
    let ([rd, rn] | [rd, rn, _]) = operands else {
        return operand_count();
    };
    if mnemonic == "fjcvtzs" {
        if operands.len() != 2 {
            return operand_count();
        }
        let rd = gpr(rd)?.plain()?;
        let rn = FloatRegister::parse(rn)?;
        if rd.wide || rn.format != Double {
            return Err(AssemblyError::UnsupportedForm(
                "FJCVTZS requires a W destination and D source",
            ));
        }
        return Ok(0x1e7e_0000 | (rn.index << 5) | rd.index);
    }

    let Some((operation, unsigned)) = Conversion::parse(mnemonic) else {
        return operand_count();
    };
    let fraction = operands.get(2).copied();
    if fraction.is_some() {
        operation.fixed_base()?;
    }

    let to_float = matches!(operation, Conversion::ToFloat);
    let (float, integer) = if to_float { (rd, rn) } else { (rn, rd) };
    let float = FloatRegister::parse(float)?;
    let (opcode, integer_index) = if is_general_register(integer) {
        let integer = gpr(integer)?.plain()?;
        let (base, scale) = match fraction {
            Some(fraction) => (
                0x1e00_0000,
                (64 - fraction_bits(fraction, integer.width(), resolve)?) << 10,
            ),
            None => (SCALAR_FP, 0),
        };
        (
            base | integer.sf()
                | float.type_field()
                | ((operation.general() + unsigned) << 16)
                | scale,
            integer.index,
        )
    } else {
        let integer = FloatRegister::parse(integer)?;
        (
            scalar_simd(operation, unsigned, &float, &integer, fraction, resolve)?,
            integer.index,
        )
    };

    let (rd, rn) = if to_float {
        (float.index, integer_index)
    } else {
        (integer_index, float.index)
    };
    Ok(opcode | (rn << 5) | rd)
}

fn scalar_simd(
    operation: Conversion,
    unsigned: u32,
    float: &FloatRegister,
    integer: &FloatRegister,
    fraction: Option<&str>,
    resolve: &mut impl FnMut(&str) -> Option<VirtualAddress>,
) -> Result<u32, AssemblyError> {
    if let Some(fraction) = fraction {
        if float.format != integer.format {
            return Err(AssemblyError::UnsupportedForm(
                "Fixed-point SIMD conversion requires matching scalar register widths",
            ));
        }
        let fixed = operation.simd_fixed(float.format, fraction, resolve)?;
        return Ok(0x5000_0000 | (unsigned << 29) | fixed);
    }

    if float.format == integer.format {
        return Ok(0x5000_0000 | (unsigned << 29) | operation.simd_integer(float.format));
    }

    // FEAT_FPRCVT uses a scalar SIMD&FP register as the 32- or 64-bit integer operand.
    let size = match (integer.format, float.format) {
        (Single, Double | Half) => 0,
        (Double, Single | Half) => 1 << 31,
        _ => {
            return Err(AssemblyError::UnsupportedForm(
                "Mixed-width SIMD conversion requires an S or D integer register",
            ));
        }
    };
    Ok(SCALAR_FP | size | float.type_field() | ((operation.mixed() + unsigned) << 16))
}

pub(super) fn is_general_register(text: &str) -> bool {
    text.starts_with(['w', 'W', 'x', 'X'])
        || ["sp", "fp", "lr"]
            .iter()
            .any(|alias| text.eq_ignore_ascii_case(alias))
}

pub(super) fn move_bits(rd: &str, rn: &str) -> Result<u32, AssemblyError> {
    let to_float = !is_general_register(rd);
    let (float, integer) = if to_float { (rd, rn) } else { (rn, rd) };
    let integer = gpr(integer)?.plain()?;
    let (float_index, format, high_lane) = if let Some(vector) = float.strip_prefix(['v', 'V']) {
        let Some((register, lane)) = vector.split_once('.') else {
            return Err(AssemblyError::Syntax("Expected the Vn.D[1] lane"));
        };
        if !lane.eq_ignore_ascii_case("d[1]") || !integer.wide {
            return Err(AssemblyError::UnsupportedForm(
                "FMOV between a lane and a general register requires Vn.D[1] and X",
            ));
        }
        (reg_index(register, 31)?, 2, 1 << 19)
    } else {
        let float = FloatRegister::parse(float)?;
        if !matches!(
            (float.format, integer.wide),
            (Half, _) | (Single, false) | (Double, true)
        ) {
            return Err(AssemblyError::UnsupportedForm(
                "FMOV requires W with S, X with D, or W or X with H",
            ));
        }
        (float.index, float.format as u32, 0)
    };
    let (rd, rn) = if to_float {
        (float_index, integer.index)
    } else {
        (integer.index, float_index)
    };
    Ok(0x1e26_0000
        | integer.sf()
        | (format << 22)
        | high_lane
        | (u32::from(to_float) << 16)
        | (rn << 5)
        | rd)
}

fn fraction_bits(
    operand: &str,
    width: u32,
    resolve: &mut impl FnMut(&str) -> Option<VirtualAddress>,
) -> Result<u32, AssemblyError> {
    if !operand.starts_with('#') {
        return Err(AssemblyError::Syntax("Expected a #fixed-point scale"));
    }
    let bits = unsigned(operand, 7, resolve)? as u32;
    if !(1..=width).contains(&bits) {
        return Err(AssemblyError::OutOfRange(
            "Fixed-point scale must be 1 through the integer width",
        ));
    }
    Ok(bits)
}

#[derive(Clone, Copy)]
pub(in crate::assembly::aarch64) enum Conversion {
    Nearest,
    PlusInfinity,
    MinusInfinity,
    Zero,
    NearestAway,
    ToFloat,
}

impl Conversion {
    pub(in crate::assembly::aarch64) fn parse(mnemonic: &str) -> Option<(Self, u32)> {
        let operation = match mnemonic {
            "fcvtns" | "fcvtnu" => Self::Nearest,
            "fcvtps" | "fcvtpu" => Self::PlusInfinity,
            "fcvtms" | "fcvtmu" => Self::MinusInfinity,
            "fcvtzs" | "fcvtzu" => Self::Zero,
            "fcvtas" | "fcvtau" => Self::NearestAway,
            "scvtf" | "ucvtf" => Self::ToFloat,
            _ => return None,
        };
        let unsigned = u32::from(mnemonic.ends_with('u') || mnemonic.starts_with('u'));
        Some((operation, unsigned))
    }

    fn general(self) -> u32 {
        match self {
            Self::Nearest => 0x00,
            Self::PlusInfinity => 0x08,
            Self::MinusInfinity => 0x10,
            Self::Zero => 0x18,
            Self::NearestAway => 0x04,
            Self::ToFloat => 0x02,
        }
    }

    pub(in crate::assembly::aarch64) fn simd_integer(self, format: FloatFormat) -> u32 {
        let base = match format {
            Half => 0x0e79_0000,
            Single => 0x0e21_0000,
            Double => 0x0e61_0000,
        };
        let opcode = match self {
            Self::Nearest => 0x00_a800,
            Self::PlusInfinity => 0x80_a800,
            Self::MinusInfinity => 0x00_b800,
            Self::Zero => 0x80_b800,
            Self::NearestAway => 0x00_c800,
            Self::ToFloat => 0x00_d800,
        };
        base | opcode
    }

    fn fixed_base(self) -> Result<u32, AssemblyError> {
        match self {
            Self::ToFloat => Ok(0x0f00_e400),
            Self::Zero => Ok(0x0f00_fc00),
            _ => Err(AssemblyError::UnsupportedForm(
                "Only SCVTF, UCVTF, FCVTZS and FCVTZU accept a fixed-point scale",
            )),
        }
    }

    pub(in crate::assembly::aarch64) fn simd_fixed(
        self,
        format: FloatFormat,
        fraction: &str,
        resolve: &mut impl FnMut(&str) -> Option<VirtualAddress>,
    ) -> Result<u32, AssemblyError> {
        let base = self.fixed_base()?;
        let width = format.width();
        let scale = 2 * width - fraction_bits(fraction, width, resolve)?;
        Ok(base | (scale << 16))
    }

    fn mixed(self) -> u32 {
        match self {
            Self::Nearest => 0x0a,
            Self::PlusInfinity => 0x12,
            Self::MinusInfinity => 0x14,
            Self::Zero => 0x16,
            Self::NearestAway => 0x1a,
            Self::ToFloat => 0x1c,
        }
    }
}
