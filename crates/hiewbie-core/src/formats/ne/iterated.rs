//! Bounded inspection of NE repetition records.

pub(in crate::formats) fn walk(
    mut input: &[u8],
    limit: usize,
    mut pattern: impl FnMut(&[u8], usize),
) -> Result<usize, &'static str> {
    let mut expanded = 0;
    while !input.is_empty() {
        let ([a, b, c, d], rest) = input
            .split_first_chunk::<4>()
            .ok_or("truncated NE iteration header")?;
        let count = usize::from(u16::from_le_bytes([*a, *b]));
        let len = usize::from(u16::from_le_bytes([*c, *d]));
        if count == 0 || len == 0 {
            return Err("empty NE iteration record");
        }
        let (bytes, next) = rest
            .split_at_checked(len)
            .ok_or("truncated NE iteration pattern")?;
        let size = count
            .checked_mul(len)
            .ok_or("NE iteration length overflows")?;
        if size > limit - expanded {
            return Err("NE iterated data exceeds the segment allocation");
        }
        pattern(bytes, count);
        expanded += size;
        input = next;
    }
    Ok(expanded)
}

pub(in crate::formats) fn expand(
    input: &[u8],
    expected_len: usize,
) -> Result<Vec<u8>, &'static str> {
    let mut output = Vec::with_capacity(expected_len);
    let len = walk(input, expected_len, |bytes, count| {
        for _ in 0..count {
            output.extend_from_slice(bytes);
        }
    })?;
    if len != expected_len {
        return Err("NE iteration length changed");
    }
    Ok(output)
}
