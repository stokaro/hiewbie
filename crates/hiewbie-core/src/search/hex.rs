use std::fmt;

use crate::hex_text::{HexTextError, parse_hex_mask};
use crate::{Error, MAX_READ_BYTES};

use super::MAX_SEARCH_PATTERN_BYTES;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
struct ByteMask {
    value: u8,
    mask: u8,
}

impl ByteMask {
    fn accepts(self, byte: u8) -> bool {
        byte & self.mask == self.value
    }
}

/// A nonempty bounded sequence of hexadecimal bytes and nibble masks.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct HexSearchPattern(Vec<ByteMask>);

impl HexSearchPattern {
    /// Parse bytes by the rules of [`parse_hex_mask`], where `?` matches any
    /// value in one nibble.
    pub fn parse(input: &str) -> Result<Self, Error> {
        let pattern = match parse_hex_mask(input) {
            Err(HexTextError::NoDigits) => {
                return Err(Error::InvalidPattern("the pattern is empty"));
            }
            result => result.map_err(Error::InvalidHex)?,
        };
        if pattern.len() > MAX_SEARCH_PATTERN_BYTES {
            return Err(super::pattern_limit());
        }
        let nibble = |digit: Option<u8>| digit.map_or((0, 0), |digit| (digit, 0xF));
        Ok(Self(
            pattern
                .into_iter()
                .map(|digits| {
                    let [(high, high_mask), (low, low_mask)] = digits.map(nibble);
                    ByteMask {
                        value: high << 4 | low,
                        mask: high_mask << 4 | low_mask,
                    }
                })
                .collect(),
        ))
    }

    /// Build a pattern with exact bytes and whole-byte wildcards.
    pub fn from_whole_bytes(bytes: &[Option<u8>]) -> Result<Self, Error> {
        if bytes.is_empty() {
            return Err(Error::InvalidPattern("the pattern is empty"));
        }
        if bytes.len() > MAX_SEARCH_PATTERN_BYTES {
            return Err(super::pattern_limit());
        }
        Ok(Self(
            bytes
                .iter()
                .map(|&byte| match byte {
                    Some(value) => ByteMask {
                        value,
                        mask: u8::MAX,
                    },
                    None => ByteMask { value: 0, mask: 0 },
                })
                .collect(),
        ))
    }

    /// Recover exact bytes and whole-byte wildcards. Nibble masks have no
    /// equivalent in this representation.
    pub fn whole_bytes(&self) -> Option<Vec<Option<u8>>> {
        self.0
            .iter()
            .map(|atom| match atom.mask {
                u8::MAX => Some(Some(atom.value)),
                0 => Some(None),
                _ => None,
            })
            .collect()
    }

    /// Recover the exact bytes when every nibble is specified.
    pub fn exact_bytes(&self) -> Option<Vec<u8>> {
        self.0
            .iter()
            .map(|atom| (atom.mask == u8::MAX).then_some(atom.value))
            .collect()
    }

    pub(crate) fn width(&self) -> usize {
        self.0.len()
    }
}

impl fmt::Display for HexSearchPattern {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        use fmt::Write;

        const HEX: &[u8; 16] = b"0123456789ABCDEF";
        for (index, atom) in self.0.iter().enumerate() {
            if index != 0 {
                formatter.write_char(' ')?;
            }
            for shift in [4, 0] {
                let digit = if (atom.mask >> shift) & 0xF == 0 {
                    b'?'
                } else {
                    HEX[usize::from((atom.value >> shift) & 0xF)]
                };
                formatter.write_char(char::from(digit))?;
            }
        }
        Ok(())
    }
}

/// Bit-parallel Shift-And. Bit i records a match through pattern byte i.
/// Each byte updates all viable prefixes, including overlapping matches.
#[derive(Debug)]
pub(super) struct MaskedMatcher {
    table: Vec<u64>,
    active: Vec<u64>,
    final_bit: u64,
}

impl MaskedMatcher {
    pub(super) fn new(
        pattern: &HexSearchPattern,
        backward: bool,
        fold_exact: impl Fn(u8) -> u8,
    ) -> Self {
        let words = pattern.width().div_ceil(u64::BITS as usize);
        let mut table = vec![0; (usize::from(u8::MAX) + 1) * words];
        for (index, &atom) in pattern.0.iter().enumerate() {
            let atom = if atom.mask == u8::MAX {
                ByteMask {
                    value: fold_exact(atom.value),
                    ..atom
                }
            } else {
                atom
            };
            let bit = if backward {
                pattern.width() - 1 - index
            } else {
                index
            };
            let word = bit / u64::BITS as usize;
            let flag = 1 << (bit % u64::BITS as usize);
            for byte in u8::MIN..=u8::MAX {
                if atom.accepts(byte) {
                    table[usize::from(byte) * words + word] |= flag;
                }
            }
        }
        Self {
            table,
            active: vec![0; words],
            final_bit: 1 << ((pattern.width() - 1) % u64::BITS as usize),
        }
    }

    /// Forget the bytes before the next one.
    pub(super) fn restart(&mut self) {
        self.active.fill(0);
    }

    pub(super) fn byte_budget(&self) -> usize {
        // Bound word updates per step even with a maximum-length mask.
        MAX_READ_BYTES / self.active.len()
    }

    pub(super) fn advance(&mut self, byte: u8) -> bool {
        let words = self.active.len();
        let start = usize::from(byte) * words;
        let mut carry = 1;
        for (word, allowed) in self
            .active
            .iter_mut()
            .zip(&self.table[start..start + words])
        {
            let shifted = (*word << 1) | carry;
            carry = *word >> (u64::BITS - 1);
            *word = shifted & allowed;
        }
        self.active[words - 1] & self.final_bit != 0
    }
}
