use super::{Arrangement, scalar_register, shaped_as};
use crate::assembly::aarch64::{AssemblyError, float::modified_immediate};

const DOUBLE: u32 = 1 << 22;
const SCALAR: u32 = 0x5000_0000;

pub(in crate::assembly::aarch64) fn encode(
    mnemonic: &str,
    operands: &[&str],
) -> Option<Result<u32, AssemblyError>> {
    match (mnemonic, operands) {
        ("fmov", [rd, value]) if value.starts_with('#') => Some(immediate(rd, &value[1..])),
        ("faddp" | "fmaxp" | "fminp" | "fmaxnmp" | "fminnmp", [rd, rn]) => {
            Some(pairwise(mnemonic, rd, rn))
        }
        ("fmaxv" | "fminv" | "fmaxnmv" | "fminnmv", [rd, rn]) => {
            Some(across_lanes(mnemonic, rd, rn))
        }
        (_, [rd, rn, zero]) if zero.starts_with('#') => {
            let (half, single) = match mnemonic {
                "fcmeq" => (0x0ef8_d800, 0x0ea0_d800),
                "fcmgt" => (0x0ef8_c800, 0x0ea0_c800),
                "fcmge" => (0x2ef8_c800, 0x2ea0_c800),
                "fcmlt" => (0x0ef8_e800, 0x0ea0_e800),
                "fcmle" => (0x2ef8_d800, 0x2ea0_d800),
                _ => return None,
            };
            Some(compare_zero(rd, rn, zero, half, single))
        }
        (_, [rd, rn, rm]) => {
            let (half, single) = three_register_opcodes(mnemonic)?;
            Some(three_registers(mnemonic, rd, rn, rm, half, single))
        }
        (_, [rd, rn]) => {
            if let Some((vector, scalar)) = round_to_integer_opcodes(mnemonic) {
                return Some(round_to_integer(rd, rn, vector, scalar));
            }
            let (half, single) = two_register_opcodes(mnemonic)?;
            Some(two_registers(mnemonic, rd, rn, half, single))
        }
        _ => None,
    }
}

fn three_register_opcodes(mnemonic: &str) -> Option<(u32, u32)> {
    // The FP16 and FP32 encoding classes have different opcode fields. FP64
    // shares the FP32 class with the precision bit set.
    Some(match mnemonic {
        "fadd" => (0x0e40_1400, 0x0e20_d400),
        "fsub" => (0x0ec0_1400, 0x0ea0_d400),
        "fmul" => (0x2e40_1c00, 0x2e20_dc00),
        "fdiv" => (0x2e40_3c00, 0x2e20_fc00),
        "fmax" => (0x0e40_3400, 0x0e20_f400),
        "fmin" => (0x0ec0_3400, 0x0ea0_f400),
        "fmaxnm" => (0x0e40_0400, 0x0e20_c400),
        "fminnm" => (0x0ec0_0400, 0x0ea0_c400),
        "famax" => (0x0ec0_1c00, 0x0ea0_dc00),
        "famin" => (0x2ec0_1c00, 0x2ea0_dc00),
        "fmla" => (0x0e40_0c00, 0x0e20_cc00),
        "fmls" => (0x0ec0_0c00, 0x0ea0_cc00),
        "fmulx" => (0x0e40_1c00, 0x0e20_dc00),
        "fabd" => (0x2ec0_1400, 0x2ea0_d400),
        "frecps" => (0x0e40_3c00, 0x0e20_fc00),
        "frsqrts" => (0x0ec0_3c00, 0x0ea0_fc00),
        "fcmeq" => (0x0e40_2400, 0x0e20_e400),
        "fcmge" | "fcmle" => (0x2e40_2400, 0x2e20_e400),
        "fcmgt" | "fcmlt" => (0x2ec0_2400, 0x2ea0_e400),
        "facge" | "facle" => (0x2e40_2c00, 0x2e20_ec00),
        "facgt" | "faclt" => (0x2ec0_2c00, 0x2ea0_ec00),
        "faddp" => (0x2e40_1400, 0x2e20_d400),
        "fmaxp" => (0x2e40_3400, 0x2e20_f400),
        "fminp" => (0x2ec0_3400, 0x2ea0_f400),
        "fmaxnmp" => (0x2e40_0400, 0x2e20_c400),
        "fminnmp" => (0x2ec0_0400, 0x2ea0_c400),
        _ => return None,
    })
}

