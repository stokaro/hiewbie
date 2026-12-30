use hiewbie_document_view::Span;

#[derive(Clone, Copy, Debug)]
pub struct Token<'a> {
    pub text: &'a str,
    pub at: usize,
}

impl Token<'_> {
    pub fn span(self) -> Span {
        Span {
            offset: self.at as u64,
            len: self.text.len() as u64,
        }
    }

    pub fn end(self) -> usize {
        self.at + self.text.len()
    }

    pub fn identifier(&self) -> bool {
        matches!(
            self.text.as_bytes().first(),
            Some(b'a'..=b'z' | b'A'..=b'Z' | b'_' | b'$' | b'%')
        )
    }
}

type Problem = Option<(usize, &'static str)>;

/// Only ASCII names and punctuation enter the index. Comments can contain
/// arbitrary bytes. A quoted value occupies a token but never exposes its text.
pub fn tokens(bytes: &[u8]) -> (Vec<Token<'_>>, Problem) {
    let mut out = Vec::new();
    let mut pos = usize::from(bytes.starts_with(b"\xef\xbb\xbf")) * 3;
    while let Some(&c) = bytes.get(pos) {
        let at = pos;
        pos += 1;
        if c.is_ascii_whitespace() {
            continue;
        }
        if c == b'/' && bytes.get(pos) == Some(&b'/') {
            while pos < bytes.len() && !matches!(bytes[pos], b'\n' | b'\r') {
                pos += 1;
            }
            continue;
        }
        if c == b'/' && bytes.get(pos) == Some(&b'*') {
            pos += 1;
            let Some(end) = bytes[pos..].windows(2).position(|s| s == b"*/") else {
                return (out, Some((at, "Unterminated block comment")));
            };
            pos += end + 2;
            continue;
        }
        if out.len() == 65536 {
            return (out, Some((at, "Index limited to 65536 tokens")));
        }
        let text = if c == b'"' {
            loop {
                match bytes.get(pos) {
                    None => return (out, Some((at, "Unterminated quoted string"))),
                    Some(b'"') => {
                        pos += 1;
                        break;
                    }
                    Some(b'\\') => pos += 2,
                    _ => pos += 1,
                }
            }
            "\"\""
        } else if c.is_ascii_alphanumeric() || matches!(c, b'_' | b'%' | b'$' | b'.') {
            while bytes
                .get(pos)
                .is_some_and(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'$' | b'.'))
            {
                pos += 1;
            }
            std::str::from_utf8(&bytes[at..pos]).unwrap_or("?")
        } else if c == 0 && bytes[at..].iter().all(|b| *b == 0) {
            break; // Some extracted PTX payloads include a terminating NUL.
        } else if c.is_ascii_graphic() {
            std::str::from_utf8(&bytes[at..pos]).unwrap_or("?")
        } else {
            return (out, Some((at, "Unexpected byte in PTX source")));
        };
        out.push(Token { text, at });
    }
    (out, None)
}
