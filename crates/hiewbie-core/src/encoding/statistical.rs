//! Admission policy qualified as central-europe-v2 in ADR 0010.

use chardetng::{EncodingDetector, Iso2022JpDetection, Utf8Detection};

use super::{EncodingId, decode_byte, resolve};

pub(super) fn suggest(bytes: &[u8], complete: bool) -> Option<EncodingId> {
    if bytes.len() < 256 {
        return None;
    }
    let mut detector = EncodingDetector::new(Iso2022JpDetection::Allow);
    detector.feed(bytes, complete);
    admit(bytes, detector.guess(None, Utf8Detection::Allow).name())
}

fn admit(bytes: &[u8], guess: &str) -> Option<EncodingId> {
    let (selected_name, other_name) = match guess {
        guess if guess.eq_ignore_ascii_case("windows-1250") => ("windows-1250", "iso-8859-2"),
        guess if guess.eq_ignore_ascii_case("iso-8859-2") => ("iso-8859-2", "windows-1250"),
        _ => return None,
    };
    let selected = resolve(selected_name)?;
    let other = resolve(other_name)?;
    let mut distinct = false;
    for &byte in bytes {
        let character = text_character(selected, byte)?;
        distinct |= decode_byte(other, byte) != Some(character);
    }
    if !distinct {
        return None;
    }

    let atypical = atypical_symbols(bytes, selected)?;
    if atypical != 0 {
        for rival in ["cp852", "mac-centraleurope"] {
            if atypical_symbols(bytes, resolve(rival)?).is_some_and(|count| count < atypical) {
                return None;
            }
        }
    }
    Some(selected)
}

fn text_character(profile: EncodingId, byte: u8) -> Option<char> {
    decode_byte(profile, byte)
        .filter(|&value| !value.is_control() || matches!(value, '\r' | '\n' | '\t'))
}

fn atypical_symbols(bytes: &[u8], profile: EncodingId) -> Option<usize> {
    let mut count = 0;
    for &byte in bytes {
        let value = text_character(profile, byte)?;
        if !value.is_ascii()
            && !value.is_alphabetic()
            && !matches!(
                value,
                '\u{00a0}'
                    | '\u{00ad}'
                    | '‐'
                    | '–'
                    | '—'
                    | '„'
                    | '“'
                    | '”'
                    | '«'
                    | '»'
                    | '‹'
                    | '›'
                    | '…'
                    | '’'
                    | '‘'
            )
        {
            count += 1;
        }
    }
    Some(count)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_distinguishable_clean_text_without_a_better_rival_is_admitted() {
        assert_eq!(admit(b"\xa5", "windows-1250"), resolve("windows-1250"));
        assert_eq!(admit(b"\xa5", "ISO-8859-2"), resolve("iso-8859-2"));
        for input in [
            b"letters".as_slice(),
            b"\xa5\x81",
            b"\xa2a\xa5",
            b"\x87a\xa5",
        ] {
            assert_eq!(admit(input, "windows-1250"), None, "{input:?}");
        }
        assert_eq!(admit(b"\xa5", "windows-1252"), None);
    }
}