fn two_register_opcodes(mnemonic: &str) -> Option<(u32, u32)> {
    Some(match mnemonic {
        "fabs" => (0x0ef8_f800, 0x0ea0_f800),
        "fneg" => (0x2ef8_f800, 0x2ea0_f800),
        "fsqrt" => (0x2ef9_f800, 0x2ea1_f800),
        "frecpe" => (0x0ef9_d800, 0x0ea1_d800),
        "frsqrte" => (0x2ef9_d800, 0x2ea1_d800),
        "frecpx" => (0x0ef9_f800, 0x0ea1_f800),
        "frintn" => (0x0e79_8800, 0x0e21_8800),
        "frintp" => (0x0ef9_8800, 0x0ea1_8800),
        "frintm" => (0x0e79_9800, 0x0e21_9800),
        "frintz" => (0x0ef9_9800, 0x0ea1_9800),
        "frinta" => (0x2e79_8800, 0x2e21_8800),
        "frintx" => (0x2e79_9800, 0x2e21_9800),
        "frinti" => (0x2ef9_9800, 0x2ea1_9800),
        _ => return None,
    })
}

fn round_to_integer_opcodes(mnemonic: &str) -> Option<(u32, u32)> {
    // FRINTTS provides distinct vector and scalar classes, both limited to S/D.
    Some(match mnemonic {
        "frint32z" => (0x0e21_e800, 0x1e28_4000),
        "frint32x" => (0x2e21_e800, 0x1e28_c000),
        "frint64z" => (0x0e21_f800, 0x1e29_4000),
        "frint64x" => (0x2e21_f800, 0x1e29_c000),
        _ => return None,
    })
}

enum Destination {
    Vector(Arrangement),
    Scalar { register: u32, size: u32 },
}

impl Destination {
    fn parse(text: &str) -> Result<Self, AssemblyError> {
        if text.starts_with(['v', 'V']) {
            Ok(Self::Vector(Arrangement::parse(text)?))
        } else {
            let (register, size) = scalar_register(text)?;
            Ok(Self::Scalar { register, size })
        }
    }

    fn matching(&self, source: &str) -> Result<u32, AssemblyError> {
        match self {
            Self::Vector(rd) => rd.matching(source),
            Self::Scalar { size, .. } => {
                let (register, source_size) = scalar_register(source)?;
                if *size != source_size {
                    return Err(AssemblyError::UnsupportedForm(
                        "Expected matching floating-point register widths",
                    ));
                }
                Ok(register)
            }
        }
    }

    fn fields(&self, half: Option<u32>, single: u32, scalar: u32) -> Result<u32, AssemblyError> {
        let (size, fields) = match self {
            Self::Vector(rd) => (rd.size, rd.q() | rd.register),
            Self::Scalar { register, size } => (*size, scalar | register),
        };
        let opcode = match size {
            1 => half,
            2 => Some(single),
            3 => Some(single | DOUBLE),
            _ => None,
        };
        opcode
            .map(|opcode| opcode | fields)
            .ok_or(AssemblyError::UnsupportedForm(
                "Unsupported floating-point element size",
            ))
    }
}

fn three_registers(
    mnemonic: &str,
    rd: &str,
    rn: &str,
    rm: &str,
    half: u32,
    single: u32,
) -> Result<u32, AssemblyError> {
    let rd = Destination::parse(rd)?;
    let reverse = matches!(mnemonic, "fcmle" | "fcmlt" | "facle" | "faclt");
    if let Destination::Scalar { size, .. } = rd {
        let scalar = matches!(
            mnemonic,
            "fmulx"
                | "fabd"
                | "frecps"
                | "frsqrts"
                | "fcmeq"
                | "fcmge"
                | "fcmgt"
                | "facge"
                | "facgt"
        ) || (reverse && size != 1);
        if !scalar {
            return Err(AssemblyError::UnsupportedForm(
                "Expected a supported vector floating-point arrangement",
            ));
        }
    }
    let (rn, rm) = if reverse { (rm, rn) } else { (rn, rm) };
    Ok(rd.fields(Some(half), single, SCALAR)? | (rd.matching(rm)? << 16) | (rd.matching(rn)? << 5))
}

