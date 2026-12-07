//! Pinned stateless multibyte mappings with strict inverses and bounded prefixes.
//!
//! This is a sorted mapping lookup, not an implementation of ISO-2022 or GB18030.
//! Each exact source byte sequence is at most three bytes. Records retain UCM
//! reverse-fallback precision; only `|0` records enter the strict inverse.

use super::catalog::{CodecBackend, EncodingId};

const DATA: &[u8] = include_bytes!("mapping.bin");
const DECODE_ONLY: u32 = 1 << 31;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum TableDecode {
    Mapped {
        character: char,
        bytes: usize,
        roundtrip: bool,
    },
    Incomplete,
    Malformed {
        bytes: usize,
    },
}

fn read_word(bytes: &[u8]) -> u32 {
    u32::from_le_bytes(bytes[..4].try_into().expect("generated MBCS word"))
}

type MappingTables = (&'static [[u8; 8]], &'static [[u8; 2]]);

fn tables(id: EncodingId) -> Option<MappingTables> {
    let CodecBackend::MultiByte(index) = id.profile().backend else {
        return None;
    };
    let entry = DATA.get(8 + index * 16..8 + (index + 1) * 16)?;
    let start = read_word(entry) as usize;
    let count = read_word(&entry[4..]) as usize;
    let inverse_start = read_word(&entry[8..]) as usize;
    let inverse_count = read_word(&entry[12..]) as usize;
    let (records, _) = DATA.get(start..start + count * 8)?.as_chunks::<8>();
    let (inverse, _) = DATA
        .get(inverse_start..inverse_start + inverse_count * 2)?
        .as_chunks::<2>();
    Some((records, inverse))
}

fn key(bytes: &[u8]) -> u32 {
    bytes
        .iter()
        .fold(0u32, |value, byte| value << 8 | u32::from(*byte))
        | (bytes.len() as u32) << 24
}

/// Decode one complete mapping, or distinguish a legal truncated prefix from a
/// malformed byte. Invalid input consumes one byte, preserving resynchronization.
#[must_use]
pub fn decode(id: EncodingId, bytes: &[u8]) -> TableDecode {
    if bytes.is_empty() {
        return TableDecode::Incomplete;
    }
    let Some((records, _)) = tables(id) else {
        return TableDecode::Malformed { bytes: 1 };
    };
    for length in 1..=bytes.len().min(3) {
        if let Ok(index) =
            records.binary_search_by_key(&key(&bytes[..length]), |entry| read_word(entry))
        {
            let scalar = read_word(&records[index][4..]);
            return match char::from_u32(scalar & !DECODE_ONLY) {
                Some(character) => TableDecode::Mapped {
                    character,
                    bytes: length,
                    roundtrip: scalar & DECODE_ONLY == 0,
                },
                None => TableDecode::Malformed { bytes: length },
            };
        }
    }
    if bytes.len() < 3 {
        let prefix = key(bytes) & 0x00ff_ffff;
        for length in bytes.len() + 1..=3 {
            let shift = (length - bytes.len()) * 8;
            let lower = (length as u32) << 24 | prefix << shift;
            let upper = lower | ((1u32 << shift) - 1);
            let index = records.partition_point(|entry| read_word(entry) < lower);
            if records
                .get(index)
                .is_some_and(|entry| read_word(entry) <= upper)
            {
                return TableDecode::Incomplete;
            }
        }
    }
    TableDecode::Malformed { bytes: 1 }
}

