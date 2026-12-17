use crate::formats::{AddressError, Endian, EntryMode, Executable, Machine, VirtualAddress};
use crate::instructions::{DecodeMode, DecodeStatus, ThumbItState, decode_thumb_with_it};
use crate::{ByteSource, Document, Error, FileOffset, ReferenceHit};

use super::{Analysis, InstructionWindow, MAX_CODE_ROWS};

// One 16-bit IT instruction and up to four 32-bit instructions in its block.
const LOOK_BEHIND: u64 = 18;
const RETAINED_BOUNDARIES: usize = 2 * MAX_CODE_ROWS;

impl Analysis {
    pub(crate) fn thumb_it_at<S: ByteSource>(
        &self,
        document: &mut Document<S>,
        offset: FileOffset,
        map: fn(&Executable, FileOffset) -> Result<VirtualAddress, AddressError>,
        endian: Endian,
        mapping: InstructionWindow,
    ) -> Result<Option<ThumbItState>, Error> {
        let (address, mapped) = self.address_at_with(offset, map)?;
        if !mapping.thumb_aligned(offset, address, mapped) {
            return Ok(None);
        }
        let floor = FileOffset::new(offset.get().saturating_sub(LOOK_BEHIND)).max(mapping.start);
        let cached = self
            .thumb_boundaries
            .range(floor..=offset)
            .next_back()
            .filter(|&(&start, &(at, _))| {
                at.get().checked_add(offset.get() - start.get()) == Some(address.get())
            })
            .map(|(&start, &(_, state))| (start, state));
        let anchor = cached.or_else(|| {
            (mapping.mode == Some(DecodeMode::Thumb))
                .then_some(mapping.start)
                .or_else(|| self.thumb_entry(document.len()))
                .filter(|start| *start >= floor && *start <= offset)
                .map(|start| (start, ThumbItState::default()))
        });
        let Some((start, mut state)) = anchor else {
            return Ok(None);
        };
        let len = (offset.get() - start.get()) as usize;
        if len == 0 {
            return Ok(Some(state));
        }
        let Some(base) = address.get().checked_sub(len as u64) else {
            return Ok(None);
        };
        for i in 0..len as u64 {
            let physical = FileOffset::new(start.get() + i);
            if self.address_at_with(physical, map)? != (VirtualAddress::new(base + i), mapped) {
                return Ok(None);
            }
        }
        let mut prefix = [0; LOOK_BEHIND as usize];
        if !matches!(document.read_at(start, &mut prefix[..len]), Ok(count) if count == len) {
            return Ok(None);
        }
        let mut at = 0;
        while at < len {
            let mut next_state = Some(state);
            let instruction = decode_thumb_with_it(
                &prefix[at..len],
                VirtualAddress::new(base + at as u64),
                endian,
                self.interpretation.arm_revision,
                None,
                &mut next_state,
            );
            let Some(next) = next_state else {
                return Ok(None);
            };
            if instruction.status != DecodeStatus::Decoded || instruction.length == 0 {
                return Ok(None);
            }
            at += instruction.length;
            state = next;
        }
        Ok(Some(state))
    }

    fn thumb_entry(&self, len: u64) -> Option<FileOffset> {
        let Some(image) = &self.executable else {
            return Some(FileOffset::new(0));
        };
        let thumb_entry = image.machine == Machine::Thumb
            || (image.machine == Machine::Arm
                && match image.entry_mode {
                    Some(mode) => mode == EntryMode::Thumb,
                    None => image.entry.is_some_and(|entry| entry.get() & 1 != 0),
                });
        thumb_entry.then(|| self.entry_offset(len).ok()).flatten()
    }

    pub(crate) fn anchor_thumb_symbol(&mut self, offset: FileOffset) {
        let mapping = self.instruction_window(offset);
        if self.context().mode == Some(DecodeMode::Thumb)
            && mapping.data.is_none()
            && mapping.mode.is_none_or(|mode| mode == DecodeMode::Thumb)
            && let Ok((address, mapped)) = self.address_at(offset)
            && mapping.thumb_aligned(offset, address, mapped)
        {
            self.remember_thumb_it(offset, address, ThumbItState::default());
        }
    }

    pub(crate) fn anchor_thumb_reference(&mut self, hit: ReferenceHit) {
        if let Some((address, state)) = hit.thumb_it {
            self.remember_thumb_it(hit.source.offset, address, state);
        }
    }

    pub(crate) fn remember_thumb_it(
        &mut self,
        offset: FileOffset,
        address: VirtualAddress,
        state: ThumbItState,
    ) {
        self.thumb_boundaries.insert(offset, (address, state));
        if self.thumb_boundaries.len() > RETAINED_BOUNDARIES
            && let (Some((&first, _)), Some((&last, _))) = (
                self.thumb_boundaries.first_key_value(),
                self.thumb_boundaries.last_key_value(),
            )
        {
            if offset.get() - first.get() > last.get() - offset.get() {
                self.thumb_boundaries.pop_first();
            } else {
                self.thumb_boundaries.pop_last();
            }
        }
    }
}
