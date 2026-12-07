use super::{CodecBackend, DecodeStatus, DecodedText, decoder::Token};

pub(super) const fn width(backend: CodecBackend) -> usize {
    match backend {
        CodecBackend::Utf16Le | CodecBackend::Utf16Be | CodecBackend::Utf16Bom => 2,
        CodecBackend::Utf32Le | CodecBackend::Utf32Be | CodecBackend::Utf32Bom => 4,
        _ => 1,
    }
}

pub(super) const fn bom(backend: CodecBackend) -> &'static [u8] {
    match backend {
        CodecBackend::Utf8 => b"\xef\xbb\xbf",
        CodecBackend::Utf16Le => b"\xff\xfe",
        CodecBackend::Utf16Be | CodecBackend::Utf16Bom => b"\xfe\xff",
        CodecBackend::Utf32Le => b"\xff\xfe\0\0",
        CodecBackend::Utf32Be | CodecBackend::Utf32Bom => b"\0\0\xfe\xff",
        _ => &[],
    }
}

pub(super) fn encode_character(backend: CodecBackend, character: char, output: &mut Vec<u8>) {
    match backend {
        CodecBackend::Utf8 => {
            output.extend_from_slice(character.encode_utf8(&mut [0; 4]).as_bytes())
        }
        CodecBackend::Utf16Le | CodecBackend::Utf16Be | CodecBackend::Utf16Bom => {
            for word in character.encode_utf16(&mut [0; 2]) {
                let bytes = if matches!(backend, CodecBackend::Utf16Le) {
                    word.to_le_bytes()
                } else {
                    word.to_be_bytes()
                };
                output.extend_from_slice(&bytes);
            }
        }
        CodecBackend::Utf32Le => output.extend_from_slice(&u32::from(character).to_le_bytes()),
        CodecBackend::Utf32Be | CodecBackend::Utf32Bom => {
            output.extend_from_slice(&u32::from(character).to_be_bytes())
        }
        _ => {}
    }
}

pub(super) fn decode_token(
    backend: &mut CodecBackend,
    input: &[u8],
    last: bool,
    at_start: bool,
) -> Option<Token> {
    let size = width(*backend);
    if input.len() < size {
        return last.then(|| Token::error(input.len(), DecodeStatus::Incomplete));
    }
    if matches!(*backend, CodecBackend::Utf16Bom) {
        *backend = if at_start && input.starts_with(b"\xff\xfe") {
            CodecBackend::Utf16Le
        } else {
            CodecBackend::Utf16Be
        };
    } else if matches!(*backend, CodecBackend::Utf32Bom) {
        *backend = if at_start && input.starts_with(b"\xff\xfe\0\0") {
            CodecBackend::Utf32Le
        } else {
            CodecBackend::Utf32Be
        };
    }
    if at_start {
        let marker = bom(*backend);
        if !marker.is_empty() && input.starts_with(marker) {
            return Some(Token {
                length: marker.len(),
                text: DecodedText::character('\u{feff}'),
                status: DecodeStatus::Bom,
            });
        }
        let conflict = match *backend {
            CodecBackend::Utf16Le => input.starts_with(b"\xfe\xff"),
            CodecBackend::Utf16Be => input.starts_with(b"\xff\xfe"),
            CodecBackend::Utf32Le => input.starts_with(b"\0\0\xfe\xff"),
            CodecBackend::Utf32Be => input.starts_with(b"\xff\xfe\0\0"),
            _ => false,
        };
        if conflict {
            return Some(Token::error(size, DecodeStatus::BomConflict));
        }
    }
    match *backend {
        CodecBackend::Utf8 => utf8(input, last),
        CodecBackend::Utf16Le => utf16(input, last, true),
        CodecBackend::Utf16Be => utf16(input, last, false),
        CodecBackend::Utf32Le | CodecBackend::Utf32Be => {
            let bytes = [input[0], input[1], input[2], input[3]];
            let value = if matches!(*backend, CodecBackend::Utf32Le) {
                u32::from_le_bytes(bytes)
            } else {
                u32::from_be_bytes(bytes)
            };
            Some(char::from_u32(value).map_or_else(
                || Token::error(4, DecodeStatus::Malformed),
                |character| Token::character(4, character),
            ))
        }
        _ => None,
    }
}

fn utf8(input: &[u8], last: bool) -> Option<Token> {
    match std::str::from_utf8(input) {
        Ok(value) => value
            .chars()
            .next()
            .map(|character| Token::character(character.len_utf8(), character)),
        Err(error) if error.valid_up_to() != 0 => {
            let value = std::str::from_utf8(&input[..error.valid_up_to()]).ok()?;
            value
                .chars()
                .next()
                .map(|character| Token::character(character.len_utf8(), character))
        }
        Err(error) => match error.error_len() {
            Some(length) => Some(Token::error(length, DecodeStatus::Malformed)),
            None => last.then(|| Token::error(input.len(), DecodeStatus::Incomplete)),
        },
    }
}

fn utf16(input: &[u8], last: bool, little: bool) -> Option<Token> {
    let word = |bytes: &[u8]| {
        if little {
            u16::from_le_bytes([bytes[0], bytes[1]])
        } else {
            u16::from_be_bytes([bytes[0], bytes[1]])
        }
    };
    let first = word(input);
    if (0xd800..=0xdbff).contains(&first) {
        if input.len() < 4 {
            return last.then(|| Token::error(input.len(), DecodeStatus::Incomplete));
        }
        let second = word(&input[2..]);
        if !(0xdc00..=0xdfff).contains(&second) {
            return Some(Token::error(2, DecodeStatus::Malformed));
        }
        let scalar = 0x10000 + ((u32::from(first) - 0xd800) << 10) + u32::from(second) - 0xdc00;
        return char::from_u32(scalar).map(|character| Token::character(4, character));
    }
    Some(char::from_u32(u32::from(first)).map_or_else(
        || Token::error(2, DecodeStatus::Malformed),
        |character| Token::character(2, character),
    ))
}
