//! Offline, byte-addressed native character encodings.
//!
//! An encoding is an interpretation of bytes, never a document mutation. Every
//! decoded unit owns an exact, nonempty source range, including errors and state
//! changes. The streaming decoder retains at most eight source bytes and a small
//! cloneable state; callers bound work and output independently of file length.

mod catalog;
mod decoder;
mod detection;
mod iso_patch;
mod mapping;
mod multibyte;
mod report;
mod seek;
mod single_byte;
mod statistical;
mod unicode;

pub use catalog::{
    CATALOG_VERSION, CodecBackend, EncodingCapabilities, EncodingFamily, EncodingId,
    EncodingProfile, UNIQUE_MAPPING_COUNT, profiles, resolve,
};
pub use decoder::{DecodeBatch, DecodeProgress, Decoder, decode, decode_first};
pub use detection::{
    AUTO_SAMPLE_BYTES, Detection, DetectionEvidence, MAX_DETECTION_BYTES, ScopedDetection, detect,
    detect_auto, detect_range,
};
pub use iso_patch::{IsoPatchDraft, IsoPatchPreview, IsoPatchProgress, IsoPatchTransition};
pub use report::{EncodingSupport, EncodingSupportMatrix, support_matrix};
pub(crate) use seek::{DecoderCheckpoints, DecoderSeek};
pub use seek::{
    DecoderIndexPosition, DecoderIndexProgress, MAX_SEEK_BYTES, character_edit_span, decoder_at,
    decoder_at_with_cancel, index_decoder_step,
};
pub use single_byte::{decode_byte, encode_char, is_roundtrip};

use std::{fmt, ops::Deref, ops::Range};

/// Maximum input work in one streaming step, regardless of the supplied slice.
pub const MAX_DECODE_BYTES: usize = 65_536;
/// Maximum retained output units in one convenience decoding call.
pub const MAX_DECODE_UNITS: usize = 65_536;
/// Text edits/search queries must be bounded before encoding.
pub const MAX_ENCODE_TEXT_BYTES: usize = 1_048_576;
pub const MAX_ENCODE_BYTES: usize = 4_194_304;

/// A compact UTF-8 rendering of one source unit (up to two Unicode scalars).
///
/// Big5 has four mappings which produce two scalars. Keeping those together
/// preserves one ownership range without allocating a String for every byte.
#[derive(Clone, Copy, Eq, PartialEq)]
pub struct DecodedText {
    bytes: [u8; 8],
    len: u8,
}

impl DecodedText {
    pub(crate) const fn empty() -> Self {
        Self {
            bytes: [0; 8],
            len: 0,
        }
    }

    pub(crate) fn character(value: char) -> Self {
        let mut result = Self::empty();
        result.len = value.encode_utf8(&mut result.bytes).len() as u8;
        result
    }

    pub(crate) fn from_str(value: &str) -> Option<Self> {
        if value.len() > 8 {
            return None;
        }
        let mut result = Self::empty();
        result.bytes[..value.len()].copy_from_slice(value.as_bytes());
        result.len = value.len() as u8;
        Some(result)
    }

    pub fn as_str(&self) -> &str {
        // All constructors take UTF-8 or encode a valid scalar; no public byte
        // mutation is possible. Keep the validation safe instead of using unsafe.
        std::str::from_utf8(&self.bytes[..usize::from(self.len)]).unwrap_or("\u{fffd}")
    }
}

impl Deref for DecodedText {
    type Target = str;
    fn deref(&self) -> &str {
        self.as_str()
    }
}

impl fmt::Display for DecodedText {
    fn fmt(&self, out: &mut fmt::Formatter<'_>) -> fmt::Result {
        out.write_str(self.as_str())
    }
}

