use super::{Arrangement, lane_parts, scalar_register, shaped_as};
use crate::assembly::aarch64::{
    AssemblyError, is_simd_register, operand_count, reg_index, unsigned,
};
use crate::formats::VirtualAddress;

const SCALAR: u32 = 0x5000_0000;

pub(in crate::assembly::aarch64) fn encode(
    mnemonic: &str,
    operands: &[&str],
    resolve: &mut impl FnMut(&str) -> Option<VirtualAddress>,
) -> Option<Result<u32, AssemblyError>> {
    let [rd, rn, lane, ..] = operands else {
        return None;
    };
    if !is_simd_register(lane) || !lane.contains('[') {
        return None;
    }

    let result = match mnemonic {
        "fcmla" => match operands {
            [_, _, _, rotation] => complex(rd, rn, lane, rotation, resolve),
            _ => operand_count(),
        },
        _ if operands.len() != 3 => return None,
        "fmla" | "fmls" | "fmul" | "fmulx" => {
            let opcode = match mnemonic {
                "fmla" => 0x0f00_1000,
                "fmls" => 0x0f00_5000,
                "fmul" => 0x0f00_9000,
                _ => 0x2f00_9000,
            };
            floating(opcode, rd, rn, lane)
        }
        "fmlal" | "fmlsl" | "fmlal2" | "fmlsl2" => {
            let opcode = match mnemonic {
                "fmlal" => 0x0f80_0000,
                "fmlsl" => 0x0f80_4000,
                "fmlal2" => 0x2f80_8000,
                _ => 0x2f80_c000,
            };
            half_multiply_long(opcode, rd, rn, lane)
        }
        "bfdot" | "fdot" | "sdot" | "udot" | "sudot" | "usdot" => dot(mnemonic, rd, rn, lane),
        "bfmlalb" | "bfmlalt" => fixed_wide(
            0x0fc0_f000 | (u32::from(mnemonic.ends_with('t')) << 30),
            "4s",
            "8h",
            Element::Half,
            rd,
            rn,
            lane,
        ),
        "fmlalb" | "fmlalt" => fixed_wide(
            0x0fc0_0000 | (u32::from(mnemonic.ends_with('t')) << 30),
            "8h",
            "16b",
            Element::Byte,
            rd,
            rn,
            lane,
        ),
        "fmlallbb" | "fmlallbt" | "fmlalltb" | "fmlalltt" => {
            let top = mnemonic.as_bytes()[6] == b't';
            let high_lane = mnemonic.ends_with('t');
            let opcode = 0x2f00_8000 | (u32::from(top) << 30) | (u32::from(high_lane) << 22);
            fixed_wide(opcode, "4s", "16b", Element::Byte, rd, rn, lane)
        }
        _ => {
            let upper = mnemonic.ends_with('2');
            let name = mnemonic.strip_suffix('2').unwrap_or(mnemonic);
            let (opcode, scalar, widening) = integer_opcode(name)?;
            if upper && !widening {
                return None;
            }
            integer(opcode, scalar, widening, upper, rd, rn, lane)
        }
    };
    Some(result)
}

fn integer_opcode(name: &str) -> Option<(u32, bool, bool)> {
    // Opcode, scalar form available, widening destination.
    Some(match name {
        "mla" => (0x2f00_0000, false, false),
        "mls" => (0x2f00_4000, false, false),
        "mul" => (0x0f00_8000, false, false),
        "sqdmulh" => (0x0f00_c000, true, false),
        "sqrdmulh" => (0x0f00_d000, true, false),
        "sqrdmlah" => (0x2f00_d000, true, false),
        "sqrdmlsh" => (0x2f00_f000, true, false),
        "smlal" => (0x0f00_2000, false, true),
        "smlsl" => (0x0f00_6000, false, true),
        "smull" => (0x0f00_a000, false, true),
        "umlal" => (0x2f00_2000, false, true),
        "umlsl" => (0x2f00_6000, false, true),
        "umull" => (0x2f00_a000, false, true),
        "sqdmlal" => (0x0f00_3000, true, true),
        "sqdmlsl" => (0x0f00_7000, true, true),
        "sqdmull" => (0x0f00_b000, true, true),
        _ => return None,
    })
}

