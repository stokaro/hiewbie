//! Bounded native viewport checkpoints. Never assume a character boundary or ISO state at a random seek.
use std::collections::BTreeMap;

use hiewbie_core::encoding::{
    CodecBackend, DecodeError, DecodeStatus, DecodedUnit, Decoder, EncodingId,
};
use hiewbie_core::{ByteSource, Document, Error, FileOffset};

const LOOKBEHIND: usize = 64 * 1024;
const CHECKPOINTS: usize = 8192;

#[derive(Default)]
pub(super) struct NativeViewDecoder {
    id: Option<EncodingId>,
    generation: u64,
    checkpoints: BTreeMap<u64, Decoder>,
}

impl NativeViewDecoder {
    pub(super) fn needs_checkpoint(id: EncodingId) -> bool {
        matches!(
            id.profile().backend,
            CodecBackend::EncodingRs(_) | CodecBackend::MultiByte(_)
        )
    }

    pub(super) fn prepare<S: ByteSource>(
        &mut self,
        document: &mut Document<S>,
        id: EncodingId,
        offset: u64,
    ) -> Result<(), Error> {
        if !Self::needs_checkpoint(id) {
            return Ok(());
        }
        if self.id != Some(id) || self.generation != document.generation() {
            self.id = Some(id);
            self.generation = document.generation();
            self.checkpoints.clear();
        }
        if self.checkpoints.contains_key(&offset) {
            return Ok(());
        }
        let earlier = self
            .checkpoints
            .range(..=offset)
            .next_back()
            .filter(|(at, decoder)| {
                offset.saturating_sub(**at) <= LOOKBEHIND as u64 && decoder.offset() <= offset
            })
            .map(|(_, decoder)| decoder.clone());
        let mut decoder = if let Some(decoder) = earlier {
            decoder
        } else {
            hiewbie_core::encoding::decoder_at(document, id, offset)?
        };
        let start = decoder.offset();
        let mut remaining = vec![0; offset.saturating_sub(start) as usize];
        let size = document.read_at(FileOffset::new(start), &mut remaining)?;
        remaining.truncate(size);
        let progress = decoder
            .feed_with(&remaining, false, LOOKBEHIND, |_| {})
            .map_err(|error| Error::Analysis(error.to_string()))?;
        if progress.consumed != remaining.len() || decoder.offset() != offset {
            return Err(Error::Unavailable(
                "Cannot establish the requested encoding checkpoint",
            ));
        }
        self.insert(offset, decoder);
        Ok(())
    }

    fn insert(&mut self, source: u64, decoder: Decoder) {
        self.checkpoints.insert(source, decoder);
        while self.checkpoints.len() > CHECKPOINTS {
            let first = *self
                .checkpoints
                .first_key_value()
                .expect("nonempty bounded cache")
                .0;
            let last = *self
                .checkpoints
                .last_key_value()
                .expect("nonempty bounded cache")
                .0;
            if first.abs_diff(source) >= last.abs_diff(source) {
                self.checkpoints.pop_first();
            } else {
                self.checkpoints.pop_last();
            }
        }
    }

    pub(super) fn first(&self, id: EncodingId, bytes: &[u8], offset: u64) -> Option<DecodedUnit> {
        if !Self::needs_checkpoint(id) {
            return hiewbie_core::encoding::decode_first(id, bytes, offset);
        }
        let mut decoder = self.checkpoints.get(&offset)?.clone();
        let already_read = usize::try_from(decoder.offset().checked_sub(offset)?).ok()?;
        let batch = decoder.feed(bytes.get(already_read..)?, true, 8).ok()?;
        batch
            .units
            .into_iter()
            .find(|unit| unit.source.end > offset)
            .filter(|unit| unit.source.start == offset)
    }

    pub(super) fn decode(
        &mut self,
        id: EncodingId,
        bytes: &[u8],
        offset: u64,
    ) -> Result<Vec<DecodedUnit>, DecodeError> {
        if !Self::needs_checkpoint(id) {
            return hiewbie_core::encoding::decode(id, bytes, offset);
        }
        if bytes.len() > LOOKBEHIND {
            return Err(DecodeError::InputLimit);
        }
        let mut decoder = self
            .checkpoints
            .get(&offset)
            .cloned()
            .ok_or(DecodeError::CheckpointRequired)?;
        let mut consumed = usize::try_from(decoder.offset().saturating_sub(offset))
            .map_err(|_| DecodeError::OffsetOverflow)?;
        if consumed > bytes.len() {
            return Err(DecodeError::InvalidCheckpoint);
        }
        let mut units = Vec::new();
        // A cloned probe may finalize a bounded preview, but stored checkpoints
        // are always the non-final state of the actual source stream.
        while consumed < bytes.len() {
            let batch = decoder.feed(&bytes[consumed..], false, 1)?;
            consumed += batch.consumed;
            if let Some(mut unit) = batch.units.into_iter().next() {
                let end = unit.source.end;
                self.insert(end, decoder.clone());
                if unit.source.end <= offset {
                    continue;
                }
                if unit.source.start < offset {
                    unit.source.start = offset;
                    unit.status = DecodeStatus::Malformed;
                }
                units.push(unit);
            } else if batch.consumed == 0 {
                break;
            }
        }
        let mut tail = decoder.clone();
        let batch = tail.feed(&[], true, 8)?;
        for mut unit in batch.units {
            if unit.source.end <= offset {
                continue;
            }
            if unit.source.start < offset {
                unit.source.start = offset;
                unit.status = DecodeStatus::Malformed;
            }
            units.push(unit);
        }
        Ok(units)
    }
}
