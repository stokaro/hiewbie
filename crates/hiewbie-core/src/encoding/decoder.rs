use super::{
    CodecBackend, DecodeError, DecodeStatus, DecodedText, DecodedUnit, EncodingId,
    MAX_DECODE_BYTES, MAX_DECODE_UNITS, mapping, multibyte, single_byte, unicode,
};

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct DecodeBatch {
    pub consumed: usize,
    pub units: Vec<DecodedUnit>,
    pub finished: bool,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct DecodeProgress {
    pub consumed: usize,
    pub produced: usize,
    pub finished: bool,
}

#[derive(Clone, Copy, Debug)]
pub(super) struct Token {
    pub length: usize,
    pub text: DecodedText,
    pub status: DecodeStatus,
}

impl Token {
    pub fn character(length: usize, character: char) -> Self {
        Self {
            length,
            text: DecodedText::character(character),
            status: DecodeStatus::Valid,
        }
    }

    pub fn error(length: usize, status: DecodeStatus) -> Self {
        Self {
            length,
            text: DecodedText::character('\u{fffd}'),
            status,
        }
    }
}

/// A bounded decoder and a cloneable random-access checkpoint.
///
/// `offset()` is the next unread input byte, whereas an incomplete unit may own
/// a few preceding bytes. Cloning captures both. Feed only consecutive bytes;
/// restoring this checkpoint never requires rescanning earlier file content.
#[derive(Clone, Debug)]
pub struct Decoder {
    id: EncodingId,
    backend: CodecBackend,
    next_offset: u64,
    alignment_origin: u64,
    pending: [u8; 8],
    pending_len: usize,
    at_start: bool,
    eof: bool,
    finished: bool,
    requires_checkpoint: bool,
    iso: multibyte::IsoState,
}

impl Decoder {
    pub fn new(id: EncodingId, source_offset: u64) -> Self {
        let backend = id.profile().backend;
        Self {
            id,
            backend,
            next_offset: source_offset,
            alignment_origin: 0,
            pending: [0; 8],
            pending_len: 0,
            at_start: source_offset == 0,
            eof: false,
            finished: false,
            requires_checkpoint: source_offset != 0 && multibyte::is_stateful(backend),
            iso: multibyte::IsoState::default(),
        }
    }

    /// Use a deliberate absolute code-unit origin, e.g. the existing odd UTF-16
    /// view. Misaligned leading bytes are reported, never silently skipped.
    pub fn with_alignment(id: EncodingId, source_offset: u64, origin: u64) -> Self {
        Self {
            alignment_origin: origin,
            ..Self::new(id, source_offset)
        }
    }

    /// Resume immediately after a verified ISO-2022-JP designation. The caller
    /// must read those exact three bytes from the same document generation.
    /// A sparse checkpoint cache can therefore seek without decoding from byte 0.
    pub fn after_designation(
        id: EncodingId,
        source_offset: u64,
        designation: [u8; 3],
    ) -> Result<Self, DecodeError> {
        if !multibyte::is_stateful(id.profile().backend) {
            return Err(DecodeError::InvalidCheckpoint);
        }
        multibyte::IsoState::after_designation(designation)
            .ok_or(DecodeError::InvalidCheckpoint)?;
        if source_offset < 3 {
            return Err(DecodeError::InvalidCheckpoint);
        }
        let mut result = Self::new(id, source_offset);
        result.requires_checkpoint = false;
        result.pending[..3].copy_from_slice(&designation);
        result.pending_len = 3;
        Ok(result)
    }

    pub const fn offset(&self) -> u64 {
        self.next_offset
    }
    pub const fn finished(&self) -> bool {
        self.finished
    }
    pub const fn encoding(&self) -> EncodingId {
        self.id
    }
    pub fn checkpoint(&self) -> Self {
        self.clone()
    }

    pub(super) fn iso_resume_state(&self) -> (multibyte::IsoState, &[u8]) {
        (self.iso, &self.pending[..self.pending_len])
    }

    /// The BOM-negotiated explicit Unicode profile, or the original profile.
    pub fn resolved_encoding(&self) -> EncodingId {
        match self.backend {
            CodecBackend::Utf16Le => EncodingId::UTF16LE,
            CodecBackend::Utf16Be | CodecBackend::Utf16Bom => EncodingId::UTF16BE,
            CodecBackend::Utf32Le => EncodingId::UTF32LE,
            CodecBackend::Utf32Be | CodecBackend::Utf32Bom => EncodingId::UTF32BE,
            _ => self.id,
        }
    }

    pub fn feed(
        &mut self,
        input: &[u8],
        last: bool,
        max_units: usize,
    ) -> Result<DecodeBatch, DecodeError> {
        let mut units = Vec::new();
        let progress = self.feed_with(input, last, max_units, |unit| units.push(unit))?;
        Ok(DecodeBatch {
            consumed: progress.consumed,
            units,
            finished: progress.finished,
        })
    }

    /// Decode at most 64 KiB and `max_units` without allocating output storage.
    /// Cancellation is implemented by stopping between these bounded calls.
    /// Re-push `input[consumed..]`; a true `last` applies only after all supplied
    /// input was consumed. Finalization can be resumed with an empty slice.
    pub fn feed_with(
        &mut self,
        input: &[u8],
        last: bool,
        max_units: usize,
        mut emit: impl FnMut(DecodedUnit),
    ) -> Result<DecodeProgress, DecodeError> {
        if self.requires_checkpoint {
            return Err(DecodeError::CheckpointRequired);
        }
        if max_units == 0 || max_units > MAX_DECODE_UNITS {
            return Err(DecodeError::OutputLimit);
        }
        if self.finished {
            return if input.is_empty() {
                Ok(DecodeProgress {
                    consumed: 0,
                    produced: 0,
                    finished: true,
                })
            } else {
                Err(DecodeError::Finished)
            };
        }
        if self.eof && !input.is_empty() {
            return Err(DecodeError::Finished);
        }
        self.next_offset
            .checked_add(input.len().min(MAX_DECODE_BYTES) as u64)
            .ok_or(DecodeError::OffsetOverflow)?;
        let mut consumed = 0;
        let mut produced = 0;
        while produced < max_units {
            let final_input = self.eof || last && consumed == input.len();
            if self.pending_len != 0 {
                let start = self.next_offset - self.pending_len as u64;
                if let Some(token) = self.next_token(start, final_input)? {
                    if token.length == 0 || token.length > self.pending_len {
                        return Err(DecodeError::UnsupportedBackend);
                    }
                    let end = start
                        .checked_add(token.length as u64)
                        .ok_or(DecodeError::OffsetOverflow)?;
                    self.pending.copy_within(token.length..self.pending_len, 0);
                    self.pending_len -= token.length;
                    self.at_start = false;
                    emit(DecodedUnit {
                        source: start..end,
                        text: token.text,
                        status: token.status,
                    });
                    produced += 1;
                    continue;
                }
            }
            if consumed < input.len() && consumed < MAX_DECODE_BYTES {
                if self.pending_len == self.pending.len() {
                    return Err(DecodeError::UnsupportedBackend);
                }
                self.pending[self.pending_len] = input[consumed];
                self.pending_len += 1;
                self.next_offset += 1;
                consumed += 1;
                continue;
            }
            if final_input {
                self.eof = true;
                self.finished = self.pending_len == 0;
            }
            break;
        }
        // A step can hit the output budget exactly on its last complete unit.
        if last && consumed == input.len() && self.pending_len == 0 {
            self.eof = true;
            self.finished = true;
        }
        Ok(DecodeProgress {
            consumed,
            produced,
            finished: self.finished,
        })
    }

    fn next_token(&mut self, source_offset: u64, last: bool) -> Result<Option<Token>, DecodeError> {
        let pending = &self.pending[..self.pending_len];
        let width = unicode::width(self.backend);
        if width > 1 {
            let position = source_offset.wrapping_sub(self.alignment_origin) % width as u64;
            if position != 0 {
                let count = width - position as usize;
                if pending.len() < count && !last {
                    return Ok(None);
                }
                return Ok(Some(Token::error(
                    count.min(pending.len()),
                    DecodeStatus::Malformed,
                )));
            }
        }
        match self.backend {
            CodecBackend::Ascii => Ok(Some(if pending[0].is_ascii() {
                Token::character(1, char::from(pending[0]))
            } else {
                Token::error(1, DecodeStatus::Malformed)
            })),
            CodecBackend::SingleByte(_) => {
                Ok(Some(match single_byte::decode_byte(self.id, pending[0]) {
                    Some(character) => Token::character(1, character),
                    None => Token::error(1, DecodeStatus::Malformed),
                }))
            }
            CodecBackend::MultiByte(_) => Ok(match mapping::decode(self.id, pending) {
                mapping::TableDecode::Mapped {
                    character, bytes, ..
                } => Some(Token::character(bytes, character)),
                mapping::TableDecode::Malformed { bytes } => {
                    Some(Token::error(bytes, DecodeStatus::Malformed))
                }
                mapping::TableDecode::Incomplete => {
                    last.then(|| Token::error(pending.len(), DecodeStatus::Incomplete))
                }
            }),
            CodecBackend::EncodingRs(name) => {
                multibyte::decode_token(name, pending, last, &mut self.iso)
            }
            _ => Ok(unicode::decode_token(
                &mut self.backend,
                pending,
                last,
                self.at_start,
            )),
        }
    }
}

/// Convenience decoder for one bounded window. Streaming consumers should use
/// `Decoder::feed_with` to avoid retaining an output vector.
pub fn decode(
    id: EncodingId,
    bytes: &[u8],
    source_offset: u64,
) -> Result<Vec<DecodedUnit>, DecodeError> {
    if bytes.len() > MAX_DECODE_BYTES {
        return Err(DecodeError::InputLimit);
    }
    let mut decoder = Decoder::new(id, source_offset);
    let mut output = Vec::new();
    let progress = decoder.feed_with(bytes, true, MAX_DECODE_UNITS, |unit| output.push(unit))?;
    if progress.consumed != bytes.len() || !progress.finished {
        return Err(DecodeError::OutputLimit);
    }
    Ok(output)
}

/// Decode the first complete source unit in a caller-supplied bounded window.
/// Stateful mid-file windows require an explicit checkpoint and return `None`.
pub fn decode_first(id: EncodingId, bytes: &[u8], source_offset: u64) -> Option<DecodedUnit> {
    if bytes.is_empty() {
        return None;
    }
    let mut decoder = Decoder::new(id, source_offset);
    decoder
        .feed(&bytes[..bytes.len().min(8)], true, 1)
        .ok()?
        .units
        .into_iter()
        .next()
}
