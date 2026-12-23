//! Text that the editor accepts in a reply.

/// Characters that move or hide other text. A profile cannot use them in a
/// name.
pub fn is_display_control(character: char) -> bool {
    character.is_control()
        || matches!(character, '\u{061c}' | '\u{200e}' | '\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}')
}

/// The characters that take one cell on a screen (ADR 0015).
fn is_screen_char(character: char) -> bool {
    matches!(
        character,
        ' '..='~'
            | '\u{a1}'..='\u{ac}'
            | '\u{ae}'..='\u{2ff}'
            | '\u{370}'..='\u{377}'
            | '\u{37a}'..='\u{37f}'
            | '\u{384}'..='\u{38a}'
            | '\u{38e}'..='\u{3a1}'
            | '\u{3a3}'..='\u{482}'
            | '\u{48a}'..='\u{52f}'
            | '\u{2010}'..='\u{2027}'
            | '\u{2190}'..='\u{21ff}'
            | '\u{2500}'..='\u{25fc}'
    )
}

/// `text` with `?` for each character that does not take one cell, cut after
/// `limit` characters.
pub fn screen(text: &str, limit: usize) -> String {
    text.chars()
        .take(limit)
        .map(|character| {
            if is_screen_char(character) {
                character
            } else {
                '?'
            }
        })
        .collect()
}

/// `text` with control characters written as escapes.
pub fn escaped(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for character in text.chars() {
        if is_display_control(character) {
            out.extend(character.escape_unicode());
        } else {
            out.push(character);
        }
    }
    out
}

/// Break `text` between words into lines of up to `width` characters. A word
/// that does not fit on a line of its own is cut.
pub fn wrapped(text: &str, width: usize) -> Vec<String> {
    let width = width.max(1);
    let mut lines = Vec::new();
    let mut line = String::new();
    let mut used = 0;
    for word in text.split_inclusive(' ') {
        let bare = word.trim_end().chars().count();
        if used > 0 && used + bare > width {
            lines.push(std::mem::take(&mut line));
            used = 0;
        }
        for character in word.chars() {
            if used == width {
                if character == ' ' {
                    break;
                }
                lines.push(std::mem::take(&mut line));
                used = 0;
            }
            if used > 0 || character != ' ' {
                line.push(character);
                used += 1;
            }
        }
    }
    if !line.is_empty() {
        lines.push(line);
    }
    lines
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn long_text_breaks_between_words_and_cuts_only_long_ones() {
        assert_eq!(wrapped("Note 1/2  ab cd", 10), ["Note 1/2  ", "ab cd"]);
        assert_eq!(wrapped("abcdef gh", 4), ["abcd", "ef ", "gh"]);
        assert_eq!(wrapped("", 4), Vec::<String>::new());
        assert_eq!(wrapped("ab", 0), ["a", "b"]);
    }

    #[test]
    fn foreign_characters_never_reach_a_reply() {
        assert_eq!(screen("a\u{1f600}\u{202e}\nb", 9), "a???b");
        assert_eq!(screen("abcdef", 3), "abc");
        assert_eq!(escaped("a\0\u{202e}"), "a\\u{0}\\u{202e}");
    }
}