fn integer(
    opcode: u32,
    scalar: bool,
    widening: bool,
    upper: bool,
    rd: &str,
    rn: &str,
    lane: &str,
) -> Result<u32, AssemblyError> {
    let (registers, size) = if widening {
        if is_simd_register(rd) {
            let rd = Arrangement::parse(rd)?;
            let rn = Arrangement::parse(rn)?;
            if rd.size != rn.size + 1 || rd.q() == 0 || (rn.q() != 0) != upper {
                return Err(AssemblyError::UnsupportedForm(
                    "Indexed widening requires the selected source half and a full wide destination",
                ));
            }
            (rn.q() | (rn.register << 5) | rd.register, rn.size)
        } else {
            let (rd, rd_size) = scalar_register(rd)?;
            let (rn, rn_size) = scalar_register(rn)?;
            if !scalar || upper || rd_size != rn_size + 1 {
                return Err(AssemblyError::UnsupportedForm(
                    "Unsupported indexed scalar widening operands",
                ));
            }
            (SCALAR | (rn << 5) | rd, rn_size)
        }
    } else {
        matching_registers(rd, rn, scalar)?
    };
    let element = match size {
        1 => Element::Half,
        2 => Element::Single,
        _ => {
            return Err(AssemblyError::UnsupportedForm(
                "Expected indexed H or S operands",
            ));
        }
    };
    Ok(opcode | (size << 22) | registers | element.encode(lane)?)
}

fn floating(opcode: u32, rd: &str, rn: &str, lane: &str) -> Result<u32, AssemblyError> {
    let (registers, size) = matching_registers(rd, rn, true)?;
    let (format, element) = match size {
        1 => (0, Element::Half),
        2 => (2, Element::Single),
        3 => (3, Element::Double),
        _ => {
            return Err(AssemblyError::UnsupportedForm(
                "Expected indexed H, S or D operands",
            ));
        }
    };
    Ok(opcode | (format << 22) | registers | element.encode(lane)?)
}

fn matching_registers(rd: &str, rn: &str, scalar: bool) -> Result<(u32, u32), AssemblyError> {
    if is_simd_register(rd) {
        let rd = Arrangement::parse(rd)?;
        let rn = rd.matching(rn)?;
        return Ok((rd.q() | (rn << 5) | rd.register, rd.size));
    }
    let (rd, rd_size) = scalar_register(rd)?;
    let (rn, rn_size) = scalar_register(rn)?;
    if !scalar || rd_size != rn_size {
        return Err(AssemblyError::UnsupportedForm(
            "Expected a supported vector arrangement or matching indexed scalar registers",
        ));
    }
    Ok((SCALAR | (rn << 5) | rd, rd_size))
}

fn half_multiply_long(opcode: u32, rd: &str, rn: &str, lane: &str) -> Result<u32, AssemblyError> {
    let rd = Arrangement::parse(rd)?;
    if rd.size != 2 {
        return Err(AssemblyError::UnsupportedForm(
            "Indexed FMLAL/FMLSL require S destinations",
        ));
    }
    let rn = shaped_as(rn, 'v', if rd.count == 2 { "2h" } else { "4h" })?;
    Ok(opcode | rd.q() | (rn << 5) | rd.register | Element::Half.encode(lane)?)
}

fn fixed_wide(
    opcode: u32,
    destination: &str,
    source: &str,
    element: Element,
    rd: &str,
    rn: &str,
    lane: &str,
) -> Result<u32, AssemblyError> {
    let rd = shaped_as(rd, 'v', destination)?;
    let rn = shaped_as(rn, 'v', source)?;
    Ok(opcode | (rn << 5) | rd | element.encode(lane)?)
}

