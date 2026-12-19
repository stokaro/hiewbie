//! Start-mode detection for files without a recognized executable format.
//!
//! The only detector so far reproduces HIEW 8.63's `ArmCodeDetection`, which
//! the `hiew-8.63` profile turns on (UX register RAW-01). The rule below is
//! fitted to measured HIEW captures; its table test holds every measured
//! file. An extensible detector set for the standard profile is tracked in
//! #1027.

/// Bytes at the file start that the HIEW rule reads.
pub const HIEW_ARM_PREFIX: usize = 1024;

/// The first sixteen A32 words, whose condition fields HIEW counts.
const HIEW_ARM_WORDS: usize = 64;

/// HIEW 8.63 starts a 65-byte file in ARM and keeps a 64-byte one in x86.
pub const HIEW_ARM_MIN_FILE_LEN: u64 = 65;

/// Whether HIEW 8.63 would start this file in A32, as far as it is measured.
///
/// `prefix` holds the first bytes of the file, up to [`HIEW_ARM_PREFIX`],
/// and `file_len` its length. At least half of the first sixteen
/// little-endian words must carry the AL condition (`1110` in bits 31..28),
/// and at least one byte of the prefix must be below 8. HIEW kept a file
/// without such a byte in x86, wherever its AL words were.
#[must_use]
pub fn hiew_arm_code(prefix: &[u8], file_len: u64) -> bool {
    if file_len < HIEW_ARM_MIN_FILE_LEN || prefix.len() < HIEW_ARM_WORDS {
        return false;
    }
    let (words, _) = prefix[..HIEW_ARM_WORDS].as_chunks::<4>();
    let always = words.iter().filter(|word| word[3] >> 4 == 0xE).count();
    let prefix = &prefix[..prefix.len().min(HIEW_ARM_PREFIX)];
    always * 2 >= words.len() && prefix.iter().any(|&byte| byte < 8)
}

#[cfg(test)]
mod tests;
