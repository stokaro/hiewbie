use super::{Arrangement, element, shaped};
use crate::assembly::aarch64::{
    AssemblyError, gpr, operand_count, reg_index, split_operands, unsigned,
};
use crate::formats::VirtualAddress;

pub(in crate::assembly::aarch64) fn encode(
    mnemonic: &str,
    operands: &[&str],
    resolve: &mut impl FnMut(&str) -> Option<VirtualAddress>,
) -> Result<u32, AssemblyError> {
    let ([list, base] | [list, base, _]) = operands else {
        return operand_count();
    };
    let structures = u32::from(mnemonic.as_bytes()[2] - b'0');
    let load = u32::from(mnemonic.starts_with("ld")) << 22;
    let replicate = mnemonic.ends_with('r');
    let (list, suffix) = list
        .strip_prefix('{')
        .and_then(|list| list.split_once('}'))
        .ok_or(AssemblyError::Syntax(
            "Expected SIMD structure registers in braces",
        ))?;
    let (first, count) = register_list(list)?;
    let suffix = suffix.trim();

    let (fields, increment) = if replicate {
        if !suffix.is_empty() || count != structures {
            return Err(AssemblyError::UnsupportedForm(
                "SIMD replicate loads require one arranged vector per structure element",
            ));
        }
        let rt = Arrangement::with_single_doubleword(first)?;
        (
            0x0d00_c000 | rt.q() | single_count(structures) | (rt.size << 10) | rt.register,
            count << rt.size,
        )
    } else if suffix.is_empty() {
        let rt = Arrangement::with_single_doubleword(first)?;
        let opcode = match (structures, count) {
            (1, 1) => 7,
            (1, 2) => 10,
            (1, 3) => 6,
            (1, 4) => 2,
            (2, 2) => 8,
            (3, 3) => 4,
            (4, 4) => 0,
            _ => {
                return Err(AssemblyError::UnsupportedForm(
                    "SIMD structure count must match the instruction",
                ));
            }
        };
        if structures != 1 && rt.count == 1 {
            return Err(AssemblyError::UnsupportedForm(
                "1D is reserved for interleaved full-vector structures",
            ));
        }
        (
            0x0c00_0000 | rt.q() | (opcode << 12) | (rt.size << 10) | rt.register,
            count * (rt.count << rt.size),
        )
    } else {
        if count != structures {
            return Err(AssemblyError::UnsupportedForm(
                "SIMD structure lane count must match the instruction",
            ));
        }
        let (rt, size) = shaped(first, 'v', 31)?;
        let size = element(size)?;
        let lane = suffix
            .strip_prefix('[')
            .and_then(|text| text.strip_suffix(']'))
            .ok_or(AssemblyError::Syntax(
                "Expected a SIMD structure lane index",
            ))?;
        let lane = reg_index(lane.trim(), (16 >> size) - 1)
            .map_err(|_| AssemblyError::OutOfRange("Invalid SIMD structure lane index"))?;
        let byte = lane << size;
        // The byte offset is encoded as Q:S:size. D lanes also set size[0].
        let index = ((byte & 8) << 27) | ((byte & 7) << 10) | (u32::from(size == 3) << 10);
        (
            0x0d00_0000 | index | (size.min(2) << 14) | single_count(structures) | rt,
            count << size,
        )
    };
    Ok(fields | load | address(base, operands.get(2).copied(), increment, resolve)?)
}

fn single_count(structures: u32) -> u32 {
    let count = structures - 1;
    ((count & 1) << 21) | ((count & 2) << 12)
}

fn register_list(list: &str) -> Result<(&str, u32), AssemblyError> {
    let error = AssemblyError::UnsupportedForm(
        "SIMD structures require consecutive registers with matching arrangements",
    );
    if let Some((first, last)) = list.split_once('-') {
        let first = first.trim();
        let (start, arrangement) = shaped(first, 'v', 31)?;
        let (end, end_arrangement) = shaped(last.trim(), 'v', 31)?;
        let count = (end + 32 - start) % 32 + 1;
        if !(2..=4).contains(&count) || !arrangement.eq_ignore_ascii_case(end_arrangement) {
            return Err(error);
        }
        return Ok((first, count));
    }

    let registers = split_operands(list)?;
    let [first, rest @ ..] = registers.as_slice() else {
        return Err(error);
    };
    if registers.len() > 4 {
        return Err(error);
    }
    let (start, arrangement) = shaped(first, 'v', 31)?;
    for (index, register) in rest.iter().enumerate() {
        let (next, next_arrangement) = shaped(register, 'v', 31)?;
        if next != (start + index as u32 + 1) % 32
            || !arrangement.eq_ignore_ascii_case(next_arrangement)
        {
            return Err(error);
        }
    }
    Ok((first, registers.len() as u32))
}

fn address(
    base: &str,
    post: Option<&str>,
    increment: u32,
    resolve: &mut impl FnMut(&str) -> Option<VirtualAddress>,
) -> Result<u32, AssemblyError> {
    let base = base
        .strip_prefix('[')
        .and_then(|text| text.strip_suffix(']'))
        .filter(|text| !text.contains(','))
        .ok_or(AssemblyError::Syntax(
            "Expected a bracketed SIMD structure base register",
        ))?;
    let base = gpr(base.trim())?.address()?.index << 5;
    let Some(post) = post else {
        return Ok(base);
    };
    let index = if post.starts_with(|ch: char| ch.is_ascii_digit() || "#+-@".contains(ch)) {
        if unsigned(post, 7, resolve)? != u64::from(increment) {
            return Err(AssemblyError::OutOfRange(
                "SIMD structure post-index immediate must equal the bytes transferred",
            ));
        }
        31
    } else {
        let index = gpr(post)?;
        if !index.wide || index.index == 31 {
            return Err(AssemblyError::UnsupportedForm(
                "SIMD structure post-index requires a numbered X register",
            ));
        }
        index.index
    };
    Ok((1 << 23) | (index << 16) | base)
}