fn dot(mnemonic: &str, rd: &str, rn: &str, lane: &str) -> Result<u32, AssemblyError> {
    let rd = Arrangement::parse(rd)?;
    let rn = Arrangement::parse(rn)?;
    if rd.q() != rn.q() {
        return Err(AssemblyError::UnsupportedForm(
            "Indexed dot product requires equal vector register widths",
        ));
    }
    let (opcode, element) = match (mnemonic, rd.size, rn.size) {
        ("fdot", 2, 0) => (0x0f00_0000, Element::ByteQuad),
        ("fdot", 1, 0) => (0x0f40_0000, Element::BytePair),
        ("fdot", 2, 1) => (0x0f40_9000, Element::HalfPair),
        ("bfdot", 2, 1) => (0x0f40_f000, Element::HalfPair),
        ("sdot", 2, 0) => (0x0f80_e000, Element::ByteQuad),
        ("udot", 2, 0) => (0x2f80_e000, Element::ByteQuad),
        ("sudot", 2, 0) => (0x0f00_f000, Element::ByteQuad),
        ("usdot", 2, 0) => (0x0f80_f000, Element::ByteQuad),
        _ => {
            return Err(AssemblyError::UnsupportedForm(
                "Unsupported indexed dot product arrangement",
            ));
        }
    };
    Ok(opcode | rd.q() | (rn.register << 5) | rd.register | element.encode(lane)?)
}

fn complex(
    rd: &str,
    rn: &str,
    lane: &str,
    rotation: &str,
    resolve: &mut impl FnMut(&str) -> Option<VirtualAddress>,
) -> Result<u32, AssemblyError> {
    let rd = Arrangement::parse(rd)?;
    let rn = rd.matching(rn)?;
    let (actual_register, actual_lane, index) = lane_parts(lane)?;
    let (element, count) = match (rd.size, rd.count) {
        (1, 4) => ("h", 2),
        (1, 8) => ("h", 4),
        (2, 4) => ("s", 2),
        _ => {
            return Err(AssemblyError::UnsupportedForm(
                "Indexed FCMLA requires 4H, 8H or 4S",
            ));
        }
    };
    let (register, index) = checked_lane(actual_register, actual_lane, index, element, 32, count)?;
    let rotation = match unsigned(rotation, 9, resolve)? {
        0 => 0,
        90 => 1,
        180 => 2,
        270 => 3,
        _ => {
            return Err(AssemblyError::UnsupportedForm(
                "FCMLA rotation must be 0, 90, 180 or 270 degrees",
            ));
        }
    };
    // H encodes its pair index in H:L. S encodes it in H alone.
    let index = if rd.size == 1 {
        split_index(index)
    } else {
        index << 11
    };
    Ok(0x2f00_1000
        | rd.q()
        | (rd.size << 22)
        | (rotation << 13)
        | index
        | (register << 16)
        | (rn << 5)
        | rd.register)
}

enum Element {
    Byte,
    Half,
    Single,
    Double,
    BytePair,
    HalfPair,
    ByteQuad,
}

impl Element {
    fn encode(self, text: &str) -> Result<u32, AssemblyError> {
        let (actual_register, actual_element, index) = lane_parts(text)?;
        let (element, registers, lanes) = match self {
            Self::Byte => ("b", 8, 16),
            Self::Half => ("h", 16, 8),
            Self::Single => ("s", 32, 4),
            Self::Double => ("d", 32, 2),
            Self::BytePair => ("2b", 16, 8),
            Self::HalfPair => ("2h", 32, 4),
            Self::ByteQuad => ("4b", 32, 4),
        };
        let (register, index) = checked_lane(
            actual_register,
            actual_element,
            index,
            element,
            registers,
            lanes,
        )?;
        let index = match self {
            // Parts of the encoded register number become index bits.
            Self::Byte => (index >> 3) << 11 | ((index >> 1) & 3) << 20 | (index & 1) << 19,
            Self::Half | Self::BytePair => (index >> 2) << 11 | (index & 3) << 20,
            Self::Single | Self::HalfPair | Self::ByteQuad => split_index(index),
            Self::Double => index << 11,
        };
        Ok((register << 16) | index)
    }
}

fn split_index(index: u32) -> u32 {
    (index >> 1) << 11 | (index & 1) << 21
}

fn checked_lane(
    register: u32,
    element: &str,
    index: &str,
    expected: &str,
    registers: u32,
    lanes: u32,
) -> Result<(u32, u32), AssemblyError> {
    if !element.eq_ignore_ascii_case(expected) {
        return Err(AssemblyError::UnsupportedForm(
            "Indexed operand element or group does not match",
        ));
    }
    if register >= registers {
        return Err(AssemblyError::OutOfRange(
            "Indexed SIMD source register is out of range",
        ));
    }
    let index = reg_index(index, lanes - 1)
        .map_err(|_| AssemblyError::OutOfRange("Indexed SIMD lane is out of range"))?;
    Ok((register, index))
}
