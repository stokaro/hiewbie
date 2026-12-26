//! Strings of inspected files as text that is safe to show.
//!
//! Names of sections, symbols, imports, exports and libraries, and other
//! strings of a file have one form in every view. It shows every byte, so the
//! bytes of a name can be read back from its text.

use std::borrow::Cow;
use std::fmt::Write as _;

use crate::encoding::is_display_control;

/// The text of a string from a file. Printable UTF-8 stays as it is, a
/// backslash is doubled, and each byte of anything else becomes `\x80`. A
/// character without a visible form, such as a zero-width space, is not printable.
#[must_use]
pub fn file_text(bytes: &[u8]) -> String {
    let mut text = String::with_capacity(bytes.len());
    for chunk in bytes.utf8_chunks() {
        for character in chunk.valid().chars() {
            if character == '\\' {
                text.push_str("\\\\");
            } else {
                push_printable(&mut text, character);
            }
        }
        push_bytes(&mut text, chunk.invalid());
    }
    text
}

/// The text of a string that the file may store only in part, with `?` for a
/// missing byte. It ends at the first zero byte.
#[must_use]
pub fn partial_file_text(bytes: &[Option<u8>]) -> String {
    let end = bytes.iter().position(|byte| *byte == Some(0));
    counted_file_text(&bytes[..end.unwrap_or(bytes.len())])
}

/// [`partial_file_text`] for a string whose length the file stores. A zero byte
/// belongs to it.
#[must_use]
pub fn counted_file_text(bytes: &[Option<u8>]) -> String {
    bytes
        .chunk_by(|a, b| a.is_some() == b.is_some())
        .map(
            |part| match part.iter().copied().collect::<Option<Vec<_>>>() {
                Some(stored) => file_text(&stored),
                None => "?".repeat(part.len()),
            },
        )
        .collect()
}

/// The text of a UTF-16 string from a file, in the form of [`file_text`]. The
/// two bytes of a unit that is not printable have the order of the file.
#[must_use]
pub fn file_text_utf16(units: impl IntoIterator<Item = u16>) -> String {
    let mut text = String::new();
    for character in char::decode_utf16(units) {
        match character {
            Ok('\\') => text.push_str("\\\\"),
            Ok(character) if !is_display_control(character) => text.push(character),
            Ok(character) => {
                for unit in character.encode_utf16(&mut [0; 2]) {
                    push_bytes(&mut text, &unit.to_le_bytes());
                }
            }
            Err(error) => push_bytes(&mut text, &error.unpaired_surrogate().to_le_bytes()),
        }
    }
    text
}

/// Text that can come from a file, with its control and invisible characters as
/// bytes. The result of [`file_text`] does not change.
#[must_use]
pub fn printable_text(text: &str) -> Cow<'_, str> {
    if !text.contains(is_display_control) {
        return Cow::Borrowed(text);
    }
    let mut printable = String::with_capacity(text.len());
    for character in text.chars() {
        push_printable(&mut printable, character);
    }
    Cow::Owned(printable)
}

fn push_printable(text: &mut String, character: char) {
    if is_display_control(character) {
        push_bytes(text, character.encode_utf8(&mut [0; 4]).as_bytes());
    } else {
        text.push(character);
    }
}

fn push_bytes(text: &mut String, bytes: &[u8]) {
    for byte in bytes {
        let _ = write!(text, "\\x{byte:02X}");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_byte_of_a_file_string_is_visible() {
        for (bytes, text) in [
            (&b"ctl\x01\x80name"[..], r"ctl\x01\x80name"),
            (b"\x1b[31m\x7f", r"\x1B[31m\x7F"),
            (br"a\x01", r"a\\x01"),
            ("Zażółć 名前".as_bytes(), "Zażółć 名前"),
            // C1 control, right-to-left override, and a cut sequence.
            (b"a\xc2\x85b", r"a\xC2\x85b"),
            (b"a\xe2\x80\xaeb", r"a\xE2\x80\xAEb"),
            (b"a\xe5\x90", r"a\xE5\x90"),
            // Zero-width space, soft hyphen and byte order mark.
            (b"foo\xe2\x80\x8bbar", r"foo\xE2\x80\x8Bbar"),
            (b"a\xc2\xadb", r"a\xC2\xADb"),
            (b"\xef\xbb\xbfa", r"\xEF\xBB\xBFa"),
            (b"a\0b\n", r"a\x00b\x0A"),
            (b"", ""),
        ] {
            assert_eq!(file_text(bytes), text);
            assert_eq!(printable_text(text), text);
        }
        assert_eq!(
            partial_file_text(&[Some(b'a'), Some(0xff), None, None]),
            r"a\xFF??"
        );
        assert_eq!(partial_file_text(&[Some(b'a'), Some(0), None]), "a");
        assert_eq!(
            counted_file_text(&[Some(b'a'), Some(0), None, Some(b'\\')]),
            r"a\x00?\\"
        );
        for (units, text) in [
            (&[0x41, 0x1b, 0x5c, 0x540d][..], "A\\x1B\\x00\\\\名"),
            (&[0xd800, 0x42, 0x202e], r"\x00\xD8B\x2E\x20"),
            (&[0x200b, 0xad, 0xfeff], r"\x0B\x20\xAD\x00\xFF\xFE"),
        ] {
            assert_eq!(file_text_utf16(units.iter().copied()), text);
        }
        assert_eq!(printable_text("a\u{1}\\\u{202e}"), r"a\x01\\xE2\x80\xAE");
    }
}