/// Encode an exact round-trip scalar into at most three bytes. Undefined or
/// fallback-only scalars return `None`; the output is not changed on failure.
#[must_use]
pub fn encode_char(id: EncodingId, character: char, output: &mut [u8; 4]) -> Option<usize> {
    let (records, inverse) = tables(id)?;
    let position = |entry: &[u8; 2]| usize::from(u16::from_le_bytes(*entry));
    let index = inverse
        .binary_search_by_key(&u32::from(character), |entry| {
            read_word(&records[position(entry)][4..])
        })
        .ok()?;
    let encoded = read_word(&records[position(&inverse[index])]);
    let length = (encoded >> 24) as usize;
    output[..length].copy_from_slice(&encoded.to_be_bytes()[4 - length..]);
    Some(length)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::encoding::{profiles, resolve};

    #[test]
    fn complete_tables_and_prefixes_obey_exact_roundtrips() {
        assert_eq!(&DATA[..4], b"HBM1");
        let count = usize::from(u16::from_le_bytes([DATA[4], DATA[5]]));
        let mut visited = 0;
        for profile in profiles() {
            let Some((records, inverse)) = tables(profile.id) else {
                continue;
            };
            visited += 1;
            assert!(!records.is_empty() && records.len() < 65_536);
            assert!(
                records
                    .windows(2)
                    .all(|pair| read_word(&pair[0]) < read_word(&pair[1]))
            );
            assert!(inverse.windows(2).all(|pair| {
                let a = usize::from(u16::from_le_bytes(pair[0]));
                let b = usize::from(u16::from_le_bytes(pair[1]));
                read_word(&records[a][4..]) < read_word(&records[b][4..])
            }));
            for record in records {
                let encoded = read_word(record);
                let length = (encoded >> 24) as usize;
                assert!((1..=3).contains(&length));
                let bytes = encoded.to_be_bytes();
                let bytes = &bytes[4 - length..];
                // These bytes are legal bounded random-access resynchronizers.
                assert!(
                    !bytes[1..]
                        .iter()
                        .any(|byte| matches!(byte, 0 | 10 | 13 | 32)),
                    "{} {:02x?}",
                    profile.id,
                    bytes
                );
                let scalar = read_word(&record[4..]);
                let character = char::from_u32(scalar & !DECODE_ONLY).unwrap();
                assert_eq!(
                    decode(profile.id, bytes),
                    TableDecode::Mapped {
                        character,
                        bytes: length,
                        roundtrip: scalar & DECODE_ONLY == 0,
                    }
                );
                for split in 1..length {
                    assert_eq!(decode(profile.id, &bytes[..split]), TableDecode::Incomplete);
                }
                if scalar & DECODE_ONLY == 0 {
                    let mut output = [0; 4];
                    assert_eq!(
                        encode_char(profile.id, character, &mut output),
                        Some(length)
                    );
                    assert_eq!(&output[..length], bytes);
                }
            }
            assert!(encode_char(profile.id, '\u{10ffff}', &mut [0; 4]).is_none());
        }
        assert_eq!(visited, count);
    }

    #[test]
    fn independently_authored_cjk_sequences_and_variant_boundaries() {
        for (name, bytes, character) in [
            ("shift-jis", &b"\x82\xa0"[..], 'あ'),
            ("windows-932", &b"\x82\xa0"[..], 'あ'),
            ("euc-jp", &b"\xa4\xa2"[..], 'あ'),
            ("euc-kr", &b"\xb0\xa1"[..], '가'),
            ("windows-949", &b"\x81\x41"[..], '갂'),
            ("big5", &b"\xa4\x40"[..], '一'),
            ("gbk", &b"\xd6\xd0"[..], '中'),
        ] {
            let id = resolve(name).unwrap();
            assert_eq!(
                decode(id, bytes),
                TableDecode::Mapped {
                    character,
                    bytes: bytes.len(),
                    roundtrip: true
                },
                "{name}"
            );
            let mut output = [0; 4];
            assert_eq!(encode_char(id, character, &mut output), Some(bytes.len()));
            assert_eq!(&output[..bytes.len()], bytes);
        }
        let sjis = resolve("shift-jis").unwrap();
        assert_eq!(
            decode(sjis, b"\\"),
            TableDecode::Mapped {
                character: '¥',
                bytes: 1,
                roundtrip: true
            }
        );
        assert_eq!(
            decode(resolve("windows-932").unwrap(), b"\\"),
            TableDecode::Mapped {
                character: '\\',
                bytes: 1,
                roundtrip: true
            }
        );
        assert_eq!(
            decode(resolve("euc-kr").unwrap(), b"\x81\x41"),
            TableDecode::Mapped {
                character: '\u{81}',
                bytes: 1,
                roundtrip: true
            }
        );
        assert_eq!(decode(sjis, b"\x82"), TableDecode::Incomplete);
        assert_eq!(
            decode(sjis, b"\x82\x20"),
            TableDecode::Malformed { bytes: 1 }
        );
        assert_eq!(
            decode(resolve("gbk").unwrap(), b"\x81\x30\x81\x30"),
            TableDecode::Malformed { bytes: 1 }
        );
    }
}
