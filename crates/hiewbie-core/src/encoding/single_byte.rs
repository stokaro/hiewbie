//! Strict SBCS mappings generated from original UCM precision flags.
//!
//! Each row contains 256 little-endian scalar/precision words, an inverse length,
//! and 256 byte indices sorted by scalar. Bit 31 marks decode-only (`|3`); all
//! ones is undefined. The inverse contains only round-trip (`|0`) indices.

use super::catalog::{CodecBackend, EncodingId};

const DATA: &[u8] = include_bytes!("single_byte.bin");
const HEADER: usize = 8;
const STRIDE: usize = 1282;
const UNDEFINED: u32 = u32::MAX;
const DECODE_ONLY: u32 = 1 << 31;

fn row(id: EncodingId) -> Option<&'static [u8]> {
    let CodecBackend::SingleByte(index) = id.profile().backend else {
        return None;
    };
    DATA.get(HEADER + index * STRIDE..HEADER + (index + 1) * STRIDE)
}

fn value(row: &[u8], byte: u8) -> u32 {
    let offset = usize::from(byte) * 4;
    u32::from_le_bytes(
        row[offset..offset + 4]
            .try_into()
            .expect("generated SBCS row"),
    )
}

/// Decode exactly one source byte. Undefined values remain invalid, never '?'.
#[must_use]
pub fn decode_byte(id: EncodingId, byte: u8) -> Option<char> {
    let scalar = value(row(id)?, byte);
    if scalar == UNDEFINED {
        None
    } else {
        char::from_u32(scalar & !DECODE_ONLY)
    }
}

/// Encode only an exact UCM round-trip mapping. Best-fit and substitute records
/// never enter the inverse; failure leaves the caller's document unchanged.
#[must_use]
pub fn encode_char(id: EncodingId, character: char) -> Option<u8> {
    let row = row(id)?;
    let count = usize::from(u16::from_le_bytes([row[1024], row[1025]]));
    let inverse = &row[1026..1026 + count];
    inverse
        .binary_search_by_key(&u32::from(character), |&byte| value(row, byte))
        .ok()
        .map(|index| inverse[index])
}

/// Whether decoding this byte and strictly encoding its scalar preserves it.
#[must_use]
pub fn is_roundtrip(id: EncodingId, byte: u8) -> bool {
    row(id).is_some_and(|row| value(row, byte) & DECODE_ONLY == 0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::encoding::{profiles, resolve};
    use std::collections::BTreeSet;

    #[test]
    fn generated_tables_are_distinct_and_exactly_invertible_where_claimed() {
        assert_eq!(&DATA[..4], b"HBS1");
        let count = usize::from(u16::from_le_bytes([DATA[4], DATA[5]]));
        assert_eq!(DATA.len(), HEADER + count * STRIDE);
        let mut identities = BTreeSet::new();
        let mut visited = 0;
        for profile in profiles() {
            let Some(row) = row(profile.id) else {
                continue;
            };
            visited += 1;
            let identity: Vec<_> = (0..=u8::MAX)
                .map(|byte| decode_byte(profile.id, byte))
                .collect();
            assert!(
                identities.insert(identity),
                "{} duplicates another mapping",
                profile.id
            );
            let count = usize::from(u16::from_le_bytes([row[1024], row[1025]]));
            assert!(count <= 256);
            let inverse = &row[1026..1026 + count];
            assert!(
                inverse
                    .windows(2)
                    .all(|pair| value(row, pair[0]) < value(row, pair[1]))
            );
            for byte in 0..=u8::MAX {
                if let Some(character) = decode_byte(profile.id, byte) {
                    if is_roundtrip(profile.id, byte) {
                        assert_eq!(
                            encode_char(profile.id, character),
                            Some(byte),
                            "{} {byte:02x}",
                            profile.id
                        );
                    } else if let Some(other) = encode_char(profile.id, character) {
                        assert_ne!(other, byte);
                        assert_eq!(decode_byte(profile.id, other), Some(character));
                    }
                } else {
                    assert!(!is_roundtrip(profile.id, byte));
                }
            }
            assert!(encode_char(profile.id, '\u{10ffff}').is_none());
        }
        assert_eq!(visited, count);
        assert!(visited >= 80);
    }

    #[test]
    fn independently_authored_golden_bytes_and_strict_errors() {
        for (name, byte, expected) in [
            ("cp437", 0xdb, '█'),
            ("cp437", 0x82, 'é'),
            ("cp864", 0x25, '٪'),
            ("koi8-u", 0xae, '╝'),
            ("cp866", 0x86, 'Ж'),
            ("cp866", 0xf1, 'ё'),
            ("windows-1251", 0xc6, 'Ж'),
            ("windows-1252", 0x80, '€'),
            ("iso-8859-1", 0x80, '\u{80}'),
            ("iso-8859-2", 0xa1, 'Ą'),
            ("iso-8859-15", 0xa4, '€'),
            ("koi8-r", 0xf6, 'Ж'),
            ("ibm037", 0xc1, 'A'),
            ("ibm037", 0x40, ' '),
            ("ibm1047", 0xad, '['),
            ("ibm1140", 0x9f, '€'),
            ("mac-roman", 0xdb, '€'),
            ("mac-cyrillic", 0xff, '€'),
        ] {
            let id = resolve(name).unwrap();
            assert_eq!(decode_byte(id, byte), Some(expected), "{name}");
            assert_eq!(encode_char(id, expected), Some(byte), "{name}");
        }
        assert!(encode_char(resolve("cp437").unwrap(), 'Ж').is_none());
        assert!(encode_char(resolve("cp866").unwrap(), 'é').is_none());
        assert!(decode_byte(resolve("iso-8859-3").unwrap(), 0xa5).is_none());
        assert!(decode_byte(resolve("tis-620").unwrap(), 0xa0).is_none());
        assert_eq!(
            decode_byte(resolve("iso-8859-11").unwrap(), 0xa0),
            Some('\u{a0}')
        );
        // CP437's decorative console glyphs are a separate policy, not Unicode text.
        assert_eq!(decode_byte(resolve("cp437").unwrap(), 1), Some('\u{1}'));
    }
}
