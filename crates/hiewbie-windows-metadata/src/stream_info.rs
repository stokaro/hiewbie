use std::io;

const HEADER_BYTES: usize = 24;
const MAX_NAMED_STREAMS: usize = 256;
const COLON: u16 = b':' as u16;
const DATA_TYPE: &[u16] = &[
    COLON,
    b'$' as u16,
    b'D' as u16,
    b'A' as u16,
    b'T' as u16,
    b'A' as u16,
];

#[derive(Debug, Eq, Ord, PartialEq, PartialOrd)]
pub struct StreamInfo {
    /// A validated `:name:$DATA` suffix in the original Windows code units.
    pub(super) suffix: Vec<u16>,
    pub(super) len: u64,
}

#[cfg(windows)]
impl StreamInfo {
    pub fn suffix(&self) -> &[u16] {
        &self.suffix
    }

    pub fn length(&self) -> u64 {
        self.len
    }
}

pub(super) fn parse(mut input: &[u8]) -> io::Result<Vec<StreamInfo>> {
    let mut streams = Vec::new();
    loop {
        let Some((header, tail)) = input.split_first_chunk::<HEADER_BYTES>() else {
            return Err(invalid());
        };
        let next = u32::from_le_bytes(header[..4].try_into().map_err(|_| invalid())?) as usize;
        let name_len = u32::from_le_bytes(header[4..8].try_into().map_err(|_| invalid())?) as usize;
        let length = i64::from_le_bytes(header[8..16].try_into().map_err(|_| invalid())?);
        let len = u64::try_from(length).map_err(|_| invalid())?;
        if !name_len.is_multiple_of(2) || name_len > tail.len() {
            return Err(invalid());
        }
        if next != 0
            && (!next.is_multiple_of(8) || next < HEADER_BYTES + name_len || next >= input.len())
        {
            return Err(invalid());
        }
        let suffix: Vec<u16> = tail[..name_len]
            .chunks_exact(2)
            .map(|unit| u16::from_le_bytes([unit[0], unit[1]]))
            .collect();
        let Some(name) = suffix
            .strip_prefix(&[COLON])
            .and_then(|name| name.strip_suffix(DATA_TYPE))
        else {
            return Err(invalid());
        };
        if name
            .iter()
            .any(|unit| [0, COLON, b'/' as u16, b'\\' as u16].contains(unit))
        {
            return Err(invalid());
        }
        if !name.is_empty() {
            if streams.len() == MAX_NAMED_STREAMS {
                return Err(io::Error::other(
                    "more than 256 named streams cannot be preserved",
                ));
            }
            streams.push(StreamInfo { suffix, len });
        }
        if next == 0 {
            break;
        }
        input = &input[next..];
    }
    streams.sort_unstable();
    if streams
        .windows(2)
        .any(|pair| pair[0].suffix == pair[1].suffix)
    {
        return Err(invalid());
    }
    Ok(streams)
}

fn invalid() -> io::Error {
    io::Error::new(
        io::ErrorKind::InvalidData,
        "invalid Windows file stream information",
    )
}

#[cfg(test)]
mod tests;
