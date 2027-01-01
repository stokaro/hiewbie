//! A list of numbers in a text, as bytes of a chosen size and order.

use std::fmt;

use crate::MAX_EDIT_BYTES;
use crate::formats::Endian;

/// Room for `0x0000000000000000ull, ` and a line break around the smallest numbers.
pub const NUMBER_TEXT_LIMIT: usize = 8 * MAX_EDIT_BYTES;

/// How to read a text and what to write for each number.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct NumberFormat {
    /// 1, 2, 4 or 8 bytes.
    pub size: u8,
    pub endian: Endian,
    /// Numbers without `0x` are decimal.
    pub decimal: bool,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum NumberTextError {
    Empty,
    /// A part that is no number.
    Invalid(String),
    /// A number that needs more bytes than the chosen size.
    TooWide {
        number: String,
        size: u8,
    },
    TooLong,
}

impl fmt::Display for NumberTextError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Empty => formatter.write_str("the text has no numbers"),
            Self::Invalid(part) => write!(formatter, "{part} is no number"),
            Self::TooWide { number, size: 1 } => {
                write!(formatter, "{number} does not fit 1 byte")
            }
            Self::TooWide { number, size } => {
                write!(formatter, "{number} does not fit {size} bytes")
            }
            Self::TooLong => formatter.write_str("more than 64 KiB of bytes"),
        }
    }
}

impl std::error::Error for NumberTextError {}

/// The numbers of `text`, one value for each part between separators.
///
/// White space, `,`, `;` and brackets separate the parts. A part is hexadecimal
/// after `0x`, and otherwise as `format` says. The endings `u` and `l` of C are
/// left out. A sign refuses the text, because the size of a negative number is
/// not known from it.
///
/// # Errors
///
/// Returns the first part that is no number of the chosen size.
pub fn parse_numbers(text: &str, format: NumberFormat) -> Result<Vec<u64>, NumberTextError> {
    let parts = text
        .split(|character: char| character.is_whitespace() || ",;{}[]()".contains(character))
        .filter(|part| !part.is_empty());
    let mut numbers = Vec::new();
    for part in parts {
        let digits = part.trim_end_matches(['u', 'U', 'l', 'L']);
        let ending = &part[digits.len()..];
        let (digits, radix) = match digits
            .strip_prefix("0x")
            .or_else(|| digits.strip_prefix("0X"))
        {
            Some(digits) => (digits, 16),
            None if format.decimal => (digits, 10),
            None => (digits, 16),
        };
        let known = matches!(
            ending.to_ascii_lowercase().as_str(),
            "" | "u" | "l" | "ul" | "lu" | "ll" | "ull" | "llu"
        );
        if !known || digits.is_empty() || !digits.chars().all(|digit| digit.is_digit(radix)) {
            return Err(NumberTextError::Invalid(shortened(part)));
        }
        let largest = u64::MAX >> (64 - 8 * u32::from(format.size));
        let number = u64::from_str_radix(digits, radix)
            .ok()
            .filter(|number| *number <= largest)
            .ok_or_else(|| NumberTextError::TooWide {
                number: shortened(part),
                size: format.size,
            })?;
        if (numbers.len() + 1) * usize::from(format.size) > MAX_EDIT_BYTES {
            return Err(NumberTextError::TooLong);
        }
        numbers.push(number);
    }
    if numbers.is_empty() {
        return Err(NumberTextError::Empty);
    }
    Ok(numbers)
}

/// The bytes that a number takes in the document.
#[must_use]
pub fn number_bytes(number: u64, format: NumberFormat) -> Vec<u8> {
    let size = usize::from(format.size);
    match format.endian {
        Endian::Little => number.to_le_bytes()[..size].to_vec(),
        Endian::Big => number.to_be_bytes()[8 - size..].to_vec(),
    }
}

