//! Bytes as hex digits in a text, such as the clipboard or an entry field.

use std::fmt::{self, Write};

use crate::MAX_EDIT_BYTES;

/// Room for `0x00, ` and a line break around each byte of one edit.
pub const HEX_TEXT_LIMIT: usize = 8 * MAX_EDIT_BYTES;

/// A larger marked block belongs in a file.
pub const CLIPBOARD_BLOCK_LIMIT: usize = 1024 * 1024;

/// Why a text does not say for certain which bytes it holds.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum HexTextError {
    /// There is nothing besides separators.
    NoDigits,
    /// A character that is no digit, separator or prefix.
    Character(char),
    /// Digits without a prefix that do not make whole bytes.
    OddDigits(String),
    /// A number of more than one byte. Its text does not give the byte order.
    WideNumber(String),
    /// Digits before a colon, as at the start of a dump row.
    Address(String),
}

impl fmt::Display for HexTextError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NoDigits => formatter.write_str("the text has no hex digits"),
            Self::Character(character) if character.is_ascii_graphic() => {
                write!(formatter, "'{character}' is not a hex digit")
            }
            Self::Character(character) => {
                write!(
                    formatter,
                    "'{}' is not a hex digit",
                    character.escape_debug()
                )
            }
            Self::OddDigits(number) => {
                write!(formatter, "{number} has an odd number of digits")
            }
            Self::WideNumber(number) => {
                write!(formatter, "the byte order of {number} is not known")
            }
            Self::Address(number) => write!(formatter, "{number}: looks like an address"),
        }
    }
}

impl std::error::Error for HexTextError {}

/// The bytes that `text` lists as hex digits. Every place where a user enters
/// or pastes bytes reads them by these rules.
///
/// White space, `,`, `;`, `:`, `-` and brackets separate the numbers. Digits
/// without a prefix are pairs, as in `DE AD` or `DEAD`. A number after `0x` or
/// `\x` is one byte, so `0x1, 0x2` is 01 02. HIEW 8.63 skips everything else
/// and joins the digits that remain, which can change bytes unnoticed.
///
/// # Errors
///
/// Returns the first part of `text` that is not certainly a list of bytes.
pub fn parse_hex_text(text: &str) -> Result<Vec<u8>, HexTextError> {
    let bytes = hex_digits(text, false)?;
    Ok(bytes
        .into_iter()
        .map(|digits| {
            let [high, low] = digits.map(Option::unwrap_or_default);
            high << 4 | low
        })
        .collect())
}

/// The high and low digit of each byte in `text`, by the rules of
/// [`parse_hex_text`]. A `?` stands for any digit and is `None`.
///
/// # Errors
///
/// Returns the first part of `text` that is not certainly a list of bytes.
pub fn parse_hex_mask(text: &str) -> Result<Vec<[Option<u8>; 2]>, HexTextError> {
    hex_digits(text, true)
}

fn hex_digits(text: &str, masks: bool) -> Result<Vec<[Option<u8>; 2]>, HexTextError> {
    let mut bytes = Vec::new();
    let mut rest = text;
    while let Some(character) = rest.chars().next() {
        if character.is_whitespace() || ",;:-{}[]()".contains(character) {
            rest = &rest[character.len_utf8()..];
            continue;
        }
        let prefix = if ["0x", "0X", "\\x"]
            .iter()
            .any(|prefix| rest.starts_with(prefix))
        {
            2
        } else {
            0
        };
        let length = rest[prefix..]
            .find(|digit: char| !(digit.is_ascii_hexdigit() || masks && digit == '?'))
            .unwrap_or(rest.len() - prefix);
        let (number, next) = rest.split_at(prefix + length);
        let digits = &number[prefix..];
        if digits.is_empty() {
            return Err(HexTextError::Character(if prefix == 0 {
                character
            } else {
                'x'
            }));
        }
        if let Some(after) = next.strip_prefix(':')
            && (digits.len() > 2 || after.starts_with([' ', '\t']))
        {
            return Err(HexTextError::Address(shortened(number)));
        }
        if prefix != 0 && digits.len() > 2 {
            return Err(HexTextError::WideNumber(shortened(number)));
        }
        if prefix == 0 && digits.len() % 2 != 0 {
            return Err(HexTextError::OddDigits(shortened(number)));
        }
        let value = |digit: u8| char::from(digit).to_digit(16).map(|digit| digit as u8);
        for pair in digits.as_bytes().chunks(2) {
            bytes.push(match *pair {
                [high, low] => [value(high), value(low)],
                // Only a prefixed number can have one digit here.
                _ => [Some(0), value(pair[0])],
            });
        }
        rest = next;
    }
    if bytes.is_empty() {
        return Err(HexTextError::NoDigits);
    }
    Ok(bytes)
}

