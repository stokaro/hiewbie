//! Original, bounded native-encoding invariants shared by all fuzz runners.

use hiewbie_core::encoding::{
    CodecBackend, DecodedUnit, Decoder, MAX_DECODE_UNITS, decode, encode, profiles,
};

pub(crate) fn check(data: &[u8]) {
    let profile = &profiles()[usize::from(data.first().copied().unwrap_or(0)) % profiles().len()];
    let offset = if matches!(profile.backend, CodecBackend::EncodingRs("iso-2022-jp")) {
        0
    } else {
        crate::word(data, 2) & 0x0000_ffff_ffff_ffff
    };
    let bytes = data.get(10..).unwrap_or_default();
    let expected = decode(profile.id, bytes, offset).unwrap();
    let mut at = offset;
    for unit in &expected {
        assert_eq!(unit.source.start, at);
        assert!(unit.source.end > unit.source.start);
        at = unit.source.end;
    }
    assert_eq!(at, offset + bytes.len() as u64);

    let split = usize::from(data.get(1).copied().unwrap_or(0)) % (bytes.len() + 1);
    let mut decoder = Decoder::new(profile.id, offset);
    let mut actual = Vec::new();
    let progress = decoder
        .feed_with(&bytes[..split], false, MAX_DECODE_UNITS, |unit| {
            actual.push(unit)
        })
        .unwrap();
    assert_eq!(progress.consumed, split);
    let mut checkpoint = decoder.checkpoint();
    let mut suffix = Vec::new();
    decoder
        .feed_with(&bytes[split..], true, MAX_DECODE_UNITS, |unit| {
            suffix.push(unit)
        })
        .unwrap();
    let restored = checkpoint
        .feed(&bytes[split..], true, MAX_DECODE_UNITS)
        .unwrap();
    assert_eq!(restored.units, suffix);
    actual.extend(suffix);
    assert_eq!(actual, expected);

    // Small output budgets and independent input chunk boundaries must make
    // bounded progress without losing pending bytes, escapes or source offsets.
    let mut decoder = Decoder::new(profile.id, offset);
    let mut actual = Vec::new();
    let mut position = 0;
    while !decoder.finished() {
        let length =
            usize::from(data.get(position % data.len().max(1)).copied().unwrap_or(3) % 7) + 1;
        let end = (position + length).min(bytes.len());
        let progress = decoder
            .feed_with(&bytes[position..end], end == bytes.len(), 3, |unit| {
                actual.push(unit)
            })
            .unwrap();
        assert!(progress.consumed != 0 || progress.produced != 0 || progress.finished);
        position += progress.consumed;
    }
    assert_eq!(actual, expected);

    // Some legal decode-only mappings lack a strict inverse. When strict encode
    // succeeds, however, Unicode itself must round-trip exactly, with no best fit.
    if expected.iter().all(DecodedUnit::is_valid) {
        let text: String = expected.iter().map(|unit| unit.text.as_str()).collect();
        if let Ok(encoded) = encode(profile.id, &text) {
            // Only document-start bytes are interpreted as a BOM. An interior
            // fragment must be decoded in the same position after encoding.
            let decoded = decode(profile.id, &encoded, offset).unwrap();
            assert!(decoded.iter().all(DecodedUnit::is_valid));
            let again: String = decoded.iter().map(|unit| unit.text.as_str()).collect();
            assert_eq!(again, text);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use hiewbie_core::encoding::EncodingId;

    #[test]
    fn round_trips_utf16_fragments_in_their_source_context() {
        for id in [EncodingId::UTF16BE, EncodingId::UTF16LE] {
            let profile = profiles()
                .iter()
                .position(|profile| profile.id == id)
                .unwrap();
            let mut input = vec![u8::try_from(profile).unwrap(), 1];
            input.extend_from_slice(&32_u64.to_le_bytes());
            input.extend_from_slice(&encode(id, "\u{fffe}A").unwrap());
            check(&input);
        }
    }
}
