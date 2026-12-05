//! Bounded LE and LX page expansion. File and virtual mappings remain separate.

mod sixpack;

use crate::formats::compressed::{CompressedSection, Compression};

pub(in crate::formats) fn expand(
    source: CompressedSection,
    input: &[u8],
) -> Result<Vec<u8>, &'static str> {
    let mut bytes = match source.encoding {
        Compression::LeIterated(size) => iterated(input, size as usize, size as usize),
        Compression::LxIterated(size) => iterated(input, size as usize, size as usize / 2),
        Compression::LxExepack2(size) => exepack2(input, size as usize),
        Compression::LxSixPack(size) => sixpack::expand(input, size as usize),
        _ => return Err("unsupported linear executable packed page encoding"),
    }?;
    bytes.truncate(source.decoded_len as usize);
    Ok(bytes)
}

pub(in crate::formats) fn iterated(
    mut input: &[u8],
    page_len: usize,
    pattern_limit: usize,
) -> Result<Vec<u8>, &'static str> {
    let mut output = Vec::with_capacity(page_len);
    while !input.is_empty() {
        let count = read_word(&mut input)?;
        if count == 0 {
            check_padding(input)?;
            break;
        }
        let len = read_word(&mut input)?;
        if len == 0 || len > pattern_limit {
            return Err("invalid iteration pattern size");
        }
        let pattern = take(&mut input, len)?;
        let written = count.checked_mul(len).ok_or("iteration size overflows")?;
        check_output(&output, written, page_len)?;
        for _ in 0..count {
            output.extend_from_slice(pattern);
        }
    }
    output.resize(page_len, 0);
    Ok(output)
}

pub(in crate::formats) fn exepack2(
    mut input: &[u8],
    page_len: usize,
) -> Result<Vec<u8>, &'static str> {
    let mut output = Vec::with_capacity(page_len);
    while !input.is_empty() {
        let tag = take(&mut input, 1)?[0];
        if tag & 3 == 0 {
            let roots = usize::from(tag >> 2);
            if roots != 0 {
                append_roots(&mut input, &mut output, roots, page_len)?;
                continue;
            }
            let count = usize::from(take(&mut input, 1)?[0]);
            if count == 0 {
                check_padding(input)?;
                break;
            }
            let byte = take(&mut input, 1)?[0];
            check_output(&output, count, page_len)?;
            output.resize(output.len() + count, byte);
            continue;
        }
        let next = u16::from(take(&mut input, 1)?[0]);
        let header = u16::from(tag) | (next << 8);
        let (roots, length, distance) = match tag & 3 {
            1 => ((header >> 2) & 3, ((header >> 4) & 7) + 3, header >> 7),
            2 => (0, ((header >> 2) & 3) + 3, header >> 4),
            _ => {
                let high = u16::from(take(&mut input, 1)?[0]);
                // The long token stores the copy length directly.
                (
                    (header >> 2) & 15,
                    (header >> 6) & 63,
                    (header >> 12) | (high << 4),
                )
            }
        };
        append_roots(&mut input, &mut output, usize::from(roots), page_len)?;
        let length = usize::from(length);
        let distance = usize::from(distance);
        if length == 0 {
            continue;
        }
        if distance == 0 || distance > output.len() {
            return Err("invalid LX EXEPACK2 back-reference distance");
        }
        check_output(&output, length, page_len)?;
        for _ in 0..length {
            output.push(output[output.len() - distance]);
        }
    }
    output.resize(page_len, 0);
    Ok(output)
}

fn append_roots(
    input: &mut &[u8],
    output: &mut Vec<u8>,
    count: usize,
    page_len: usize,
) -> Result<(), &'static str> {
    check_output(output, count, page_len)?;
    output.extend_from_slice(take(input, count)?);
    Ok(())
}

fn read_word(input: &mut &[u8]) -> Result<usize, &'static str> {
    let word = take(input, 2)?;
    Ok(usize::from(u16::from_le_bytes([word[0], word[1]])))
}

fn take<'a>(input: &mut &'a [u8], count: usize) -> Result<&'a [u8], &'static str> {
    let (value, rest) = input
        .split_at_checked(count)
        .ok_or("truncated LX packed page")?;
    *input = rest;
    Ok(value)
}

fn check_output(output: &[u8], count: usize, page_len: usize) -> Result<(), &'static str> {
    if count > page_len - output.len() {
        return Err("LX packed data expands beyond the page size");
    }
    Ok(())
}

fn check_padding(input: &[u8]) -> Result<(), &'static str> {
    if input.iter().any(|&byte| byte != 0) {
        return Err("nonzero data after LX packed page terminator");
    }
    Ok(())
}
