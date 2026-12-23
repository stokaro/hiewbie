//! Start-mode detection for files without a recognized executable format.
//!
//! Two independent parts read a bounded prefix of the file:
//!
//! - [`hiew_arm_code`] reproduces HIEW 8.63's `ArmCodeDetection`, which the
//!   `hiew-8.63` profile turns on (UX register RAW-01). The rule is fitted to
//!   measured HIEW captures; its table test holds every measured file.
//! - [`detect`] runs hiewbie's own detectors, on in the standard profile
//!   (#1027). `docs/commands.md` describes the rule of each one.
//!
//! An explicit architecture always ranks above both.

mod detectors;

use crate::formats::Endian;
use crate::instructions::{DecodeMode, MachineFacts, MachineFormat};

/// Which parts look at an unrecognized file when it opens.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct RawDetection {
    /// HIEW 8.63's `ArmCodeDetection`. When it finds ARM code, it decides.
    pub hiew_arm: bool,
    /// hiewbie's detectors.
    pub detectors: bool,
}

impl RawDetection {
    /// The setting of the standard profile.
    pub const STANDARD: Self = Self {
        hiew_arm: false,
        detectors: true,
    };
}

/// An instruction set that a detector recognizes in raw bytes.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum RawArchitecture {
    A32,
    Thumb,
    Aarch64,
    RiscV32,
    RiscV64,
}

impl RawArchitecture {
    /// The decoder for this instruction set, if hiewbie has one.
    #[must_use]
    pub const fn decode_mode(self) -> Option<DecodeMode> {
        match self {
            Self::A32 => Some(DecodeMode::Arm),
            Self::Thumb => Some(DecodeMode::Thumb),
            Self::Aarch64 => Some(DecodeMode::Aarch64),
            Self::RiscV32 | Self::RiscV64 => None,
        }
    }

    /// The header values of an ELF file with this code, for an instruction
    /// set that only an extension decodes. A loaded decoder that claims them
    /// also decodes the raw bytes.
    #[must_use]
    pub const fn machine_facts(self) -> Option<MachineFacts> {
        const EM_RISCV: u32 = 243;
        const EF_RISCV_RVC: u32 = 1;
        let wide = match self {
            Self::RiscV32 => false,
            Self::RiscV64 => true,
            Self::A32 | Self::Thumb | Self::Aarch64 => return None,
        };
        Some(MachineFacts {
            format: MachineFormat::Elf,
            machine: EM_RISCV,
            subtype: 0,
            // Code without compressed instructions decodes the same way.
            flags: EF_RISCV_RVC,
            wide,
            endian: Endian::Little,
        })
    }
}

impl std::fmt::Display for RawArchitecture {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(match self {
            Self::A32 => "A32",
            Self::Thumb => "Thumb",
            Self::Aarch64 => "AArch64",
            Self::RiscV32 => "RISC-V RV32",
            Self::RiscV64 => "RISC-V RV64",
        })
    }
}

/// What one detector found.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Candidate {
    pub architecture: RawArchitecture,
    /// The percentage of examined units that fit the detector's rule. Every
    /// candidate has passed the thresholds of its rule already, so the value
    /// only compares candidates.
    pub confidence: u8,
}

/// Bytes at the file start that the detectors read.
pub const PREFIX: usize = 4096;

/// A shorter prefix holds too few instructions for a decision.
const MIN_CODE: usize = 64;

/// A candidate wins over another only with a confidence this much higher.
const CLEAR_LEAD: u8 = 25;

/// A detector examines the prefix once, without allocating.
type Detector = fn(&[u8]) -> Option<Candidate>;

/// A new instruction set adds one entry here and its rule in `detectors`.
const DETECTORS: &[Detector] = &[
    detectors::a32,
    detectors::thumb,
    detectors::aarch64,
    detectors::riscv,
];

/// The instruction set of raw code, or `None` when no candidate is clear.
///
/// `prefix` holds the first bytes of the file, up to [`PREFIX`]. Text and
/// very short files have no candidates.
#[must_use]
pub fn detect(prefix: &[u8]) -> Option<Candidate> {
    let prefix = &prefix[..prefix.len().min(PREFIX)];
    // Zeros after a short program are padding, not instructions.
    let end = prefix.iter().rposition(|&byte| byte != 0)? + 1;
    let code = &prefix[..end.next_multiple_of(4).min(prefix.len())];
    if code.len() < MIN_CODE || is_text(code) {
        return None;
    }
    clear_winner(DETECTORS.iter().filter_map(|detector| detector(code)))
}

fn clear_winner(candidates: impl Iterator<Item = Candidate>) -> Option<Candidate> {
    let mut best: Option<Candidate> = None;
    let mut second = 0;
    for candidate in candidates {
        match best {
            Some(leader) if leader.confidence >= candidate.confidence => {
                second = second.max(candidate.confidence);
            }
            _ => {
                second = best.map_or(0, |leader| leader.confidence);
                best = Some(candidate);
            }
        }
    }
    best.filter(|leader| second == 0 || leader.confidence >= second.saturating_add(CLEAR_LEAD))
}

/// UTF-8 text without control characters other than those of text files. The
/// bytes of some alphabets look like Thumb function boundaries.
fn is_text(bytes: &[u8]) -> bool {
    let text = match std::str::from_utf8(bytes) {
        Ok(text) => text,
        // The prefix can end inside a character.
        Err(error) if error.error_len().is_none() => {
            std::str::from_utf8(&bytes[..error.valid_up_to()]).unwrap_or_default()
        }
        Err(_) => return false,
    };
    !text
        .bytes()
        .any(|byte| byte < b' ' && !matches!(byte, b'\t' | b'\n' | b'\r' | 0x08 | 0x0C | 0x1B))
}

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
