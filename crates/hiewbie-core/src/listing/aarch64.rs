//! Apply Decode's operand colors to AArch64 without changing its spelling.

use super::{TextKind, TextPart, printable};

pub(super) fn parts(text: &str, returning: bool) -> Vec<TextPart> {
    let split = text.find(char::is_whitespace).unwrap_or(text.len());
    let (mnemonic, mut operands) = text.split_at(split);
    let kind = if returning {
        TextKind::Return
    } else {
        TextKind::Plain
    };
    let mut parts = vec![TextPart::new(printable(mnemonic), kind)];
    while let Some(first) = operands.chars().next() {
        let (end, kind) = match first {
            ';' => (operands.len(), TextKind::Comment),
            '[' if let Some(close) = operands.find(']') => {
                let end = close + 1;
                (
                    end + usize::from(operands[end..].starts_with('!')),
                    TextKind::Memory,
                )
            }
            separator if separates(separator) => (separator.len_utf8(), TextKind::Plain),
            _ => {
                let end = operands.find(separates).unwrap_or(operands.len());
                let token = &operands[..end];
                let number = token
                    .strip_prefix('#')
                    .unwrap_or(token)
                    .trim_start_matches('-');
                let kind = if number.as_bytes().first().is_some_and(u8::is_ascii_digit) {
                    TextKind::Number
                } else if register(token) {
                    TextKind::Register
                } else {
                    TextKind::Plain
                };
                (end, kind)
            }
        };
        parts.push(TextPart::new(printable(&operands[..end]), kind));
        operands = &operands[end..];
    }
    parts
}

fn separates(ch: char) -> bool {
    ch.is_whitespace() || matches!(ch, ',' | '[' | ']' | '{' | '}' | ';')
}

fn register(token: &str) -> bool {
    let token = token.split(['.', '/']).next().unwrap_or(token);
    if matches!(token, "sp" | "wsp" | "xzr" | "wzr" | "ffr" | "nzcv") {
        return true;
    }
    match token.as_bytes().split_first() {
        Some((b'x' | b'w' | b'v' | b'b' | b'h' | b's' | b'd' | b'q' | b'z' | b'p', digits)) => {
            !digits.is_empty() && digits.len() <= 2 && digits.iter().all(u8::is_ascii_digit)
        }
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn aarch64_colors_operands_without_reformatting_the_line() {
        let text = "ldp x29, x30, [sp, #0x20]!";
        let parts = parts(text, false);
        assert_eq!(
            parts
                .iter()
                .map(|part| part.text.as_ref())
                .collect::<String>(),
            text
        );
        assert!(
            parts
                .iter()
                .any(|part| part.kind == TextKind::Register && part.text == "x29")
        );
        assert!(
            parts
                .iter()
                .any(|part| part.kind == TextKind::Memory && part.text == "[sp, #0x20]!")
        );
        assert!(
            super::parts("cbz x4, 0x1000", false)
                .iter()
                .any(|part| part.kind == TextKind::Number && part.text == "0x1000")
        );
        assert_eq!(super::parts("ret", true)[0].kind, TextKind::Return);
    }
}
