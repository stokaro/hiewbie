//! Text encodings and the description of a text file, as in `file`.

/// Bytes at the start of a file that decide whether it is text.
pub(super) const SAMPLE: usize = 64 * 1024;

/// A longer line gets a remark in the description.
const LONG_LINE: usize = 300;

#[derive(Clone, Copy, Eq, PartialEq)]
enum Class {
    /// Appears in plain text of any encoding.
    Text,
    /// Appears in ISO-8859 text.
    Latin,
    /// Appears in other extended ASCII, such as DOS and Macintosh text.
    Extended,
    Binary,
}

const fn class(byte: u8) -> Class {
    match byte {
        7..=13 | 0x1a | 0x1b | 0x20..=0x7e | 0x85 => Class::Text,
        0xa0..=0xff => Class::Latin,
        0x80..=0x9f => Class::Extended,
        _ => Class::Binary,
    }
}

/// UTF-8 text without control characters. The end may cut a character.
pub(super) fn looks_like_text(bytes: &[u8]) -> bool {
    valid_utf8(bytes).is_some_and(|text| {
        text.bytes()
            .all(|byte| !byte.is_ascii() || class(byte) == Class::Text)
    })
}

fn valid_utf8(bytes: &[u8]) -> Option<&str> {
    match std::str::from_utf8(bytes) {
        Ok(text) => Some(text),
        Err(error) if error.error_len().is_none() => {
            std::str::from_utf8(&bytes[..error.valid_up_to()]).ok()
        }
        Err(_) => None,
    }
}

/// Decoded text and the name of its encoding.
pub(super) struct Text {
    pub(super) encoding: &'static str,
    characters: Vec<char>,
}

impl Text {
    pub(super) fn detect(bytes: &[u8]) -> Option<Self> {
        let bytes = &bytes[..bytes.len().min(SAMPLE)];
        let found = |encoding, characters| {
            Some(Self {
                encoding,
                characters,
            })
        };
        let single = |bytes: &[u8]| bytes.iter().copied().map(char::from).collect();
        let only = |bytes: &[u8], allowed: &[Class]| {
            bytes.iter().all(|&byte| allowed.contains(&class(byte)))
        };
        if only(bytes, &[Class::Text]) {
            return if matches!(bytes, [b'+', b'/', b'v', b'8' | b'9' | b'+' | b'/', _, ..]) {
                found("Unicode text, UTF-7", Vec::new())
            } else {
                found("ASCII", single(bytes))
            };
        }
        if let [0xef, 0xbb, 0xbf, rest @ ..] = bytes
            && !rest.is_empty()
            && looks_like_text(rest)
        {
            let text = valid_utf8(rest).unwrap_or_default();
            return found("Unicode text, UTF-8 (with BOM)", text.chars().collect());
        }
        if looks_like_text(bytes) {
            let text = valid_utf8(bytes).unwrap_or_default();
            return found("Unicode text, UTF-8", text.chars().collect());
        }
        if let Some((big_endian, characters)) = utf32(bytes) {
            return found(
                if big_endian {
                    "Unicode text, UTF-32, big-endian"
                } else {
                    "Unicode text, UTF-32, little-endian"
                },
                characters,
            );
        }
        if let Some((big_endian, characters)) = utf16(bytes) {
            return found(
                if big_endian {
                    "Unicode text, UTF-16, big-endian"
                } else {
                    "Unicode text, UTF-16, little-endian"
                },
                characters,
            );
        }
        if only(bytes, &[Class::Text, Class::Latin]) {
            return found("ISO-8859", single(bytes));
        }
        if only(bytes, &[Class::Text, Class::Latin, Class::Extended]) {
            return found("Non-ISO extended-ASCII", single(bytes));
        }
        let ascii: Vec<u8> = bytes
            .iter()
            .map(|&byte| EBCDIC[usize::from(byte)])
            .collect();
        if only(&ascii, &[Class::Text]) {
            return found("EBCDIC", single(&ascii));
        }
        if only(&ascii, &[Class::Text, Class::Latin]) {
            return found("International EBCDIC", single(&ascii));
        }
        None
    }

    /// The text in UTF-8, for the rules that test text.
    pub(super) fn to_utf8(&self) -> Vec<u8> {
        self.characters.iter().collect::<String>().into_bytes()
    }

    /// Adds the encoding and the properties of the lines to what the text
    /// rules found.
    pub(super) fn describe(&self, found: &str) -> String {
        let mut executable = false;
        let mut output = if found.is_empty() {
            String::new()
        } else if let Some(start) = found.strip_suffix(" text") {
            format!("{start}, ")
        } else if let Some(start) = found.strip_suffix(" text executable") {
            executable = true;
            format!("{start}, ")
        } else {
            format!("{found}, ")
        };
        output.push_str(self.encoding);
        output.push_str(" text");
        if executable {
            output.push_str(" executable");
        }

        let lines = Lines::count(&self.characters);
        if lines.longest > 0 {
            output.push_str(&format!(", with very long lines ({})", lines.longest));
        }
        let ends = [
            (lines.crlf, "CRLF"),
            (lines.cr, "CR"),
            (lines.lf, "LF"),
            (lines.nel, "NEL"),
        ];
        let present: Vec<&str> = ends
            .iter()
            .filter(|(count, _)| *count > 0)
            .map(|(_, name)| *name)
            .collect();
        if present.is_empty() {
            output.push_str(", with no line terminators");
        } else if present != ["LF"] {
            output.push_str(&format!(", with {} line terminators", present.join(", ")));
        }
        if lines.escapes {
            output.push_str(", with escape sequences");
        }
        if lines.backspaces {
            output.push_str(", with overstriking");
        }
        output
    }
}

