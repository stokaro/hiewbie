pub(in crate::assembly::aarch64) mod conversion;
pub(in crate::assembly::aarch64) mod floating;
pub(in crate::assembly::aarch64) mod indexed;
pub(in crate::assembly::aarch64) mod integer;
pub(in crate::assembly::aarch64) mod modified;
pub(in crate::assembly::aarch64) mod structure;
pub(in crate::assembly::aarch64) mod width;

use super::{element, indexed_register, shaped, shaped_as, standalone, vector};
use crate::assembly::aarch64::{
    AssemblyError, gpr, operand_count, reg_index, split_operands, unsigned,
};
use crate::formats::VirtualAddress;

pub(in crate::assembly::aarch64) fn encode(
    mnemonic: &str,
    operands: &[&str],
    resolve: &mut impl FnMut(&str) -> Option<VirtualAddress>,
) -> Result<u32, AssemblyError> {
    match (mnemonic, operands) {
        ("mov", [rd, rn]) => move_register(rd, rn),
        ("dup", [rd, rn]) => duplicate(rd, rn),
        ("ins", [rd, rn]) => insert(rd, rn),
        ("umov" | "smov", [rd, rn]) => extract(rd, rn, mnemonic == "smov", false),
        ("and" | "bic" | "orr" | "orn" | "eor" | "bsl" | "bit" | "bif", [rd, rn, rm]) => {
            let rd = Arrangement::parse(rd)?.bytes()?;
            let rn = rd.matching(rn)?;
            let rm = rd.matching(rm)?;
            let opcode = match mnemonic {
                "and" => 0x0e20_1c00,
                "bic" => 0x0e60_1c00,
                "orr" => 0x0ea0_1c00,
                "orn" => 0x0ee0_1c00,
                "eor" => 0x2e20_1c00,
                "bsl" => 0x2e60_1c00,
                "bit" => 0x2ea0_1c00,
                _ => 0x2ee0_1c00,
            };
            Ok(opcode | rd.q() | (rm << 16) | (rn << 5) | rd.register)
        }
        ("mvn" | "not" | "rbit" | "cnt", [rd, rn]) => {
            let rd = Arrangement::parse(rd)?.bytes()?;
            let rn = rd.matching(rn)?;
            let opcode = match mnemonic {
                "rbit" => 0x2e60_5800,
                "cnt" => 0x0e20_5800,
                _ => 0x2e20_5800,
            };
            Ok(opcode | rd.q() | (rn << 5) | rd.register)
        }
        ("urecpe" | "ursqrte", [rd, rn]) => {
            let rd = Arrangement::parse(rd)?;
            if rd.size != 2 {
                return Err(AssemblyError::UnsupportedForm(
                    "Unsigned reciprocal estimates require a 2S or 4S arrangement",
                ));
            }
            let rn = rd.matching(rn)?;
            let sqrt = u32::from(mnemonic == "ursqrte") << 29;
            Ok(0x0ea1_c800 | rd.q() | sqrt | (rn << 5) | rd.register)
        }
        ("rev16" | "rev32" | "rev64", [rd, rn]) => {
            let rd = Arrangement::parse(rd)?;
            let rn = rd.matching(rn)?;
            let (opcode, limit) = match mnemonic {
                "rev16" => (0x0e20_1800, 1),
                "rev32" => (0x2e20_0800, 2),
                _ => (0x0e20_0800, 3),
            };
            if rd.size >= limit {
                return Err(AssemblyError::UnsupportedForm(
                    "Reverse groups must contain at least two elements",
                ));
            }
            Ok(opcode | rd.q() | (rd.size << 22) | (rn << 5) | rd.register)
        }
        ("ext", [rd, rn, rm, index]) => {
            let rd = Arrangement::parse(rd)?.bytes()?;
            let rn = rd.matching(rn)?;
            let rm = rd.matching(rm)?;
            let index = unsigned(index, if rd.count == 16 { 4 } else { 3 }, resolve)? as u32;
            Ok(0x2e00_0000 | rd.q() | (rm << 16) | (index << 11) | (rn << 5) | rd.register)
        }
        ("tbl" | "tbx", [rd, table, rm]) => {
            let rd = Arrangement::parse(rd)?.bytes()?;
            let rm = rd.matching(rm)?;
            let (rn, count) = table_registers(table)?;
            let extend = u32::from(mnemonic == "tbx") << 12;
            Ok(0x0e00_0000
                | rd.q()
                | (rm << 16)
                | ((count - 1) << 13)
                | extend
                | (rn << 5)
                | rd.register)
        }
        ("zip1" | "zip2" | "uzp1" | "uzp2" | "trn1" | "trn2", [rd, rn, rm]) => {
            let rd = Arrangement::parse(rd)?;
            let rn = rd.matching(rn)?;
            let rm = rd.matching(rm)?;
            let opcode = match mnemonic {
                "uzp1" => 0x1800,
                "trn1" => 0x2800,
                "zip1" => 0x3800,
                "uzp2" => 0x5800,
                "trn2" => 0x6800,
                _ => 0x7800,
            };
            Ok(0x0e00_0000
                | rd.q()
                | (rd.size << 22)
                | (rm << 16)
                | opcode
                | (rn << 5)
                | rd.register)
        }
        _ => operand_count(),
    }
}

