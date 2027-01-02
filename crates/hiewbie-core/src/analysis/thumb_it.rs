use crate::formats::{AddressError, Endian, Executable, VirtualAddress};
use crate::instructions::{
    CodePlace, DecodeMode, DecodeStatus, ThumbItState, decode_thumb_with_it,
};
use crate::{ByteSource, Document, Error, FileOffset, ReferenceHit};

use super::{Analysis, InstructionWindow, MAX_CODE_ROWS};

// One 16-bit IT instruction and up to four 32-bit instructions in its block.
const LOOK_BEHIND: u64 = 18;
const RETAINED_BOUNDARIES: usize = 2 * MAX_CODE_ROWS;

/// Sorted offsets where Thumb decoding starts outside an IT block.
pub(crate) struct ItFreeStarts {
    starts: Vec<FileOffset>,
}

impl ItFreeStarts {
    pub(crate) fn contains(&self, offset: FileOffset) -> bool {
        self.starts.binary_search(&offset).is_ok()
    }

    fn latest(&self, offset: FileOffset) -> Option<FileOffset> {
        let end = self.starts.partition_point(|start| *start <= offset);
        end.checked_sub(1).map(|index| self.starts[index])
    }
}

impl Analysis {
    /// The IT state before the row at `offset`, if the bytes before it tell.
    pub(crate) fn thumb_it_before<S: ByteSource>(
        &self,
        document: &mut Document<S>,
        offset: FileOffset,
    ) -> Result<Option<ThumbItState>, Error> {
        self.thumb_it_at(
            document,
            offset,
            Executable::unique_file_to_va,
            self.context().endian,
            self.instruction_window(offset),
        )
    }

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
        let known = (mapping.mode == Some(DecodeMode::Thumb))
            .then_some(mapping.start)
            .into_iter()
            .chain(
                self.it_free_starts(document.len(), floor, offset)
                    .latest(offset),
            )
            .filter(|start| *start >= floor && *start <= offset)
            .max()
            .map(|start| (start, ThumbItState::default()));
        // The closer anchor wins; a known start closes any earlier block.
        let anchor = match (cached, known) {
            (Some(cached), Some(known)) if cached.0 > known.0 => Some(cached),
            (cached, known) => known.or(cached),
        };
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
        let place = CodePlace::new(address, self.code_origin(address));
        let mut at = 0;
        while at < len {
            let mut next_state = Some(state);
            let instruction = decode_thumb_with_it(
                &prefix[at..len],
                place.at(VirtualAddress::new(base + at as u64)),
                endian,
                self.arm_revision_for(DecodeMode::Thumb),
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

    /// Offsets in `from..=to` where no IT block can be open: the start of
    /// the file and of each region, which nothing precedes, and the entry
    /// point, which execution reaches by a branch. The ARM Architecture
    /// Reference Manual (DDI 0406C, IT) does not permit a branch into an IT
    /// block.
    pub(crate) fn it_free_starts(
        &self,
        len: u64,
        from: FileOffset,
        to: FileOffset,
    ) -> ItFreeStarts {
        let entry = self.entry_offset(len).ok();
        let regions = self
            .executable
            .iter()
            .flat_map(|image| &image.regions)
            .filter(|region| region.file.len != 0)
            .map(|region| region.file.offset);
        let mut starts: Vec<FileOffset> = [Some(FileOffset::new(0)), entry]
            .into_iter()
            .flatten()
            .chain(regions)
            .filter(|start| (from..=to).contains(start))
            .collect();
        starts.sort_unstable();
        starts.dedup();
        ItFreeStarts { starts }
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
            self.thumb_function = Some(offset);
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