#[derive(Default)]
struct Lines {
    crlf: usize,
    cr: usize,
    lf: usize,
    nel: usize,
    /// The length of the longest line above [`LONG_LINE`].
    longest: usize,
    escapes: bool,
    backspaces: bool,
}

impl Lines {
    fn count(characters: &[char]) -> Self {
        let mut lines = Self::default();
        let mut after_cr = false;
        // Characters since the last line end.
        let mut length = 0;
        for &character in characters {
            length += 1;
            match character {
                '\n' if after_cr => lines.crlf += 1,
                '\n' => lines.lf += 1,
                _ if after_cr => lines.cr += 1,
                _ => {}
            }
            after_cr = character == '\r';
            if matches!(character, '\n' | '\r' | '\u{85}') {
                length = 0;
            }
            lines.nel += usize::from(character == '\u{85}');
            lines.escapes |= character == '\u{1b}';
            lines.backspaces |= character == '\u{8}';
            if length > LONG_LINE {
                lines.longest = lines.longest.max(length);
            }
        }
        if after_cr && lines.cr == 0 && lines.crlf == 0 {
            lines.cr = 1;
        }
        lines
    }
}

/// Text with a byte order mark. The value tells whether it is big-endian.
fn utf16(bytes: &[u8]) -> Option<(bool, Vec<char>)> {
    let (big_endian, rest) = match bytes {
        [0xff, 0xfe, rest @ ..] => (false, rest),
        [0xfe, 0xff, rest @ ..] => (true, rest),
        _ => return None,
    };
    let (pairs, _) = rest.as_chunks::<2>();
    let units = pairs.iter().map(|&pair| {
        if big_endian {
            u16::from_be_bytes(pair)
        } else {
            u16::from_le_bytes(pair)
        }
    });
    let mut characters = Vec::with_capacity(pairs.len());
    let mut decoded = char::decode_utf16(units).peekable();
    while let Some(character) = decoded.next() {
        let character = match character {
            Ok(character) => character,
            // The sample can end between the halves of a pair.
            Err(_) if decoded.peek().is_none() => break,
            Err(_) => return None,
        };
        if !is_text(character) || matches!(character, '\u{fffe}' | '\u{ffff}') {
            return None;
        }
        characters.push(character);
    }
    Some((big_endian, characters))
}

fn utf32(bytes: &[u8]) -> Option<(bool, Vec<char>)> {
    let (big_endian, rest) = match bytes {
        [0xff, 0xfe, 0, 0, rest @ ..] => (false, rest),
        [0, 0, 0xfe, 0xff, rest @ ..] => (true, rest),
        _ => return None,
    };
    let (words, _) = rest.as_chunks::<4>();
    let characters = words
        .iter()
        .map(|&word| {
            char::from_u32(if big_endian {
                u32::from_be_bytes(word)
            } else {
                u32::from_le_bytes(word)
            })
            .filter(|&character| is_text(character) && character != '\u{fffe}')
        })
        .collect::<Option<_>>()?;
    Some((big_endian, characters))
}

fn is_text(character: char) -> bool {
    u8::try_from(character).map_or(true, |byte| byte >= 0x80 || class(byte) == Class::Text)
}

/// EBCDIC bytes in ASCII and in the upper half of an extended set.
#[rustfmt::skip]
const EBCDIC: [u8; 256] = [
      0,   1,   2,   3, 156,   9, 134, 127, 151, 141, 142,  11,  12,  13,  14,  15,
     16,  17,  18,  19, 157, 133,   8, 135,  24,  25, 146, 143,  28,  29,  30,  31,
    128, 129, 130, 131, 132,  10,  23,  27, 136, 137, 138, 139, 140,   5,   6,   7,
    144, 145,  22, 147, 148, 149, 150,   4, 152, 153, 154, 155,  20,  21, 158,  26,
    b' ', 160, 161, 162, 163, 164, 165, 166, 167, 168, 213, b'.', b'<', b'(', b'+', b'|',
    b'&', 169, 170, 171, 172, 173, 174, 175, 176, 177, b'!', b'$', b'*', b')', b';', b'~',
    b'-', b'/', 178, 179, 180, 181, 182, 183, 184, 185, 203, b',', b'%', b'_', b'>', b'?',
    186, 187, 188, 189, 190, 191, 192, 193, 194, b'`', b':', b'#', b'@', b'\'', b'=', b'"',
    195, b'a', b'b', b'c', b'd', b'e', b'f', b'g', b'h', b'i', 196, 197, 198, 199, 200, 201,
    202, b'j', b'k', b'l', b'm', b'n', b'o', b'p', b'q', b'r', b'^', 204, 205, 206, 207, 208,
    209, 229, b's', b't', b'u', b'v', b'w', b'x', b'y', b'z', 210, 211, 212, b'[', 214, 215,
    216, 217, 218, 219, 220, 221, 222, 223, 224, 225, 226, 227, 228, b']', 230, 231,
    b'{', b'A', b'B', b'C', b'D', b'E', b'F', b'G', b'H', b'I', 232, 233, 234, 235, 236, 237,
    b'}', b'J', b'K', b'L', b'M', b'N', b'O', b'P', b'Q', b'R', 238, 239, 240, 241, 242, 243,
    b'\\', 159, b'S', b'T', b'U', b'V', b'W', b'X', b'Y', b'Z', 244, 245, 246, 247, 248, 249,
    b'0', b'1', b'2', b'3', b'4', b'5', b'6', b'7', b'8', b'9', 250, 251, 252, 253, 254, 255,
];