fn two_registers(
    mnemonic: &str,
    rd: &str,
    rn: &str,
    half: u32,
    single: u32,
) -> Result<u32, AssemblyError> {
    let rd = Destination::parse(rd)?;
    let allowed = match rd {
        Destination::Vector(_) => mnemonic != "frecpx",
        Destination::Scalar { .. } => matches!(mnemonic, "frecpe" | "frsqrte" | "frecpx"),
    };
    if !allowed {
        return Err(AssemblyError::UnsupportedForm(
            "Unsupported scalar or vector floating-point register class",
        ));
    }
    Ok(rd.fields(Some(half), single, SCALAR)? | (rd.matching(rn)? << 5))
}

fn round_to_integer(rd: &str, rn: &str, vector: u32, scalar: u32) -> Result<u32, AssemblyError> {
    let rd = Destination::parse(rd)?;
    let base = match rd {
        Destination::Vector(_) => vector,
        Destination::Scalar { .. } => scalar,
    };
    Ok(rd.fields(None, base, 0)? | (rd.matching(rn)? << 5))
}

fn compare_zero(
    rd: &str,
    rn: &str,
    zero: &str,
    half: u32,
    single: u32,
) -> Result<u32, AssemblyError> {
    let digits = &zero[1..];
    let (whole, fraction) = digits.split_once('.').unwrap_or((digits, ""));
    if !digits.contains('0')
        || !whole
            .bytes()
            .chain(fraction.bytes())
            .all(|byte| byte == b'0')
    {
        return Err(AssemblyError::UnsupportedForm(
            "Floating-point comparison requires a register or #0.0",
        ));
    }
    let rd = Destination::parse(rd)?;
    Ok(rd.fields(Some(half), single, SCALAR)? | (rd.matching(rn)? << 5))
}

fn pairwise(mnemonic: &str, rd: &str, rn: &str) -> Result<u32, AssemblyError> {
    let (rd, size) = scalar_register(rd)?;
    let (arrangement, base) = match size {
        1 => ("2h", 0x5e30_0000),
        2 => ("2s", 0x7e30_0000),
        3 => ("2d", 0x7e30_0000 | DOUBLE),
        _ => {
            return Err(AssemblyError::UnsupportedForm(
                "Expected an H, S or D register",
            ));
        }
    };
    let rn = shaped_as(rn, 'v', arrangement)?;
    let op = match mnemonic {
        "faddp" => 0xd800,
        "fmaxp" => 0xf800,
        "fminp" => 0x0080_f800,
        "fmaxnmp" => 0xc800,
        "fminnmp" => 0x0080_c800,
        _ => {
            return Err(AssemblyError::UnsupportedForm(
                "Unsupported pairwise reduction",
            ));
        }
    };
    Ok(base | op | (rn << 5) | rd)
}

fn across_lanes(mnemonic: &str, rd: &str, rn: &str) -> Result<u32, AssemblyError> {
    let (rd, size) = scalar_register(rd)?;
    let rn = Arrangement::parse(rn)?;
    let base = match (size, rn.size, rn.count) {
        (1, 1, 4 | 8) => 0x0e30_0000,
        (2, 2, 4) => 0x2e30_0000,
        _ => {
            return Err(AssemblyError::UnsupportedForm(
                "Expected H with 4H/8H or S with 4S",
            ));
        }
    };
    let op = match mnemonic {
        "fmaxv" => 0xf800,
        "fminv" => 0x0080_f800,
        "fmaxnmv" => 0xc800,
        "fminnmv" => 0x0080_c800,
        _ => {
            return Err(AssemblyError::UnsupportedForm(
                "Unsupported across-lane reduction",
            ));
        }
    };
    Ok(base | op | rn.q() | (rn.register << 5) | rd)
}

fn immediate(rd: &str, value: &str) -> Result<u32, AssemblyError> {
    let rd = Arrangement::parse(rd)?;
    let format = match rd.size {
        1 => 0x800,
        2 => 0,
        3 => 1 << 29,
        _ => {
            return Err(AssemblyError::UnsupportedForm(
                "Expected a floating-point vector",
            ));
        }
    };
    let bits = modified_immediate(value)?;
    Ok(0x0f00_f400 | rd.q() | format | ((bits & 0xe0) << 11) | ((bits & 0x1f) << 5) | rd.register)
}
