//! Bounded reconstruction for an arbitrary document offset. A frontend can
//! cache `Decoder::checkpoint()` with its document generation for sequential
//! scrolling; this fallback never scans an entire large file.

use super::{
    CodecBackend, DecodeError, DecodeStatus, Decoder, EncodingId, MAX_DECODE_UNITS, multibyte,
};
use crate::{ByteSource, Document, Error, FileOffset};

pub const MAX_SEEK_BYTES: usize = 65_536;

/// Verify that the cursor starts a complete, editable source character.
/// Return its byte width for overwrite, or zero for insertion.
pub fn character_edit_span<S: ByteSource>(
    document: &mut Document<S>,
    id: EncodingId,
    cursor: FileOffset,
    inserting: bool,
) -> Result<u8, Error> {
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
    mut id: EncodingId,
    offset: u64,
    mut canceled: impl FnMut() -> bool,
) -> Result<Decoder, Error> {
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
        _ => budget,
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
            return Err(analysis(DecodeError::CheckpointRequired));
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
            .ok_or_else(|| analysis(DecodeError::CheckpointRequired))?;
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
        let end = (position + 4096).min(window.len());
        let progress = decoder
            .feed_with(&window[position..end], false, MAX_DECODE_UNITS, |_| {})
            .map_err(analysis)?;
        if progress.consumed == 0 {
            return Err(analysis(DecodeError::InvalidCheckpoint));
        }
        position += progress.consumed;
    }
    Ok(decoder)
}

fn analysis(error: DecodeError) -> Error {
    Error::Analysis(error.to_string())
}
