//! Bounded adapters over pinned encoding_rs, never host locale converters.
//!
//! The decoder is reconstructed from a short designation/pending-byte state so
//! its checkpoints are cloneable. Upstream owns all CJK character mappings and
//! validation. A token probe uses at most four source bytes, plus a three-byte
//! ISO-2022 designation and a dummy scalar to reconstruct the output flag.

use super::{
    CodecBackend, DecodeError, DecodeStatus, DecodedText, Decoder, EncodeError, EncodingId,
    MAX_DECODE_UNITS, MAX_ENCODE_BYTES, decoder::Token,
};
use encoding_rs::{DecoderResult, EncoderResult};

pub(super) fn is_stateful(backend: CodecBackend) -> bool {
    matches!(backend, CodecBackend::EncodingRs("iso-2022-jp"))
}

#[derive(Clone, Copy, Debug, Default)]
pub(super) struct IsoState {
    designation: Option<[u8; 3]>,
    previous_escape: bool,
}

impl IsoState {
    pub(super) const fn designation(self) -> Option<[u8; 3]> {
        self.designation
    }

    pub(super) const fn follows_escape(self) -> bool {
        self.previous_escape
    }

    pub fn after_designation(bytes: [u8; 3]) -> Option<Self> {
        valid_designation(&bytes).then_some(Self {
            designation: Some(bytes),
            previous_escape: true,
        })
    }

    fn configure(self, decoder: &mut encoding_rs::Decoder) -> Result<(), DecodeError> {
        if let Some(designation) = self.designation {
            let mut output = [0; 32];
            let (result, consumed, _) =
                decoder.decode_to_utf8_without_replacement(&designation, &mut output, false);
            if result != DecoderResult::InputEmpty || consumed != 3 {
                return Err(DecodeError::UnsupportedBackend);
            }
            if !self.previous_escape {
                let dummy: &[u8] = if designation[1] == b'$' { b"!!" } else { b"!" };
                let (result, consumed, _) =
                    decoder.decode_to_utf8_without_replacement(dummy, &mut output, false);
                if result != DecoderResult::InputEmpty || consumed != dummy.len() {
                    return Err(DecodeError::UnsupportedBackend);
                }
            }
        }
        Ok(())
    }
}

fn valid_designation(bytes: &[u8]) -> bool {
    matches!(
        bytes,
        [0x1b, b'(', b'B' | b'J' | b'I'] | [0x1b, b'$', b'@' | b'B']
    )
}

fn codec(name: &str) -> Option<&'static encoding_rs::Encoding> {
    Some(match name {
        "shift_jis" => encoding_rs::SHIFT_JIS,
        "euc-jp" => encoding_rs::EUC_JP,
        "iso-2022-jp" => encoding_rs::ISO_2022_JP,
        "gb18030" => encoding_rs::GB18030,
        "gbk" => encoding_rs::GBK,
        "big5" => encoding_rs::BIG5,
        "euc-kr" => encoding_rs::EUC_KR,
        _ => return None,
    })
}

fn probe(
    name: &str,
    input: &[u8],
    last: bool,
    iso: IsoState,
) -> Result<(DecoderResult, usize, DecodedText), DecodeError> {
    let mut decoder = codec(name)
        .ok_or(DecodeError::UnsupportedBackend)?
        .new_decoder_without_bom_handling();
    if name == "iso-2022-jp" {
        iso.configure(&mut decoder)?;
    }
    let mut output = [0; 32];
    let (result, read, written) =
        decoder.decode_to_utf8_without_replacement(input, &mut output, last);
    let text = std::str::from_utf8(&output[..written])
        .ok()
        .and_then(DecodedText::from_str)
        .ok_or(DecodeError::UnsupportedBackend)?;
    Ok((result, read, text))
}

