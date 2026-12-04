use super::{element, indexed_register, shaped, shaped_as, standalone};
use crate::assembly::aarch64::{AssemblyError, operand_count, reg_index, split_operands, unsigned};
use crate::formats::VirtualAddress;

#[derive(Clone, Copy)]
enum Register {
    Scalar(char),
    Vector(char, &'static str),
}

const Q: Register = Register::Scalar('q');
const S: Register = Register::Scalar('s');
const V16B: Register = Register::Vector('v', "16b");
const V4S: Register = Register::Vector('v', "4s");
const V2D: Register = Register::Vector('v', "2d");
const ZB: Register = Register::Vector('z', "b");
const ZH: Register = Register::Vector('z', "h");
const ZS: Register = Register::Vector('z', "s");
const ZD: Register = Register::Vector('z', "d");
const ZQ: Register = Register::Vector('z', "q");

pub(in crate::assembly::aarch64) fn encode(
    mnemonic: &str,
    operands: &[&str],
    resolve: &mut impl FnMut(&str) -> Option<VirtualAddress>,
) -> Result<u32, AssemblyError> {
    match operands.first().and_then(|rd| rd.as_bytes().first()) {
        Some(b'{') => grouped(mnemonic, operands),
        Some(b'z' | b'Z') => scalable(mnemonic, operands, resolve),
        _ => simd(mnemonic, operands, resolve),
    }
}

fn registers(base: u32, layout: &[Register], operands: &[&str]) -> Result<u32, AssemblyError> {
    if operands.len() != layout.len() {
        return operand_count();
    }
    let mut word = base;
    for ((operand, register), shift) in operands.iter().zip(layout).zip([0, 5, 16, 10]) {
        let index = match *register {
            Register::Scalar(prefix) => standalone(operand, prefix, 31)?,
            Register::Vector(prefix, arrangement) => shaped_as(operand, prefix, arrangement)?,
        };
        word |= index << shift;
    }
    Ok(word)
}

fn simd(
    mnemonic: &str,
    operands: &[&str],
    resolve: &mut impl FnMut(&str) -> Option<VirtualAddress>,
) -> Result<u32, AssemblyError> {
    let (base, layout): (u32, &[Register]) = match mnemonic {
        "aese" => (0x4e28_4800, &[V16B, V16B]),
        "aesd" => (0x4e28_5800, &[V16B, V16B]),
        "aesmc" => (0x4e28_6800, &[V16B, V16B]),
        "aesimc" => (0x4e28_7800, &[V16B, V16B]),
        "sha1c" => (0x5e00_0000, &[Q, S, V4S]),
        "sha1p" => (0x5e00_1000, &[Q, S, V4S]),
        "sha1m" => (0x5e00_2000, &[Q, S, V4S]),
        "sha1h" => (0x5e28_0800, &[S, S]),
        "sha1su0" => (0x5e00_3000, &[V4S, V4S, V4S]),
        "sha1su1" => (0x5e28_1800, &[V4S, V4S]),
        "sha256h" => (0x5e00_4000, &[Q, Q, V4S]),
        "sha256h2" => (0x5e00_5000, &[Q, Q, V4S]),
        "sha256su0" => (0x5e28_2800, &[V4S, V4S]),
        "sha256su1" => (0x5e00_6000, &[V4S, V4S, V4S]),
        "sha512h" => (0xce60_8000, &[Q, Q, V2D]),
        "sha512h2" => (0xce60_8400, &[Q, Q, V2D]),
        "sha512su0" => (0xcec0_8000, &[V2D, V2D]),
        "sha512su1" => (0xce60_8800, &[V2D, V2D, V2D]),
        "eor3" => (0xce00_0000, &[V16B, V16B, V16B, V16B]),
        "bcax" => (0xce20_0000, &[V16B, V16B, V16B, V16B]),
        "rax1" => (0xce60_8c00, &[V2D, V2D, V2D]),
        "xar" => return xar(operands, resolve),
        "sm3ss1" => (0xce40_0000, &[V4S, V4S, V4S, V4S]),
        "sm3partw1" => (0xce60_c000, &[V4S, V4S, V4S]),
        "sm3partw2" => (0xce60_c400, &[V4S, V4S, V4S]),
        "sm3tt1a" | "sm3tt1b" | "sm3tt2a" | "sm3tt2b" => return sm3_round(mnemonic, operands),
        "sm4e" => (0xcec0_8400, &[V4S, V4S]),
        "sm4ekey" => (0xce60_c800, &[V4S, V4S, V4S]),
        _ => {
            return Err(AssemblyError::UnsupportedForm(
                "Unsupported Advanced SIMD cryptographic form",
            ));
        }
    };
    registers(base, layout, operands)
}

fn xar(
    operands: &[&str],
    resolve: &mut impl FnMut(&str) -> Option<VirtualAddress>,
) -> Result<u32, AssemblyError> {
    let [rd, rn, rm, rotation] = operands else {
        return operand_count();
    };
    if !rotation.starts_with('#') {
        return Err(AssemblyError::Syntax("Expected a #rotation for XAR"));
    }
    let rotation = unsigned(rotation, 6, resolve)? as u32;
    registers(0xce80_0000 | (rotation << 10), &[V2D; 3], &[rd, rn, rm])
}

fn sm3_round(mnemonic: &str, operands: &[&str]) -> Result<u32, AssemblyError> {
    let [rd, rn, lane] = operands else {
        return operand_count();
    };
    let (rm, layout, index) = indexed_register(lane, 'v')?;
    if !layout.eq_ignore_ascii_case("s") {
        return Err(AssemblyError::UnsupportedForm(
            "SM3 round requires an indexed S element",
        ));
    }
    let index = reg_index(index, 3)
        .map_err(|_| AssemblyError::OutOfRange("SM3 round lane must be 0 through 3"))?;
    let op = match mnemonic {
        "sm3tt1a" => 0,
        "sm3tt1b" => 1,
        "sm3tt2a" => 2,
        _ => 3,
    };
    let base = 0xce40_8000 | (rm << 16) | (index << 12) | (op << 10);
    registers(base, &[V4S; 2], &[rd, rn])
}

fn scalable(
    mnemonic: &str,
    operands: &[&str],
    resolve: &mut impl FnMut(&str) -> Option<VirtualAddress>,
) -> Result<u32, AssemblyError> {
    match (mnemonic, operands) {
        ("aese" | "aesd" | "sm4e", [rd, first, rn]) => {
            let (base, layout) = match mnemonic {
                "aese" => (0x4522_e000, "b"),
                "aesd" => (0x4522_e400, "b"),
                _ => (0x4523_e000, "s"),
            };
            let rd = destructive_register(rd, first, layout)?;
            let rn = shaped_as(rn, 'z', layout)?;
            Ok(base | (rn << 5) | rd)
        }
        ("aesmc" | "aesimc", [rd, first]) => {
            let rd = destructive_register(rd, first, "b")?;
            Ok(0x4520_e000 | (u32::from(mnemonic == "aesimc") << 10) | rd)
        }
        ("eor3" | "bcax" | "bsl" | "bsl1n" | "bsl2n" | "nbsl", [rd, first, rm, rk]) => {
            let rd = destructive_register(rd, first, "d")?;
            let base = match mnemonic {
                "eor3" => 0x0420_3800,
                "bcax" => 0x0460_3800,
                "bsl" => 0x0420_3c00,
                "bsl1n" => 0x0460_3c00,
                "bsl2n" => 0x04a0_3c00,
                _ => 0x04e0_3c00,
            };
            let rm = shaped_as(rm, 'z', "d")?;
            let rk = shaped_as(rk, 'z', "d")?;
            Ok(base | (rm << 16) | (rk << 5) | rd)
        }
        ("xar", [rd, first, rm, rotation]) => scalable_xar(rd, first, rm, rotation, resolve),
        ("eorbt" | "eortb" | "bext" | "bdep" | "bgrp", [rd, rn, rm]) => {
            let (rd, layout) = shaped(rd, 'z', 31)?;
            let size = element(layout)?;
            let rn = shaped_as(rn, 'z', layout)?;
            let rm = shaped_as(rm, 'z', layout)?;
            let base = match mnemonic {
                "eorbt" => 0x4500_9000,
                "eortb" => 0x4500_9400,
                "bext" => 0x4500_b000,
                "bdep" => 0x4500_b400,
                _ => 0x4500_b800,
            };
            Ok(base | (size << 22) | (rm << 16) | (rn << 5) | rd)
        }
        ("rax1", _) => registers(0x4520_f400, &[ZD; 3], operands),
        ("sm4ekey", _) => registers(0x4520_f000, &[ZS; 3], operands),
        ("pmul", _) => registers(0x0420_6400, &[ZB; 3], operands),
        ("pmullb" | "pmullt", [rd, _, _]) => {
            let (size, layout) = match rd.as_bytes().last().map(u8::to_ascii_lowercase) {
                Some(b'h') => (1, [ZH, ZB, ZB]),
                Some(b'd') => (3, [ZD, ZS, ZS]),
                Some(b'q') => (0, [ZQ, ZD, ZD]),
                _ => {
                    return Err(AssemblyError::UnsupportedForm(
                        "SVE polynomial widening requires H, D or Q destinations",
                    ));
                }
            };
            let top = u32::from(mnemonic == "pmullt") << 10;
            registers(0x4500_6800 | (size << 22) | top, &layout, operands)
        }
        _ => operand_count(),
    }
}

fn scalable_xar(
    rd: &str,
    first: &str,
    rm: &str,
    rotation: &str,
    resolve: &mut impl FnMut(&str) -> Option<VirtualAddress>,
) -> Result<u32, AssemblyError> {
    let (rd, layout) = shaped(rd, 'z', 31)?;
    let width = 8 << element(layout)?;
    let first = shaped_as(first, 'z', layout)?;
    if rd != first {
        return Err(AssemblyError::UnsupportedForm(
            "SVE XAR destination and first source must be the same Z register",
        ));
    }
    let rm = shaped_as(rm, 'z', layout)?;
    let count = rotation
        .strip_prefix('#')
        .ok_or(AssemblyError::Syntax("Expected a #rotation for XAR"))?;
    // The SVE decoder uses decimal rotation counts, including the full width.
    let count = match count.parse::<u32>() {
        Ok(count) => count,
        Err(_) => unsigned(count, 7, resolve)? as u32,
    };
    if !(1..=width).contains(&count) {
        return Err(AssemblyError::OutOfRange(
            "SVE XAR rotation must be 1 through the element width",
        ));
    }
    let encoded = 2 * width - count;
    Ok(0x0420_3400 | ((encoded & 0x60) << 17) | ((encoded & 31) << 16) | (rm << 5) | rd)
}

fn destructive_register(rd: &str, first: &str, layout: &str) -> Result<u32, AssemblyError> {
    let rd = shaped_as(rd, 'z', layout)?;
    let first = shaped_as(first, 'z', layout)?;
    if rd != first {
        return Err(AssemblyError::UnsupportedForm(
            "SVE cryptographic destination and first source must be the same Z register",
        ));
    }
    Ok(rd)
}

fn grouped(mnemonic: &str, operands: &[&str]) -> Result<u32, AssemblyError> {
    let [rd, rn, rm] = operands else {
        return operand_count();
    };
    match mnemonic {
        "aese" | "aesd" | "aesemc" | "aesdimc" => {
            let (rd, count) = group(rd, "b")?;
            let first = group(rn, "b")?;
            if first != (rd, count) {
                return Err(AssemblyError::UnsupportedForm(
                    "SVE AES destination and first source must be the same register group",
                ));
            }
            let (source, layout, lane) = indexed_register(rm, 'z')?;
            if !layout.eq_ignore_ascii_case("q") {
                return Err(AssemblyError::UnsupportedForm(
                    "SVE AES requires an indexed Q element",
                ));
            }
            let lane = reg_index(lane, 3)
                .map_err(|_| AssemblyError::OutOfRange("SVE AES lane must be 0 through 3"))?;
            let mix = u32::from(matches!(mnemonic, "aesemc" | "aesdimc")) << 16;
            let decrypt = u32::from(matches!(mnemonic, "aesd" | "aesdimc")) << 10;
            let group_size = u32::from(count == 4) << 18;
            Ok(0x4522_e800 | mix | decrypt | group_size | (lane << 19) | (source << 5) | rd)
        }
        "pmull" | "pmlal" => {
            let (rd, count) = group(rd, "q")?;
            if count != 2 {
                return Err(AssemblyError::UnsupportedForm(
                    "SVE multi-vector polynomial multiply requires two destination registers",
                ));
            }
            let rn = shaped_as(rn, 'z', "d")?;
            let rm = shaped_as(rm, 'z', "d")?;
            let accumulate = u32::from(mnemonic == "pmlal") << 10;
            Ok(0x4520_f800 | accumulate | (rm << 16) | (rn << 5) | rd)
        }
        _ => Err(AssemblyError::UnsupportedForm(
            "Unsupported grouped SVE cryptographic form",
        )),
    }
}

fn group(operand: &str, layout: &str) -> Result<(u32, u32), AssemblyError> {
    let list = operand
        .strip_prefix('{')
        .and_then(|operand| operand.strip_suffix('}'))
        .ok_or(AssemblyError::Syntax(
            "Expected a braced SVE register group",
        ))?;
    let (start, count) = if let Some((first, last)) = list.split_once('-') {
        let start = shaped_as(first.trim(), 'z', layout)?;
        let end = shaped_as(last.trim(), 'z', layout)?;
        let count = end
            .checked_sub(start)
            .ok_or(AssemblyError::UnsupportedForm(
                "SVE register range must be consecutive and must not wrap",
            ))?
            + 1;
        (start, count)
    } else {
        let members = split_operands(list)?;
        let mut members = members.into_iter();
        let start = shaped_as(
            members
                .next()
                .ok_or(AssemblyError::Syntax("Empty SVE register group"))?,
            'z',
            layout,
        )?;
        let count = members.len() as u32 + 1;
        for (index, member) in (start + 1..).zip(members) {
            if shaped_as(member, 'z', layout)? != index {
                return Err(AssemblyError::UnsupportedForm(
                    "SVE register group must be consecutive",
                ));
            }
        }
        (start, count)
    };
    if !matches!(count, 2 | 4) || !start.is_multiple_of(count) {
        return Err(AssemblyError::UnsupportedForm(
            "SVE register group must contain two or four registers aligned to its size",
        ));
    }
    Ok((start, count))
}
