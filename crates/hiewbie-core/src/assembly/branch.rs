//! The distance field of an encoded branch.

use std::ops::Range;

use iced_x86::{Decoder, DecoderOptions, OpKind};

use super::x86::fits_signed;
use crate::formats::Endian;
use crate::instructions::DecodeMode;

/// Where a branch keeps its distance. One relocation can change two branches
/// in the same way only when their fields are equal.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct BranchField {
    bytes: Range<usize>,
    /// The low bits of the bytes that hold the distance.
    bits: u32,
    /// The distance counts in units of this many bytes.
    unit: i64,
}

impl BranchField {
    /// The field of the branch in `bytes`. `None` for another instruction and
    /// for Thumb, which splits the distance.
    pub(crate) fn of(mode: DecodeMode, endian: Endian, bytes: &[u8]) -> Option<Self> {
        if endian != Endian::Little {
            return None;
        }
        if mode.is_x86() {
            let mut decoder = Decoder::new(mode.bitness(), bytes, DecoderOptions::NONE);
            let instruction = decoder.decode();
            if !matches!(
                instruction.op0_kind(),
                OpKind::NearBranch16 | OpKind::NearBranch32 | OpKind::NearBranch64
            ) {
                return None;
            }
            let offsets = decoder.get_constant_offsets(&instruction);
            let start = offsets.immediate_offset();
            let field = start..start + offsets.immediate_size();
            return (!field.is_empty() && field.end <= bytes.len()).then_some(Self {
                bits: field.len() as u32 * 8,
                bytes: field,
                unit: 1,
            });
        }
        let word = u32::from_le_bytes(*bytes.first_chunk()?);
        let bits = match mode {
            // B and BL
            DecodeMode::Aarch64 if word & 0x7c00_0000 == 0x1400_0000 => 26,
            // B and BL, but not BLX
            DecodeMode::Arm if word & 0x0e00_0000 == 0x0a00_0000 && word >> 28 != 15 => 24,
            _ => return None,
        };
        Some(Self {
            bytes: 0..4,
            bits,
            unit: 4,
        })
    }

    pub(crate) fn start(&self) -> usize {
        self.bytes.start
    }

    /// Lead the branch in `code` to an address that is `delta` bytes further.
    pub(crate) fn shift(&self, mode: DecodeMode, code: &[u8], delta: i64) -> Option<Vec<u8>> {
        if delta % self.unit != 0 {
            return None;
        }
        let mut code = code.to_vec();
        let field = code.get_mut(self.bytes.clone())?;
        let mut stored = [0; 8];
        stored[..field.len()].copy_from_slice(field);
        let word = u64::from_le_bytes(stored);
        let unused = 64 - self.bits;
        let distance = ((word << unused) as i64) >> unused;
        let distance = i128::from(distance) + i128::from(delta / self.unit);
        // An address of 32 bits wraps around.
        let wraps = mode.is_x86() && mode != DecodeMode::X86_64 && self.bits == 32;
        if !wraps && !fits_signed(distance, self.bits) {
            return None;
        }
        let mask = u64::MAX >> unused;
        let word = word & !mask | distance as u64 & mask;
        field.copy_from_slice(&word.to_le_bytes()[..field.len()]);
        Some(code)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_shift_changes_only_the_distance() {
        for (mode, code, delta, expected) in [
            (
                DecodeMode::X86_64,
                &[0xe8, 0xe7, 0xff, 0xff, 0xff][..],
                25,
                Some(vec![0xe8, 0, 0, 0, 0]),
            ),
            (
                DecodeMode::X86_32,
                &[0x0f, 0x84, 0xff, 0xff, 0xff, 0x7f],
                1,
                Some(vec![0x0f, 0x84, 0, 0, 0, 0x80]),
            ),
            (DecodeMode::X86_64, &[0xe9, 0xff, 0xff, 0xff, 0x7f], 1, None),
            (DecodeMode::X86_64, &[0xeb, 0x7f], 1, None),
            (
                DecodeMode::Aarch64,
                &[0xfb, 0xff, 0xff, 0x97],
                0x14,
                Some(vec![0, 0, 0, 0x94]),
            ),
            (
                DecodeMode::Arm,
                &[0xfe, 0xff, 0xff, 0x1a],
                -8,
                Some(vec![0xfc, 0xff, 0xff, 0x1a]),
            ),
            (DecodeMode::Arm, &[0xfe, 0xff, 0xff, 0x1a], 2, None),
        ] {
            let field = BranchField::of(mode, Endian::Little, code).unwrap();
            assert_eq!(
                field.shift(mode, code, delta),
                expected,
                "{mode} {code:02X?}"
            );
        }
        for (mode, code) in [
            (DecodeMode::X86_64, &[0x90, 0, 0, 0][..]),
            (DecodeMode::Aarch64, &[0x1f, 0x20, 0x03, 0xd5]),
            // CBZ has a shorter field.
            (DecodeMode::Aarch64, &[0, 0, 0, 0xb4]),
            (DecodeMode::Arm, &[0, 0, 0, 0xfa]),
            (DecodeMode::Thumb, &[0, 0xf0, 0, 0xf8]),
        ] {
            assert_eq!(BranchField::of(mode, Endian::Little, code), None, "{mode}");
        }
    }
}
