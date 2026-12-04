use super::{Arrangement, scalar_register, shaped_as};
use crate::assembly::aarch64::{AssemblyError, operand_count, unsigned};
use crate::formats::VirtualAddress;

const UNSIGNED: u32 = 1 << 29;
const SCALAR: u32 = 0x5000_0000;

pub(in crate::assembly::aarch64) fn encode(
    mnemonic: &str,
    operands: &[&str],
    resolve: &mut impl FnMut(&str) -> Option<VirtualAddress>,
) -> Option<Result<u32, AssemblyError>> {
    let (mnemonic, upper) = match mnemonic.strip_suffix('2') {
        Some(base) => (base, true),
        None => (mnemonic, false),
    };
    if let Some((selector, form)) = three_register_opcode(mnemonic) {
        return Some(match operands {
            [rd, rn, rm] => three_registers(selector, form, upper, rd, rn, rm),
            _ => operand_count(),
        });
    }
    let result = match mnemonic {
        "xtn" | "sqxtn" | "uqxtn" | "sqxtun" => match operands {
            [rd, rn] => narrow(mnemonic, upper, rd, rn),
            _ => operand_count(),
        },
        "sshll" | "ushll" | "sxtl" | "uxtl" | "shll" => widen(mnemonic, upper, operands, resolve),
        "shrn" | "rshrn" | "sqshrn" | "sqrshrn" | "sqshrun" | "sqrshrun" | "uqshrn" | "uqrshrn" => {
            match operands {
                [rd, rn, shift] => narrow_shift(mnemonic, upper, rd, rn, shift, resolve),
                _ => operand_count(),
            }
        }
        "shl" | "sli" | "sri" | "sshr" | "ushr" | "srshr" | "urshr" | "ssra" | "usra" | "srsra"
        | "ursra" | "sqshl" | "uqshl" | "sqshlu"
            if !upper =>
        {
            match operands {
                [rd, rn, shift] => same_shift(mnemonic, rd, rn, shift, resolve),
                _ => operand_count(),
            }
        }
        _ => return None,
    };
    Some(result)
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum ThreeRegisters {
    Long,
    Wide,
    Narrow,
    Saturating,
    Polynomial,
}

fn three_register_opcode(mnemonic: &str) -> Option<(u32, ThreeRegisters)> {
    use ThreeRegisters::{Long, Narrow, Polynomial, Saturating, Wide};

    // The upper selector bit is U; the low four bits are opcode[15:12].
    Some(match mnemonic {
        "saddl" => (0x00, Long),
        "uaddl" => (0x10, Long),
        "saddw" => (0x01, Wide),
        "uaddw" => (0x11, Wide),
        "ssubl" => (0x02, Long),
        "usubl" => (0x12, Long),
        "ssubw" => (0x03, Wide),
        "usubw" => (0x13, Wide),
        "addhn" => (0x04, Narrow),
        "raddhn" => (0x14, Narrow),
        "sabal" => (0x05, Long),
        "uabal" => (0x15, Long),
        "subhn" => (0x06, Narrow),
        "rsubhn" => (0x16, Narrow),
        "sabdl" => (0x07, Long),
        "uabdl" => (0x17, Long),
        "smlal" => (0x08, Long),
        "umlal" => (0x18, Long),
        "sqdmlal" => (0x09, Saturating),
        "smlsl" => (0x0a, Long),
        "umlsl" => (0x1a, Long),
        "sqdmlsl" => (0x0b, Saturating),
        "smull" => (0x0c, Long),
        "umull" => (0x1c, Long),
        "sqdmull" => (0x0d, Saturating),
        "pmull" => (0x0e, Polynomial),
        _ => return None,
    })
}

fn three_registers(
    selector: u32,
    form: ThreeRegisters,
    upper: bool,
    rd: &str,
    rn: &str,
    rm: &str,
) -> Result<u32, AssemblyError> {
    let base = 0x0e20_0000 | ((selector & 15) << 12) | ((selector >> 4) << 29);
    if form == ThreeRegisters::Polynomial {
        return polynomial(base, upper, rd, rn, rm);
    }
    if form == ThreeRegisters::Saturating && !rd.contains('.') && !upper {
        let (rd, dest_size) = scalar_register(rd)?;
        let (rn, size) = scalar_register(rn)?;
        let (rm, second_size) = scalar_register(rm)?;
        if !matches!(size, 1 | 2) || dest_size != size + 1 || second_size != size {
            return Err(AssemblyError::UnsupportedForm(
                "Scalar saturating multiply-long requires H or S sources and a double-width result",
            ));
        }
        return Ok(base | SCALAR | (size << 22) | (rm << 16) | (rn << 5) | rd);
    }

    let (rd, rn, rm, size) = match form {
        ThreeRegisters::Narrow => {
            let (rd, rn) = narrowing_vectors(rd, rn, upper)?;
            (rd.register, rn.register, rn.matching(rm)?, rd.size)
        }
        ThreeRegisters::Wide => {
            let (rd, rm) = widening_vectors(rd, rm, upper)?;
            (rd.register, rd.matching(rn)?, rm.register, rm.size)
        }
        _ => {
            let (rd, rn) = widening_vectors(rd, rn, upper)?;
            if form == ThreeRegisters::Saturating && rn.size == 0 {
                return Err(AssemblyError::UnsupportedForm(
                    "Saturating multiply-long requires H or S source elements",
                ));
            }
            (rd.register, rn.register, rn.matching(rm)?, rn.size)
        }
    };
    Ok(base | (u32::from(upper) << 30) | (size << 22) | (rm << 16) | (rn << 5) | rd)
}

fn polynomial(base: u32, upper: bool, rd: &str, rn: &str, rm: &str) -> Result<u32, AssemblyError> {
    let (rd, input, size) = if let Ok(rd) = shaped_as(rd, 'v', "1q") {
        (rd, if upper { "2d" } else { "1d" }, 3)
    } else {
        (
            shaped_as(rd, 'v', "8h")?,
            if upper { "16b" } else { "8b" },
            0,
        )
    };
    let rn = shaped_as(rn, 'v', input)?;
    let rm = shaped_as(rm, 'v', input)?;
    Ok(base | (u32::from(upper) << 30) | (size << 22) | (rm << 16) | (rn << 5) | rd)
}

fn widening_vectors(
    rd: &str,
    rn: &str,
    upper: bool,
) -> Result<(Arrangement, Arrangement), AssemblyError> {
    let rd = Arrangement::parse(rd)?;
    let rn = Arrangement::parse(rn)?;
    if rd.size != rn.size + 1 || rd.q() == 0 || (rn.q() != 0) != upper {
        return Err(AssemblyError::UnsupportedForm(
            "Widening requires a 128-bit result with double-width elements and the selected source half",
        ));
    }
    Ok((rd, rn))
}

fn narrowing_vectors(
    rd: &str,
    rn: &str,
    upper: bool,
) -> Result<(Arrangement, Arrangement), AssemblyError> {
    let rd = Arrangement::parse(rd)?;
    let rn = Arrangement::parse(rn)?;
    if rn.size != rd.size + 1 || rn.q() == 0 || (rd.q() != 0) != upper {
        return Err(AssemblyError::UnsupportedForm(
            "Narrowing requires a 128-bit source with double-width elements and the selected result half",
        ));
    }
    Ok((rd, rn))
}

struct Pair {
    rd: u32,
    rn: u32,
    size: u32,
    class: u32,
}

impl Pair {
    fn fields(&self) -> u32 {
        self.class | (self.rn << 5) | self.rd
    }
}

fn narrowing_pair(rd: &str, rn: &str, upper: bool, scalar: bool) -> Result<Pair, AssemblyError> {
    if scalar && !upper && !rd.contains('.') {
        let (rd, size) = scalar_register(rd)?;
        let (rn, source_size) = scalar_register(rn)?;
        if source_size != size + 1 {
            return Err(AssemblyError::UnsupportedForm(
                "Scalar narrowing requires source elements twice the result width",
            ));
        }
        return Ok(Pair {
            rd,
            rn,
            size,
            class: SCALAR,
        });
    }
    let (rd, rn) = narrowing_vectors(rd, rn, upper)?;
    Ok(Pair {
        rd: rd.register,
        rn: rn.register,
        size: rd.size,
        class: rd.q(),
    })
}

fn narrow(mnemonic: &str, upper: bool, rd: &str, rn: &str) -> Result<u32, AssemblyError> {
    let pair = narrowing_pair(rd, rn, upper, mnemonic != "xtn")?;
    let opcode = match mnemonic {
        "xtn" => 0x0e21_2800,
        "sqxtn" => 0x0e21_4800,
        "uqxtn" => 0x2e21_4800,
        _ => 0x2e21_2800,
    };
    Ok(opcode | (pair.size << 22) | pair.fields())
}

fn widen(
    mnemonic: &str,
    upper: bool,
    operands: &[&str],
    resolve: &mut impl FnMut(&str) -> Option<VirtualAddress>,
) -> Result<u32, AssemblyError> {
    let (rd, rn, shift) = match (mnemonic, operands) {
        ("sxtl" | "uxtl", [rd, rn]) => (rd, rn, 0),
        ("sshll" | "ushll" | "shll", [rd, rn, shift]) => {
            (rd, rn, unsigned(shift, 7, resolve)? as u32)
        }
        _ => return operand_count(),
    };
    let (rd, rn) = widening_vectors(rd, rn, upper)?;
    let fields = rn.q() | (rn.register << 5) | rd.register;
    let bits = 8 << rn.size;
    if mnemonic == "shll" {
        if shift != bits {
            return Err(AssemblyError::OutOfRange(
                "SHLL shift must equal the source element width",
            ));
        }
        return Ok(0x2e21_3800 | (rn.size << 22) | fields);
    }
    let unsigned = if matches!(mnemonic, "uxtl" | "ushll") {
        UNSIGNED
    } else {
        0
    };
    Ok(0x0f00_a400 | unsigned | shift_left(bits, shift)? | fields)
}

fn narrow_shift(
    mnemonic: &str,
    upper: bool,
    rd: &str,
    rn: &str,
    shift: &str,
    resolve: &mut impl FnMut(&str) -> Option<VirtualAddress>,
) -> Result<u32, AssemblyError> {
    let (opcode, scalar) = match mnemonic {
        "shrn" => (0x0f00_8400, false),
        "rshrn" => (0x0f00_8c00, false),
        "sqshrn" => (0x0f00_9400, true),
        "sqrshrn" => (0x0f00_9c00, true),
        "sqshrun" => (0x2f00_8400, true),
        "sqrshrun" => (0x2f00_8c00, true),
        "uqshrn" => (0x2f00_9400, true),
        _ => (0x2f00_9c00, true),
    };
    let pair = narrowing_pair(rd, rn, upper, scalar)?;
    let shift = unsigned(shift, 7, resolve)? as u32;
    Ok(opcode | shift_right(8 << pair.size, shift)? | pair.fields())
}

fn same_shift(
    mnemonic: &str,
    rd: &str,
    rn: &str,
    shift: &str,
    resolve: &mut impl FnMut(&str) -> Option<VirtualAddress>,
) -> Result<u32, AssemblyError> {
    let saturating = matches!(mnemonic, "sqshl" | "uqshl" | "sqshlu");
    let pair = if rd.contains('.') {
        let rd = Arrangement::parse(rd)?;
        Pair {
            rd: rd.register,
            rn: rd.matching(rn)?,
            size: rd.size,
            class: rd.q(),
        }
    } else {
        let (rd, size) = scalar_register(rd)?;
        let (rn, source_size) = scalar_register(rn)?;
        if size != source_size || (!saturating && size != 3) {
            return Err(AssemblyError::UnsupportedForm(
                "Scalar SIMD shift requires matching widths and D for non-saturating forms",
            ));
        }
        Pair {
            rd,
            rn,
            size,
            class: SCALAR,
        }
    };

    let (opcode, left) = match mnemonic {
        "sshr" => (0x0f00_0400, false),
        "ushr" => (0x2f00_0400, false),
        "ssra" => (0x0f00_1400, false),
        "usra" => (0x2f00_1400, false),
        "srshr" => (0x0f00_2400, false),
        "urshr" => (0x2f00_2400, false),
        "srsra" => (0x0f00_3400, false),
        "ursra" => (0x2f00_3400, false),
        "sri" => (0x2f00_4400, false),
        "shl" => (0x0f00_5400, true),
        "sli" => (0x2f00_5400, true),
        "sqshlu" => (0x2f00_6400, true),
        "sqshl" => (0x0f00_7400, true),
        _ => (0x2f00_7400, true),
    };
    let bits = 8 << pair.size;
    let shift = unsigned(shift, 7, resolve)? as u32;
    let field = if left {
        shift_left(bits, shift)?
    } else {
        shift_right(bits, shift)?
    };
    Ok(opcode | field | pair.fields())
}

fn shift_left(bits: u32, shift: u32) -> Result<u32, AssemblyError> {
    if shift >= bits {
        return Err(AssemblyError::OutOfRange(
            "SIMD left shift must be less than the element width",
        ));
    }
    Ok((bits + shift) << 16)
}

fn shift_right(bits: u32, shift: u32) -> Result<u32, AssemblyError> {
    if shift == 0 || shift > bits {
        return Err(AssemblyError::OutOfRange(
            "SIMD right shift must be from one through the element width",
        ));
    }
    Ok((2 * bits - shift) << 16)
}
