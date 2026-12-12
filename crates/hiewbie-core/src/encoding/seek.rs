//! Bounded reconstruction and incremental indexing for arbitrary document offsets.

use std::collections::BTreeMap;

use super::{
    CodecBackend, DecodeError, DecodeStatus, Decoder, EncodingId, MAX_DECODE_UNITS, multibyte,
};
use crate::{ByteSource, Document, Error, FileOffset};

pub const MAX_SEEK_BYTES: usize = 65_536;

const MAX_CHECKPOINTS: usize = 256;
const REPLAY_CHUNK: usize = 4096;

#[derive(Debug, Default)]
pub(crate) struct DecoderCheckpoints {
    generation: u64,
    tick: u64,
    entries: BTreeMap<(&'static str, u64), (u64, Decoder)>,
}

impl DecoderCheckpoints {
    fn use_generation(&mut self, generation: u64) {
        if self.generation != generation {
            self.generation = generation;
            self.entries.clear();
            self.tick = 0;
        }
    }

    fn nearest(
        &mut self,
        generation: u64,
        id: EncodingId,
        offset: u64,
        minimum: u64,
    ) -> Option<Decoder> {
        self.use_generation(generation);
        if generation == u64::MAX {
            return None;
        }
        let name = id.as_str();
        let (_, (used, decoder)) = self
            .entries
            .range_mut((name, minimum)..=(name, offset))
            .next_back()?;
        self.tick = self.tick.saturating_add(1);
        *used = self.tick;
        Some(decoder.checkpoint())
    }

    fn remember(&mut self, generation: u64, id: EncodingId, decoder: &Decoder) {
        self.use_generation(generation);
        if generation == u64::MAX {
            return;
        }
        self.tick = self.tick.saturating_add(1);
        self.entries.insert(
            (id.as_str(), decoder.offset()),
            (self.tick, decoder.checkpoint()),
        );
        if self.entries.len() > MAX_CHECKPOINTS
            && let Some(key) = self
                .entries
                .iter()
                .min_by_key(|(_, (used, _))| *used)
                .map(|(key, _)| *key)
        {
            self.entries.remove(&key);
        }
    }
}

/// A completed decoder, or the next source position reached so far.
#[derive(Debug)]
pub enum DecoderIndexProgress {
    Ready(Decoder),
    Pending { indexed_until: u64 },
}

/// Byte positions reported while an operation is proving decoder context.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct DecoderIndexPosition {
    pub indexed_until: u64,
    pub target: u64,
}

/// Retain the context phase of an incremental consumer without holding a
/// decoder or a document borrow across worker steps.
#[derive(Clone, Debug, Default)]
pub(crate) struct DecoderSeek {
    indexed_until: Option<u64>,
}

impl DecoderSeek {
    pub(crate) fn position(&self, target: u64) -> Option<DecoderIndexPosition> {
        self.indexed_until
            .map(|indexed_until| DecoderIndexPosition {
                indexed_until,
                target,
            })
    }

    pub(crate) fn step<S: ByteSource>(
        &mut self,
        document: &mut Document<S>,
        id: EncodingId,
        target: u64,
        budget: usize,
    ) -> Result<Option<Decoder>, Error> {
        if budget == 0 {
            return Ok(None);
        }
        if self.indexed_until.is_none() {
            return match bounded_decoder_at(
                document,
                id,
                target,
                budget.min(MAX_SEEK_BYTES),
                || false,
            ) {
                Ok(decoder) => Ok(Some(decoder)),
                Err(Error::DecoderCheckpointRequired { .. }) => {
                    self.indexed_until = Some(0);
                    Ok(None)
                }
                Err(error) => Err(error),
            };
        }
        match index_decoder_step(document, id, target, budget, || false)? {
            DecoderIndexProgress::Pending { indexed_until } => {
                self.indexed_until = Some(indexed_until);
                Ok(None)
            }
            DecoderIndexProgress::Ready(decoder) => {
                self.indexed_until = None;
                Ok(Some(decoder))
            }
        }
    }
}

/// Advance toward an uncached offset by at most `byte_budget` bytes, capped at
/// [`MAX_SEEK_BYTES`]. Call again with the same offset to reuse the work. The
/// cache belongs to the document and uses the canonical profile with its
/// default alignment. Its in-memory state is never serialized across builds.
pub fn index_decoder_step<S: ByteSource>(
    document: &mut Document<S>,
    id: EncodingId,
    offset: u64,
    byte_budget: usize,
    mut canceled: impl FnMut() -> bool,
) -> Result<DecoderIndexProgress, Error> {
    validate_offset(document, offset, &mut canceled)?;
    if byte_budget == 0 {
        return Err(Error::Unavailable(
            "Decoder indexing requires a positive byte budget",
        ));
    }
    let generation = document.generation();
    let mut decoder = document
        .decoder_checkpoints
        .nearest(generation, id, offset, 0)
        .unwrap_or_else(|| Decoder::new(id, 0));
    let end = offset.min(
        decoder
            .offset()
            .saturating_add(byte_budget.min(MAX_SEEK_BYTES) as u64),
    );
    replay_document(document, &mut decoder, end, &mut canceled)?;
    document
        .decoder_checkpoints
        .remember(generation, id, &decoder);
    if end == offset {
        Ok(DecoderIndexProgress::Ready(decoder))
    } else {
        Ok(DecoderIndexProgress::Pending { indexed_until: end })
    }
}