struct Arrangement {
    register: u32,
    count: u32,
    size: u32,
}

impl Arrangement {
    fn parse(text: &str) -> Result<Self, AssemblyError> {
        let (register, count, size, sve) = vector(text)?;
        if sve {
            return Err(AssemblyError::UnsupportedForm(
                "Expected an Advanced SIMD V register",
            ));
        }
        Ok(Self {
            register,
            count,
            size,
        })
    }

    fn with_single_doubleword(text: &str) -> Result<Self, AssemblyError> {
        let (register, arrangement) = shaped(text, 'v', 31)?;
        if arrangement.eq_ignore_ascii_case("1d") {
            return Ok(Self {
                register,
                count: 1,
                size: 3,
            });
        }
        Self::parse(text)
    }

    fn q(&self) -> u32 {
        u32::from(self.count << self.size == 16) << 30
    }

    fn bytes(self) -> Result<Self, AssemblyError> {
        if self.size == 0 {
            Ok(self)
        } else {
            Err(AssemblyError::UnsupportedForm(
                "This operation requires an 8B or 16B arrangement",
            ))
        }
    }

    fn matching(&self, source: &str) -> Result<u32, AssemblyError> {
        self.same_shape(Self::parse(source)?)
    }

    fn same_shape(&self, other: Self) -> Result<u32, AssemblyError> {
        if (self.count, self.size) == (other.count, other.size) {
            Ok(other.register)
        } else {
            Err(AssemblyError::UnsupportedForm(
                "Advanced SIMD arrangements must match",
            ))
        }
    }
}

struct Lane {
    register: u32,
    size: u32,
    index: u32,
}

fn lane_parts(text: &str) -> Result<(u32, &str, &str), AssemblyError> {
    indexed_register(text, 'v')
}

impl Lane {
    fn parse(text: &str) -> Result<Self, AssemblyError> {
        let (register, size, index) = lane_parts(text)?;
        let size = element(size)?;
        let index = reg_index(index, (16 >> size) - 1)
            .map_err(|_| AssemblyError::OutOfRange("Invalid Advanced SIMD lane index"))?;
        Ok(Self {
            register,
            size,
            index,
        })
    }

    fn selector(&self) -> u32 {
        ((self.index << 1) | 1) << self.size
    }

    fn match_size(&self, size: u32) -> Result<(), AssemblyError> {
        if self.size == size {
            Ok(())
        } else {
            Err(AssemblyError::UnsupportedForm(
                "Advanced SIMD element sizes must match",
            ))
        }
    }
}

fn move_register(rd: &str, rn: &str) -> Result<u32, AssemblyError> {
    if rd.contains('[') {
        return insert(rd, rn);
    }
    if rn.contains('[') {
        if matches!(rd.as_bytes().first(), Some(b'x' | b'X' | b'w' | b'W'))
            || rd.eq_ignore_ascii_case("fp")
            || rd.eq_ignore_ascii_case("lr")
        {
            return extract(rd, rn, false, true);
        }
        return duplicate_scalar(rd, Lane::parse(rn)?);
    }
    let rd = Arrangement::with_single_doubleword(rd)?;
    let rn = rd.same_shape(Arrangement::with_single_doubleword(rn)?)?;
    Ok(0x0ea0_1c00 | rd.q() | (rn << 16) | (rn << 5) | rd.register)
}