impl fmt::Debug for DecodedText {
    fn fmt(&self, out: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.as_str().fmt(out)
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum DecodeStatus {
    Valid,
    /// An illegal byte sequence or undefined legacy byte.
    Malformed,
    /// A possibly valid sequence was truncated at the actual end of input.
    Incomplete,
    /// A leading Unicode marker. Its bytes and U+FEFF remain represented.
    Bom,
    /// A state transition with no Unicode output, such as an ISO-2022 escape.
    Control,
    /// An explicit endian selection disagrees with a leading marker.
    BomConflict,
}

impl DecodeStatus {
    pub const fn is_valid(self) -> bool {
        matches!(self, Self::Valid | Self::Bom | Self::Control)
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct DecodedUnit {
    pub source: Range<u64>,
    pub text: DecodedText,
    pub status: DecodeStatus,
}

impl DecodedUnit {
    pub const fn is_valid(&self) -> bool {
        self.status.is_valid()
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum DecodeError {
    OffsetOverflow,
    Finished,
    OutputLimit,
    InputLimit,
    UnsupportedBackend,
    CheckpointRequired,
    InvalidCheckpoint,
}

impl fmt::Display for DecodeError {
    fn fmt(&self, out: &mut fmt::Formatter<'_>) -> fmt::Result {
        out.write_str(match self {
            Self::OffsetOverflow => "decoded source range exceeds the u64 offset space",
            Self::Finished => "the native decoder has already reached end of input",
            Self::OutputLimit => "native decoding exceeds the output unit limit",
            Self::InputLimit => "native decoding exceeds the bounded input limit",
            Self::UnsupportedBackend => "the selected native codec backend is unavailable",
            Self::CheckpointRequired => {
                "stateful decoding at this offset requires an earlier checkpoint"
            }
            Self::InvalidCheckpoint => "the native decoder checkpoint is not a character boundary",
        })
    }
}

impl std::error::Error for DecodeError {}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum EncodeError {
    Unmappable {
        encoding: EncodingId,
        character: char,
        text_offset: usize,
    },
    NonRoundTrip {
        encoding: EncodingId,
        character: char,
        text_offset: usize,
    },
    LimitExceeded,
    Unsupported,
}

impl fmt::Display for EncodeError {
    fn fmt(&self, out: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Unmappable {
                encoding,
                character,
                text_offset,
            } => write!(
                out,
                "U+{:04X} at UTF-8 text byte {} is not representable in {}",
                u32::from(*character),
                text_offset,
                encoding.as_str()
            ),
            Self::NonRoundTrip {
                encoding,
                character,
                text_offset,
            } => write!(
                out,
                "U+{:04X} at UTF-8 text byte {} does not round-trip through {}",
                u32::from(*character),
                text_offset,
                encoding.as_str()
            ),
            Self::LimitExceeded => {
                out.write_str("native encoding exceeds the bounded text/output limit")
            }
            Self::Unsupported => out.write_str("the selected profile has no strict encoder"),
        }
    }
}

impl std::error::Error for EncodeError {}

/// Automatic addition of a marker is always explicit. `None` does not remove a
/// U+FEFF supplied by the caller, so existing document markers can be preserved.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum BomPolicy {
    #[default]
    None,
    Add,
}

/// Strictly encode Unicode text. There is no best fit, normalization, default
/// question mark, or implicit BOM. Generic UTF-16/32 use big endian without a
/// marker; resolve the document BOM to an explicit profile before editing.
pub fn encode(id: EncodingId, text: &str) -> Result<Vec<u8>, EncodeError> {
    encode_with_bom(id, text, BomPolicy::None)
}

pub fn encode_with_bom(id: EncodingId, text: &str, bom: BomPolicy) -> Result<Vec<u8>, EncodeError> {
    if text.len() > MAX_ENCODE_TEXT_BYTES {
        return Err(EncodeError::LimitExceeded);
    }
    if !id.profile().capabilities.encode {
        return Err(EncodeError::Unsupported);
    }
    let backend = id.profile().backend;
    if let CodecBackend::EncodingRs(name) = backend {
        return multibyte::encode(id, name, text);
    }
    let mut output = Vec::with_capacity(text.len());
    if bom == BomPolicy::Add && !text.starts_with('\u{feff}') {
        output.extend_from_slice(unicode::bom(backend));
    }
    for (text_offset, character) in text.char_indices() {
        match backend {
            CodecBackend::Ascii => {
                if character.is_ascii() {
                    output.push(character as u8);
                } else {
                    return Err(EncodeError::Unmappable {
                        encoding: id,
                        character,
                        text_offset,
                    });
                }
            }
            CodecBackend::SingleByte(_) => {
                output.push(single_byte::encode_char(id, character).ok_or(
                    EncodeError::Unmappable {
                        encoding: id,
                        character,
                        text_offset,
                    },
                )?);
            }
            CodecBackend::MultiByte(_) => {
                let mut bytes = [0; 4];
                let length = mapping::encode_char(id, character, &mut bytes).ok_or(
                    EncodeError::Unmappable {
                        encoding: id,
                        character,
                        text_offset,
                    },
                )?;
                output.extend_from_slice(&bytes[..length]);
            }
            _ => unicode::encode_character(backend, character, &mut output),
        }
        if output.len() > MAX_ENCODE_BYTES {
            return Err(EncodeError::LimitExceeded);
        }
    }
    Ok(output)
}

/// Characters which must not be sent to a terminal without a presentation
/// policy. This is separate from decoding: the underlying scalar stays intact.
pub fn is_display_control(character: char) -> bool {
    character.is_control()
        || matches!(character,
        '\u{00ad}' | '\u{061c}' | '\u{180e}' | '\u{200b}'..='\u{200f}' |
        '\u{2028}'..='\u{202e}' | '\u{2060}'..='\u{206f}' | '\u{feff}' |
        '\u{fdd0}'..='\u{fdef}' | '\u{e0000}'..='\u{e007f}')
        || u32::from(character) & 0xffff >= 0xfffe
}

/// Input handled by editor commands or unsafe to insert through character entry.
#[must_use]
pub fn is_character_entry_control(character: char) -> bool {
    character.is_control()
        || matches!(
            character,
            '\u{061c}' | '\u{200e}' | '\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}'
        )
}