fn shortened(part: &str) -> String {
    let mut characters = part.chars();
    let start: String = characters
        .by_ref()
        .take(20)
        .flat_map(char::escape_debug)
        .collect();
    if characters.next().is_some() {
        format!("{start}...")
    } else {
        start
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn written(text: &str, size: u8, endian: Endian, decimal: bool) -> Result<Vec<u8>, String> {
        let format = NumberFormat {
            size,
            endian,
            decimal,
        };
        parse_numbers(text, format)
            .map(|numbers| {
                numbers
                    .into_iter()
                    .flat_map(|number| number_bytes(number, format))
                    .collect()
            })
            .map_err(|error| error.to_string())
    }

    #[test]
    fn each_size_has_both_byte_orders() {
        use Endian::{Big, Little};
        for (size, little, big) in [
            (1, &[0x12, 1][..], &[0x12, 1][..]),
            (2, &[0x12, 0, 1, 0], &[0, 0x12, 0, 1]),
            (
                4,
                &[0x12, 0, 0, 0, 1, 0, 0, 0],
                &[0, 0, 0, 0x12, 0, 0, 0, 1],
            ),
        ] {
            assert_eq!(written("0x12, 1", size, Little, false).unwrap(), little);
            assert_eq!(written("0x12, 1", size, Big, false).unwrap(), big);
        }
        let wide = "0xFEDCBA9876543210";
        assert_eq!(
            written(wide, 8, Big, false).unwrap(),
            [0xFE, 0xDC, 0xBA, 0x98, 0x76, 0x54, 0x32, 0x10]
        );
        assert_eq!(
            written(wide, 8, Little, false).unwrap(),
            [0x10, 0x32, 0x54, 0x76, 0x98, 0xBA, 0xDC, 0xFE]
        );
    }

    #[test]
    fn the_notations_of_a_source_file_are_read() {
        let little = |text: &str, decimal| written(text, 2, Endian::Little, decimal);
        assert_eq!(
            little("{ 0xDEADu,\r\n\t0X1UL; 10ull }", false).unwrap(),
            [0xAD, 0xDE, 1, 0, 0x10, 0]
        );
        assert_eq!(
            little("[1000] (0x10)\n65535", true).unwrap(),
            [0xE8, 3, 0x10, 0, 0xFF, 0xFF]
        );
        assert_eq!(
            little("DEAD beef", false).unwrap(),
            [0xAD, 0xDE, 0xEF, 0xBE]
        );
    }

    #[test]
    fn a_part_that_is_no_number_of_the_size_refuses_the_text() {
        for (text, size, decimal, expected) in [
            ("", 4, false, "the text has no numbers"),
            (" {},", 4, false, "the text has no numbers"),
            ("1 0x100", 1, false, "0x100 does not fit 1 byte"),
            ("0x12345 1", 2, false, "0x12345 does not fit 2 bytes"),
            ("65536", 2, true, "65536 does not fit 2 bytes"),
            (
                "0x10000000000000000",
                8,
                false,
                "0x10000000000000000 does not fit 8 bytes",
            ),
            ("1 -2", 4, true, "-2 is no number"),
            ("12AB", 4, true, "12AB is no number"),
            ("0x", 4, false, "0x is no number"),
            ("10: 20", 4, false, "10: is no number"),
            ("1 lul", 4, false, "lul is no number"),
            ("2 1lul", 4, false, "1lul is no number"),
            ("0x1.8", 4, false, "0x1.8 is no number"),
            ("sizeof", 4, false, "sizeof is no number"),
            ("\u{7}1", 4, false, "\\u{7}1 is no number"),
            (
                "a_very_long_name_of_a_constant",
                4,
                false,
                "a_very_long_name_of_... is no number",
            ),
        ] {
            assert_eq!(
                written(text, size, Endian::Little, decimal),
                Err(expected.to_owned()),
                "{text}"
            );
        }
        let long = "0 ".repeat(MAX_EDIT_BYTES / 8 + 1);
        assert_eq!(
            written(&long, 8, Endian::Little, false),
            Err("more than 64 KiB of bytes".into())
        );
    }
}