fn duplicate(rd: &str, rn: &str) -> Result<u32, AssemblyError> {
    if rn.contains('[') {
        let lane = Lane::parse(rn)?;
        if !rd.contains('.') {
            return duplicate_scalar(rd, lane);
        }
        let rd = Arrangement::parse(rd)?;
        lane.match_size(rd.size)?;
        return Ok(0x0e00_0400
            | rd.q()
            | (lane.selector() << 16)
            | (lane.register << 5)
            | rd.register);
    }
    let rd = Arrangement::parse(rd)?;
    let rn = general_input(rn, rd.size)?;
    Ok(0x0e00_0c00 | rd.q() | (1 << (16 + rd.size)) | (rn << 5) | rd.register)
}

fn duplicate_scalar(rd: &str, lane: Lane) -> Result<u32, AssemblyError> {
    let (register, size) = scalar_register(rd)?;
    lane.match_size(size)?;
    Ok(0x5e00_0400 | (lane.selector() << 16) | (lane.register << 5) | register)
}

fn scalar_register(text: &str) -> Result<(u32, u32), AssemblyError> {
    let (kind, _) = text
        .split_at_checked(1)
        .ok_or(AssemblyError::Syntax("Expected a scalar SIMD&FP register"))?;
    let size = element(kind)?;
    let register = standalone(text, kind.as_bytes()[0].to_ascii_lowercase() as char, 31)?;
    Ok((register, size))
}

fn insert(rd: &str, rn: &str) -> Result<u32, AssemblyError> {
    let rd = Lane::parse(rd)?;
    let fields = (rd.selector() << 16) | rd.register;
    if rn.contains('[') {
        let rn = Lane::parse(rn)?;
        rn.match_size(rd.size)?;
        return Ok(0x6e00_0400 | fields | (rn.index << (11 + rd.size)) | (rn.register << 5));
    }
    let rn = general_input(rn, rd.size)?;
    Ok(0x4e00_1c00 | fields | (rn << 5))
}

fn extract(rd: &str, rn: &str, signed: bool, mov: bool) -> Result<u32, AssemblyError> {
    let rd = gpr(rd)?.plain()?;
    let rn = Lane::parse(rn)?;
    let valid = match (signed, mov, rd.wide) {
        (true, _, false) => rn.size < 2,
        (true, _, true) => rn.size < 3,
        (false, _, true) => rn.size == 3,
        (false, true, false) => rn.size == 2,
        (false, false, false) => rn.size < 3,
    };
    if !valid {
        return Err(AssemblyError::UnsupportedForm(
            "General destination width does not match the lane transfer",
        ));
    }
    let opcode = if signed { 0x0e00_2c00 } else { 0x0e00_3c00 };
    Ok(opcode | (u32::from(rd.wide) << 30) | (rn.selector() << 16) | (rn.register << 5) | rd.index)
}

fn general_input(source: &str, size: u32) -> Result<u32, AssemblyError> {
    let register = gpr(source)?.plain()?;
    if register.wide != (size == 3) {
        return Err(AssemblyError::UnsupportedForm(
            "This element requires W for B/H/S or X for D",
        ));
    }
    Ok(register.index)
}

fn table_registers(text: &str) -> Result<(u32, u32), AssemblyError> {
    let list = text
        .strip_prefix('{')
        .and_then(|text| text.strip_suffix('}'))
        .ok_or(AssemblyError::Syntax(
            "Expected SIMD table registers in braces",
        ))?;
    let error =
        AssemblyError::UnsupportedForm("SIMD tables require one to four consecutive 16B registers");
    if let Some((first, last)) = list.split_once('-') {
        let first = shaped_as(first.trim(), 'v', "16b")?;
        let last = shaped_as(last.trim(), 'v', "16b")?;
        let count = (last + 32 - first) % 32 + 1;
        return if count <= 4 {
            Ok((first, count))
        } else {
            Err(error)
        };
    }

    let registers = split_operands(list)?;
    let [first, rest @ ..] = registers.as_slice() else {
        return Err(error);
    };
    if registers.len() > 4 {
        return Err(error);
    }
    let first = shaped_as(first, 'v', "16b")?;
    for (index, register) in rest.iter().enumerate() {
        if shaped_as(register, 'v', "16b")? != (first + index as u32 + 1) % 32 {
            return Err(error);
        }
    }
    Ok((first, registers.len() as u32))
}