pub(super) fn decode_token(
    name: &str,
    input: &[u8],
    last: bool,
    iso: &mut IsoState,
) -> Result<Option<Token>, DecodeError> {
    let stateful = name == "iso-2022-jp";
    if !stateful && input[0].is_ascii() {
        return Ok(Some(Token::character(1, char::from(input[0]))));
    }
    if stateful && input.len() >= 3 && valid_designation(&input[..3]) {
        // WHATWG diagnoses the *previous* escape when two designations are
        // consecutive. Retain up to six bytes until ownership is knowable.
        if input.len() == 3 && !last {
            return Ok(None);
        }
        if input.get(3) == Some(&0x1b) && input.len() < 6 && !last {
            let possible = input.get(4).is_none_or(|byte| matches!(byte, b'(' | b'$'));
            if possible {
                return Ok(None);
            }
        }
        let redundant = input.len() >= 6 && valid_designation(&input[3..6]);
        *iso = IsoState::after_designation([input[0], input[1], input[2]])
            .ok_or(DecodeError::InvalidCheckpoint)?;
        // Any following complete designation is held separately above. A real
        // payload or malformed escape clears this flag in the upstream codec.
        iso.previous_escape = false;
        return Ok(Some(if redundant {
            Token::error(3, DecodeStatus::Malformed)
        } else {
            Token {
                length: 3,
                text: DecodedText::empty(),
                status: DecodeStatus::Control,
            }
        }));
    }
    // Probe progressively so two neighboring ASCII characters never acquire
    // one combined source span after a malformed sequence is reprocessed.
    for end in 1..=input.len() {
        let (mut result, mut read, mut text) = probe(name, &input[..end], false, *iso)?;
        let truncated =
            result == DecoderResult::InputEmpty && text.is_empty() && last && end == input.len();
        if truncated {
            (result, read, text) = probe(name, &input[..end], true, *iso)?;
        }
        if !text.is_empty() {
            let length = match result {
                DecoderResult::Malformed(malformed, after) => {
                    read.checked_sub(usize::from(malformed) + usize::from(after))
                }
                _ => Some(read),
            }
            .filter(|length| *length != 0)
            .ok_or(DecodeError::UnsupportedBackend)?;
            iso.previous_escape = false;
            return Ok(Some(Token {
                length,
                text,
                status: DecodeStatus::Valid,
            }));
        }
        match result {
            DecoderResult::Malformed(_, after) => {
                let length = read
                    .checked_sub(usize::from(after))
                    .filter(|length| *length != 0)
                    .ok_or(DecodeError::UnsupportedBackend)?;
                iso.previous_escape = false;
                return Ok(Some(Token::error(
                    length,
                    if truncated {
                        DecodeStatus::Incomplete
                    } else {
                        DecodeStatus::Malformed
                    },
                )));
            }
            DecoderResult::InputEmpty => {}
            DecoderResult::OutputFull => return Err(DecodeError::UnsupportedBackend),
        }
    }
    Ok(None)
}

pub(super) fn encode(id: EncodingId, name: &str, text: &str) -> Result<Vec<u8>, EncodeError> {
    let encoding = codec(name).ok_or(EncodeError::Unsupported)?;
    let mut encoder = encoding.new_encoder();
    let mut output = Vec::with_capacity(text.len());
    for (text_offset, character) in text.char_indices() {
        let mut scalar = [0; 4];
        let input = character.encode_utf8(&mut scalar);
        let mut bytes = [0; 32];
        let (result, consumed, written) =
            encoder.encode_from_utf8_without_replacement(input, &mut bytes, false);
        if matches!(result, EncoderResult::Unmappable(_)) {
            return Err(EncodeError::Unmappable {
                encoding: id,
                character,
                text_offset,
            });
        }
        if result != EncoderResult::InputEmpty || consumed != input.len() {
            return Err(EncodeError::Unsupported);
        }
        output.extend_from_slice(&bytes[..written]);
        if output.len() > MAX_ENCODE_BYTES {
            return Err(EncodeError::LimitExceeded);
        }
    }
    let mut bytes = [0; 32];
    let (result, _, written) = encoder.encode_from_utf8_without_replacement("", &mut bytes, true);
    if result != EncoderResult::InputEmpty {
        return Err(EncodeError::Unsupported);
    }
    output.extend_from_slice(&bytes[..written]);
    if output.len() > MAX_ENCODE_BYTES {
        return Err(EncodeError::LimitExceeded);
    }

    // WHATWG has compatibility-only encoder mappings (e.g. Shift_JIS yen to
    // backslash). Reject them: a strict edit must preserve the supplied Unicode.
    let mut expected = text.char_indices();
    let mut decoder = Decoder::new(id, 0);
    let mut position = 0;
    let mut mismatch = None;
    while !decoder.finished() {
        let progress = decoder
            .feed_with(&output[position..], true, MAX_DECODE_UNITS, |unit| {
                if mismatch.is_some() {
                    return;
                }
                if !unit.is_valid() {
                    mismatch = expected.next().or(Some((text.len(), '\u{fffd}')));
                    return;
                }
                for actual in unit.text.chars() {
                    match expected.next() {
                        Some((_, wanted)) if actual == wanted => {}
                        difference => {
                            mismatch = difference.or(Some((text.len(), actual)));
                            break;
                        }
                    }
                }
            })
            .map_err(|_| EncodeError::Unsupported)?;
        position += progress.consumed;
        if mismatch.is_some() {
            break;
        }
    }
    if let Some((text_offset, character)) = mismatch.or_else(|| expected.next()) {
        return Err(EncodeError::NonRoundTrip {
            encoding: id,
            character,
            text_offset,
        });
    }
    Ok(output)
}