/// Verify that the cursor starts a complete, editable source character.
/// Return its byte width for overwrite, or zero for insertion.
pub fn character_edit_span<S: ByteSource>(
    document: &mut Document<S>,
    id: EncodingId,
    cursor: FileOffset,
    inserting: bool,
) -> Result<u8, Error> {
    if !id.supports_character_edit() {
        return Err(Error::Unavailable(
            "This encoding requires a checked Text patch",
        ));
    }
    let position = cursor.get();
    let mut decoder = decoder_at(document, id, position)?;
    let mut bytes = [0; 8];
    let count = document.read_at(FileOffset::new(decoder.offset()), &mut bytes)?;
    let eof = decoder.offset().saturating_add(count as u64) == document.len();
    let batch = decoder.feed(&bytes[..count], eof, 8).map_err(analysis)?;
    if let Some(unit) = batch.units.iter().find(|unit| unit.source.end > position)
        && unit.source.start == position
        && matches!(unit.status, DecodeStatus::Valid | DecodeStatus::Bom)
        && let Ok(width @ 1..=4) = u8::try_from(unit.source.end - position)
    {
        return Ok(if inserting { 0 } else { width });
    }
    if inserting
        && position == document.len()
        && batch.units.iter().all(super::DecodedUnit::is_valid)
    {
        return Ok(0);
    }
    Err(Error::Unavailable(
        "Move to a valid source character boundary",
    ))
}

/// Reconstruct the decoder immediately before `offset`. Any incomplete source
/// unit beginning before it remains in the decoder and is emitted with its
/// original start when subsequent input completes it. Callers must not use a
/// mid-character cursor as an edit boundary merely because a decoder exists.
pub fn decoder_at<S: ByteSource>(
    document: &mut Document<S>,
    id: EncodingId,
    offset: u64,
) -> Result<Decoder, Error> {
    decoder_at_with_cancel(document, id, offset, || false)
}

pub fn decoder_at_with_cancel<S: ByteSource>(
    document: &mut Document<S>,
    id: EncodingId,
    offset: u64,
    canceled: impl FnMut() -> bool,
) -> Result<Decoder, Error> {
    bounded_decoder_at(document, id, offset, MAX_SEEK_BYTES, canceled)
}

fn bounded_decoder_at<S: ByteSource>(
    document: &mut Document<S>,
    mut id: EncodingId,
    offset: u64,
    contextual_budget: usize,
    mut canceled: impl FnMut() -> bool,
) -> Result<Decoder, Error> {
    validate_offset(document, offset, &mut canceled)?;
    let contextual = matches!(
        id.profile().backend,
        CodecBackend::MultiByte(_) | CodecBackend::EncodingRs(_)
    );
    let generation = document.generation();
    if contextual
        && let Some(mut decoder) = document.decoder_checkpoints.nearest(
            generation,
            id,
            offset,
            offset.saturating_sub(contextual_budget as u64),
        )
    {
        replay_document(document, &mut decoder, offset, &mut canceled)?;
        document
            .decoder_checkpoints
            .remember(generation, id, &decoder);
        return Ok(decoder);
    }
    let mut budget = MAX_SEEK_BYTES;
    match id.profile().backend {
        CodecBackend::Utf16Bom | CodecBackend::Utf32Bom => {
            let mut prefix = [0; 4];
            let count = document.read_at(FileOffset::new(0), &mut prefix)?;
            budget -= count;
            id = match id.profile().backend {
                CodecBackend::Utf16Bom if prefix[..count].starts_with(b"\xff\xfe") => {
                    EncodingId::UTF16LE
                }
                CodecBackend::Utf16Bom => EncodingId::UTF16BE,
                CodecBackend::Utf32Bom if prefix[..count].starts_with(b"\xff\xfe\0\0") => {
                    EncodingId::UTF32LE
                }
                _ => EncodingId::UTF32BE,
            };
        }
        _ => {}
    }
    let backend = id.profile().backend;
    let lookbehind = match backend {
        CodecBackend::Ascii | CodecBackend::SingleByte(_) => 0,
        CodecBackend::Utf8 => 3,
        CodecBackend::Utf16Le | CodecBackend::Utf16Be => (offset % 2 + 2) as usize,
        CodecBackend::Utf32Le | CodecBackend::Utf32Be => (offset % 4) as usize,
        _ => contextual_budget.min(budget),
    };
    let start = offset.saturating_sub(lookbehind as u64);
    let count = (offset - start) as usize;
    if count == 0 {
        return Ok(Decoder::new(id, offset));
    }
    let mut window = vec![0; count];
    document.read_at(FileOffset::new(start), &mut window)?;
    if canceled() {
        return Err(Error::Canceled("encoding seek"));
    }
    let checkpoint_required = || Error::DecoderCheckpointRequired {
        encoding: id,
        offset: FileOffset::new(offset),
    };
    let (mut decoder, mut position) = if multibyte::is_stateful(backend) {
        if let Some(position) = window.windows(3).rposition(|bytes| {
            matches!(
                bytes,
                [0x1b, b'(', b'B' | b'J' | b'I'] | [0x1b, b'$', b'@' | b'B']
            )
        }) {
            let after = position + 3;
            let designation = [window[position], window[position + 1], window[position + 2]];
            (
                Decoder::after_designation(id, start + after as u64, designation)
                    .map_err(analysis)?,
                after,
            )
        } else if start == 0 {
            (Decoder::new(id, 0), 0)
        } else {
            return Err(checkpoint_required());
        }
    } else if matches!(
        backend,
        CodecBackend::MultiByte(_) | CodecBackend::EncodingRs(_)
    ) && start != 0
    {
        // These bytes cannot be trail bytes in any shipped stateless CJK map.
        // The generated-table test verifies that invariant for every mapping.
        let after = window
            .iter()
            .rposition(|byte| matches!(byte, 0 | b'\r' | b'\n' | b' '))
            .map(|index| index + 1)
            .ok_or_else(checkpoint_required)?;
        (Decoder::new(id, start + after as u64), after)
    } else if matches!(backend, CodecBackend::Utf8) {
        let position = window
            .iter()
            .rposition(|byte| byte & 0xc0 != 0x80)
            .unwrap_or(0);
        (Decoder::new(id, start + position as u64), position)
    } else {
        (Decoder::new(id, start), 0)
    };
    while position < window.len() {
        if canceled() {
            return Err(Error::Canceled("encoding seek"));
        }
        let end = (position + REPLAY_CHUNK).min(window.len());
        replay_chunk(&mut decoder, &window[position..end])?;
        position = end;
    }
    if contextual {
        document
            .decoder_checkpoints
            .remember(generation, id, &decoder);
    }
    Ok(decoder)
}