/// The start of a number that is too long for a message. It is all ASCII.
fn shortened(number: &str) -> String {
    match number.get(..16) {
        Some(start) if number.len() > 18 => format!("{start}..."),
        _ => number.to_owned(),
    }
}

/// Pairs of hex digits that [`parse_hex_text`] takes back, in rows of 16.
#[must_use]
pub fn format_hex_text(bytes: &[u8]) -> String {
    let mut text = String::with_capacity(3 * bytes.len());
    for (index, byte) in bytes.iter().enumerate() {
        if index != 0 {
            text.push(if index % 16 == 0 { '\n' } else { ' ' });
        }
        let _ = write!(text, "{byte:02X}");
    }
    text
}

/// A character that a text has besides its glyphs.
#[must_use]
pub fn text_control_byte(character: char) -> Option<u8> {
    matches!(character, '\t' | '\n' | '\r').then_some(character as u8)
}

/// Whether a clipboard text has characters that no text has, such as the
/// keys of a terminal. Its digits are then not what the user wanted to paste.
#[must_use]
pub fn has_control_data(text: &str) -> bool {
    text.chars()
        .any(|character| character.is_control() && text_control_byte(character).is_none())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_list_of_bytes_is_read_in_the_usual_notations() {
        for (text, bytes) in [
            ("DE AD", &[0xDE, 0xAD][..]),
            ("dead BEEF", &[0xDE, 0xAD, 0xBE, 0xEF]),
            ("0xDE, 0xAD", &[0xDE, 0xAD]),
            ("0x1, 0x2", &[1, 2]),
            ("0x1, 0x23, 0x4", &[0x01, 0x23, 0x04]),
            ("{ 0X0f,\r\n  0x0 };", &[0x0F, 0]),
            ("\\x48\\x6\\x6c", &[0x48, 0x06, 0x6C]),
            ("61 62 20 63-64 20 61 62", b"ab cd ab"),
            ("00:1A:2b", &[0x00, 0x1A, 0x2B]),
            ("00:1A:\n2b:3c", &[0x00, 0x1A, 0x2B, 0x3C]),
        ] {
            assert_eq!(parse_hex_text(text), Ok(bytes.to_vec()), "{text}");
        }
        let any = None;
        assert_eq!(
            parse_hex_mask("A? ??, 0x?, 0xC"),
            Ok(vec![
                [Some(0xA), any],
                [any, any],
                [Some(0), any],
                [Some(0), Some(0xC)]
            ])
        );
        let bytes: Vec<u8> = (0..=255).collect();
        let text = format_hex_text(&bytes);
        assert!(text.starts_with("00 01 02") && text.lines().count() == 16);
        assert_eq!(parse_hex_text(&text), Ok(bytes));
    }

    #[test]
    fn a_text_that_can_mean_other_bytes_is_refused_as_a_whole() {
        for (text, reason) in [
            ("", "the text has no hex digits"),
            (" ,\n", "the text has no hex digits"),
            ("DE AD B", "B has an odd number of digits"),
            ("1, 2", "1 has an odd number of digits"),
            ("DEA DBE", "DEA has an odd number of digits"),
            ("0x1, B", "B has an odd number of digits"),
            ("0xDEAD", "the byte order of 0xDEAD is not known"),
            ("DE 0x", "'x' is not a hex digit"),
            ("0x10x2", "'x' is not a hex digit"),
            ("DE AD zz be-EF", "'z' is not a hex digit"),
            ("Hello", "'H' is not a hex digit"),
            ("DEh ADh", "'h' is not a hex digit"),
            ("D? AD", "D has an odd number of digits"),
            ("?? AD", "'?' is not a hex digit"),
            ("\"DE\"", "'\"' is not a hex digit"),
            ("７F", "'７' is not a hex digit"),
            ("DE\u{200b}AD", "'\\u{200b}' is not a hex digit"),
            ("00000010: 48 65", "00000010: looks like an address"),
            ("10: 48 65", "10: looks like an address"),
            ("0x10: 0x48", "0x10: looks like an address"),
            ("0000000 48 65", "0000000 has an odd number of digits"),
            (
                "0123456789abcdef012",
                "0123456789abcdef... has an odd number of digits",
            ),
        ] {
            let error = parse_hex_text(text).expect_err(text).to_string();
            assert!(error.starts_with(reason), "{text:?}: {error}");
            assert!(error.len() < 56, "{error}");
        }
    }
}
