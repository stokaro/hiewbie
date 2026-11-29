//! Translate Decode labels into the same semantic commands used by other adapters.

use std::str::FromStr;

use crate::Command;

const DEFAULT_KEYS: &[u8; 36] = b"0123456789ABCDEFGHIJKLMNOPQRSTUVWXYZ";

/// Default Decode destination labels, in viewport order.
pub const BRANCH_LABELS: &[u8] = DEFAULT_KEYS.split_at(1).1;

/// Alphanumeric Decode keys. The first key returns and subsequent keys label targets.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct JumpTable {
    keys: [u8; DEFAULT_KEYS.len()],
    len: u8,
}

impl Default for JumpTable {
    fn default() -> Self {
        Self {
            keys: *DEFAULT_KEYS,
            len: DEFAULT_KEYS.len() as u8,
        }
    }
}

impl FromStr for JumpTable {
    type Err = &'static str;

    fn from_str(value: &str) -> Result<Self, Self::Err> {
        if value.is_empty() || value.len() > DEFAULT_KEYS.len() {
            return Err("JumpTable requires 1 to 36 alphanumeric keys");
        }
        let mut keys = [0; DEFAULT_KEYS.len()];
        for (index, byte) in value.bytes().enumerate() {
            if !byte.is_ascii_alphanumeric() {
                return Err("JumpTable accepts ASCII letters and digits only");
            }
            let key = byte.to_ascii_uppercase();
            if keys[..index].contains(&key) {
                return Err("JumpTable keys must be distinct after uppercasing");
            }
            keys[index] = key;
        }
        Ok(Self {
            keys,
            len: value.len() as u8,
        })
    }
}

impl JumpTable {
    #[must_use]
    pub fn return_key(self) -> char {
        char::from(self.keys[0])
    }

    #[must_use]
    pub fn target_keys(&self) -> &[u8] {
        &self.keys[1..usize::from(self.len)]
    }

    pub(crate) fn label(self, number: usize) -> Option<char> {
        self.target_keys()
            .get(number.checked_sub(1)?)
            .copied()
            .map(char::from)
    }

    /// Normalize a typed key and find its stable navigation command.
    #[must_use]
    pub fn command(self, key: char) -> Option<Command> {
        let key = if key.is_ascii_alphanumeric() {
            key.to_ascii_uppercase() as u8
        } else {
            // HIEW uses the corresponding QWERTY position for Russian letters
            // that match an alphanumeric key. Punctuation has no table entry.
            let lower = key.to_lowercase().next()?;
            let index = "йцукенгшщзфывапролдячсмить"
                .chars()
                .position(|letter| letter == lower)?;
            b"QWERTYUIOPASDFGHJKLZXCVBNM"[index]
        };
        match self.keys[..usize::from(self.len)]
            .iter()
            .position(|&candidate| candidate == key)?
        {
            0 => Some(Command::ReturnBranch),
            number => Some(Command::FollowBranch(number)),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_table_has_the_original_order_and_return_key() {
        let table = JumpTable::default();
        assert_eq!(table.return_key(), '0');
        assert_eq!(table.target_keys(), BRANCH_LABELS);
        assert_eq!(table.command('z'), Some(Command::FollowBranch(35)));
        assert_eq!(table.command('0'), Some(Command::ReturnBranch));
    }

    #[test]
    fn jump_table_normalizes_case_and_russian_keyboard_positions() {
        let table: JumpTable = "zQs2".parse().unwrap();
        assert_eq!(table.return_key(), 'Z');
        assert_eq!(table.target_keys(), b"QS2");
        assert_eq!(table.command('Я'), Some(Command::ReturnBranch));
        assert_eq!(table.command('й'), Some(Command::FollowBranch(1)));
        assert_eq!(table.command('Ы'), Some(Command::FollowBranch(2)));
        assert_eq!(table.command('2'), Some(Command::FollowBranch(3)));
        assert_eq!(table.command('0'), None);
        assert_eq!(table.command('ж'), None);
        assert_eq!(table.command('。'), None);
    }

    #[test]
    fn jump_table_rejects_duplicates_punctuation_and_oversize_values() {
        for input in [
            "",
            "qrQ",
            "R Q",
            "RЙ",
            "R--",
            "0123456789abcdefghijklmnopqrstuvwxyzZ",
        ] {
            assert!(input.parse::<JumpTable>().is_err(), "{input}");
        }
        let return_only: JumpTable = "z".parse().unwrap();
        assert_eq!(return_only.target_keys(), b"");
        assert_eq!(return_only.command('Z'), Some(Command::ReturnBranch));
    }
}
