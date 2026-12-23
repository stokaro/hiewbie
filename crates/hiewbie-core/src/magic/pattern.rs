//! POSIX extended regular expressions of the magic database.
//!
//! `regex-lite` matches text, so every byte becomes the character with the
//! same number. Offsets are converted back to bytes.

use std::fmt::Write as _;
use std::ops::Range;

use regex_lite::Regex;

#[derive(Debug)]
pub(super) struct Pattern(Regex);

impl Pattern {
    /// `None` when the expression is not valid. A NUL byte ends it, as in the
    /// C library.
    pub(super) fn new(source: &[u8], ignore_case: bool) -> Option<Self> {
        let source = source.split(|&byte| byte == 0).next().unwrap_or_default();
        let flags = if ignore_case { "(?mi)" } else { "(?m)" };
        Regex::new(&format!("{flags}{}", translate(source)))
            .ok()
            .map(Self)
    }

    pub(super) fn find(&self, bytes: &[u8]) -> Option<Range<usize>> {
        let text: String = bytes.iter().copied().map(char::from).collect();
        let found = self.0.find(&text)?;
        let start = text[..found.start()].chars().count();
        Some(start..start + found.as_str().chars().count())
    }
}

/// Rewrites the POSIX syntax. The C library compiles the expressions with
/// `REG_NEWLINE`: `.` and a negated list do not match a line end.
fn translate(source: &[u8]) -> String {
    let mut output = String::new();
    let mut at = 0;
    while let Some(&byte) = source.get(at) {
        at += 1;
        match byte {
            b'\\' => {
                let Some(&next) = source.get(at) else {
                    output.push_str(r"\\");
                    break;
                };
                at += 1;
                match next {
                    b'<' => output.push_str(r"\b{start}"),
                    b'>' => output.push_str(r"\b{end}"),
                    b's' | b'S' | b'w' | b'W' | b'b' | b'B' => {
                        output.push('\\');
                        output.push(char::from(next));
                    }
                    literal => push_literal(&mut output, literal),
                }
            }
            b'[' => at += translate_list(&source[at..], &mut output),
            b'{' => match interval(&source[at..]) {
                Some((text, length)) => {
                    output.push_str(&text);
                    at += length;
                }
                None => output.push_str(r"\{"),
            },
            b'.' | b'*' | b'+' | b'?' | b'(' | b')' | b'|' | b'^' | b'$' => {
                output.push(char::from(byte));
            }
            literal => push_literal(&mut output, literal),
        }
    }
    output
}

fn push_literal(output: &mut String, byte: u8) {
    if byte.is_ascii_alphanumeric() || byte == b'_' || byte == b' ' {
        output.push(char::from(byte));
    } else {
        // Writing to a string cannot fail.
        let _ = write!(output, r"\x{byte:02X}");
    }
}

/// `{2}`, `{2,}`, `{,4}` or `{2,4}` after the opening brace.
fn interval(source: &[u8]) -> Option<(String, usize)> {
    let end = source.iter().position(|&byte| byte == b'}')?;
    let text = std::str::from_utf8(&source[..end]).ok()?;
    let (low, high) = text
        .split_once(',')
        .map_or((text, None), |(low, high)| (low, Some(high)));
    let digits = |text: &str| text.bytes().all(|byte| byte.is_ascii_digit());
    if !digits(low)
        || !high.is_none_or(digits)
        || (low.is_empty() && high.is_none_or(str::is_empty))
    {
        return None;
    }
    let low = if low.is_empty() { "0" } else { low };
    let text = high.map_or_else(|| format!("{{{low}}}"), |high| format!("{{{low},{high}}}"));
    Some((text, end + 1))
}

/// A bracket list after its opening bracket. Returns the length it takes.
fn translate_list(source: &[u8], output: &mut String) -> usize {
    let mut at = 0;
    output.push('[');
    if source.first() == Some(&b'^') {
        output.push_str(r"^\n");
        at += 1;
    }
    let first = at;
    while let Some(&byte) = source.get(at) {
        at += 1;
        match byte {
            b']' if at - 1 > first => {
                output.push(']');
                return at;
            }
            b'[' if source.get(at) == Some(&b':') => {
                let Some(length) = source[at..].windows(2).position(|pair| pair == b":]") else {
                    push_literal(output, byte);
                    continue;
                };
                let name = String::from_utf8_lossy(&source[at..at + length + 2]);
                output.push('[');
                output.push_str(&name);
                at += length + 2;
            }
            // A range, unless the hyphen comes first or last.
            b'-' if at - 1 > first && source.get(at).is_some_and(|&next| next != b']') => {
                output.push('-');
            }
            literal => push_literal(output, literal),
        }
    }
    output.push(']');
    at
}

#[cfg(test)]
mod tests {
    use super::*;

    fn found<'a>(pattern: &str, text: &'a [u8]) -> Option<&'a [u8]> {
        Pattern::new(pattern.as_bytes(), false)
            .expect(pattern)
            .find(text)
            .map(|range| &text[range])
    }

    #[test]
    fn posix_syntax_is_kept() {
        assert_eq!(found(r"[]a]+", b"x]a]y"), Some(&b"]a]"[..]));
        assert_eq!(found(r"[a\]+", br"xa\\y"), Some(&br"a\\"[..]));
        assert_eq!(found(r"[^a]+", b"ab\nc"), Some(&b"b"[..]));
        assert_eq!(found(r"[[:digit:]a-c.-]+", b"zz1b-.z"), Some(&b"1b-."[..]));
        assert_eq!(found(r"a{,2}b", b"aaab"), Some(&b"aab"[..]));
        assert_eq!(found(r"a{b", b"xa{b"), Some(&b"a{b"[..]));
        assert_eq!(found(r"^b.*$", b"a\nbcd\ne"), Some(&b"bcd"[..]));
        assert_eq!(found(r"\<def\>", b"undef def"), Some(&b"def"[..]));
        assert_eq!(found("^ *0\0$", b"  01"), Some(&b"  0"[..]));
    }

    #[test]
    fn offsets_count_bytes_above_ascii() {
        let pattern = Pattern::new(b"\xff[\x80-\x8f]", false).expect("pattern");
        assert_eq!(pattern.find(b"\xe9\xe9\xff\x85z"), Some(2..4));
        assert_eq!(pattern.find(b"\xe9\xff\x95"), None);
    }
}
