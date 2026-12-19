//! Start-mode detection for files without a recognized executable format.
//!
//! The only detector so far reproduces HIEW 8.63's `ArmCodeDetection`, which
//! the `hiew-8.63` profile turns on (UX register RAW-01). The rule below is
//! fitted to measured HIEW captures and is an approximation: the cases it gets
//! wrong are listed in its table test. An extensible detector set for the
//! standard profile is tracked in #1027.

/// Bytes at the file start that the HIEW rule reads: sixteen A32 words.
pub const HIEW_ARM_WINDOW: usize = 64;

/// HIEW 8.63 starts a 96-byte file in ARM and keeps a 64-byte one in x86.
/// Sizes between the two are not measured.
pub const HIEW_ARM_MIN_FILE_LEN: u64 = 96;

/// Whether HIEW 8.63 would start this file in A32, as far as it is measured.
///
/// `prefix` holds the first bytes of the file and `file_len` its length.
/// At least half of the first sixteen little-endian words must carry the
/// AL condition (`1110` in bits 31..28). HIEW also rejects some AL words,
/// such as `pop {r4,lr}` or `b .` repeated through the file; this rule
/// accepts them.
#[must_use]
pub fn hiew_arm_code(prefix: &[u8], file_len: u64) -> bool {
    if file_len < HIEW_ARM_MIN_FILE_LEN || prefix.len() < HIEW_ARM_WINDOW {
        return false;
    }
    let (words, _) = prefix[..HIEW_ARM_WINDOW].as_chunks::<4>();
    let always = words.iter().filter(|word| word[3] >> 4 == 0xE).count();
    always * 2 >= HIEW_ARM_WINDOW / 4
}

#[cfg(test)]
mod tests;