fn validate_offset<S: ByteSource>(
    document: &Document<S>,
    offset: u64,
    canceled: &mut impl FnMut() -> bool,
) -> Result<(), Error> {
    if offset > document.len() {
        return Err(Error::OutOfBounds {
            offset,
            length: 0,
            document_len: document.len(),
        });
    }
    if canceled() {
        return Err(Error::Canceled("encoding seek"));
    }
    Ok(())
}

fn replay_document<S: ByteSource>(
    document: &mut Document<S>,
    decoder: &mut Decoder,
    end: u64,
    canceled: &mut impl FnMut() -> bool,
) -> Result<(), Error> {
    let mut bytes = [0; REPLAY_CHUNK];
    while decoder.offset() < end {
        if canceled() {
            return Err(Error::Canceled("encoding seek"));
        }
        let count = (end - decoder.offset()).min(REPLAY_CHUNK as u64) as usize;
        let chunk = &mut bytes[..count];
        document.read_at(FileOffset::new(decoder.offset()), chunk)?;
        replay_chunk(decoder, chunk)?;
    }
    if canceled() {
        return Err(Error::Canceled("encoding seek"));
    }
    Ok(())
}

fn replay_chunk(decoder: &mut Decoder, bytes: &[u8]) -> Result<(), Error> {
    let progress = decoder
        .feed_with(bytes, false, MAX_DECODE_UNITS, |_| {})
        .map_err(analysis)?;
    if progress.consumed != bytes.len() {
        return Err(analysis(DecodeError::InvalidCheckpoint));
    }
    Ok(())
}

fn analysis(error: DecodeError) -> Error {
    Error::Analysis(error.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn checkpoint_limit_retains_recent_offsets_and_separates_profiles() {
        let mut index = DecoderCheckpoints::default();
        for offset in 0..MAX_CHECKPOINTS as u64 {
            index.remember(0, EncodingId::UTF8, &Decoder::new(EncodingId::UTF8, offset));
        }
        assert!(index.nearest(0, EncodingId::UTF8, 0, 0).is_some());
        assert!(index.nearest(0, EncodingId::UTF16, 0, 0).is_none());
        index.remember(0, EncodingId::UTF16, &Decoder::new(EncodingId::UTF16, 0));
        assert_eq!(index.entries.len(), MAX_CHECKPOINTS);
        assert!(index.nearest(0, EncodingId::UTF8, 1, 1).is_none());
        assert!(index.nearest(0, EncodingId::UTF8, 0, 0).is_some());
        assert!(index.nearest(0, EncodingId::UTF16, 0, 0).is_some());
        assert!(index.nearest(1, EncodingId::UTF16, 0, 0).is_none());
        assert!(index.entries.is_empty());
    }
}
