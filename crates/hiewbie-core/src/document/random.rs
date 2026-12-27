//! Bytes that look random and depend on a seed alone.
//!
//! The document keeps the seed, so a block of any size costs nothing to hold, and
//! Undo, Redo, a save, crash recovery and a replayed macro read the same bytes. The
//! generator is SplitMix64. It is not for secrets or for a secure erasure.

const WORD: u64 = 8;

fn word(seed: u64, index: u64) -> [u8; 8] {
    let mut word = seed.wrapping_add(index.wrapping_add(1).wrapping_mul(0x9e37_79b9_7f4a_7c15));
    word = (word ^ (word >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
    word = (word ^ (word >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
    (word ^ (word >> 31)).to_le_bytes()
}

/// Write the bytes of the sequence from `start` on.
pub(super) fn fill(seed: u64, start: u64, out: &mut [u8]) {
    let mut at = start;
    let mut rest = out;
    while !rest.is_empty() {
        let bytes = word(seed, at / WORD);
        let bytes = &bytes[(at % WORD) as usize..];
        let count = bytes.len().min(rest.len());
        let (target, next) = rest.split_at_mut(count);
        target.copy_from_slice(&bytes[..count]);
        at += count as u64;
        rest = next;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_sequence_has_the_published_values_at_every_start() {
        // The first outputs of the reference program for the seed 1234567.
        let expected: Vec<u8> = [
            6_457_827_717_110_365_317_u64,
            3_203_168_211_198_807_973,
            9_817_491_932_198_370_423,
            4_593_380_528_125_082_431,
            16_408_922_859_458_223_821,
        ]
        .into_iter()
        .flat_map(u64::to_le_bytes)
        .collect();
        for start in 0..expected.len() {
            for end in start..=expected.len() {
                let mut bytes = vec![0; end - start];
                fill(1_234_567, start as u64, &mut bytes);
                assert_eq!(bytes, expected[start..end], "{start}..{end}");
            }
        }
    }
}
