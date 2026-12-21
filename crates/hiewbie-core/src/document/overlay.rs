//! The pending overwrites of a document: a bounded map in memory over an
//! optional disk tier (ADR 0017).

use std::{
    collections::{BTreeMap, BTreeSet},
    ops::Range,
};

mod history;
pub(super) use history::{Exchange, Slot, Tier};

use super::spill::{Mapping, Segment, Spill, SpillLimits, SpillStore};
use crate::{Error, MAX_PENDING_BYTES};

#[derive(Debug, Default)]
pub(super) struct Overlay {
    /// The newest pending values at logical offsets.
    memory: BTreeMap<u64, u8>,
    /// Offsets that show their baseline byte although the disk tier still
    /// holds an older value. Empty while nothing is on disk.
    restored: BTreeSet<u64>,
    spill: Option<Spill>,
}

impl Overlay {
    /// Entries kept in memory, the quantity that the memory bound limits.
    pub(super) fn memory_len(&self) -> usize {
        self.memory.len() + self.restored.len()
    }

    pub(super) fn memory_limit(&self) -> usize {
        self.spill
            .as_ref()
            .map_or(MAX_PENDING_BYTES, |spill| spill.limits().memory())
    }

    pub(super) fn is_empty(&self) -> bool {
        self.memory.is_empty() && !self.is_spilled()
    }

    /// Whether the disk tier holds pending bytes.
    pub(super) fn is_spilled(&self) -> bool {
        self.spill.as_ref().is_some_and(|spill| !spill.is_empty())
    }

    pub(super) const fn can_spill(&self) -> bool {
        self.spill.is_some()
    }

    pub(super) fn disk(&mut self) -> Result<&mut Spill, Error> {
        self.spill
            .as_mut()
            .ok_or(Error::Unavailable("No store for pending edits on disk"))
    }

    pub(super) fn mapping(&mut self) -> Result<Mapping, Error> {
        let Self {
            memory,
            restored,
            spill,
        } = self;
        spill
            .as_mut()
            .ok_or(Error::Unavailable("No store for pending edits on disk"))?
            .mapping(memory, restored)
    }

    pub(super) fn spill_segments(&self) -> usize {
        self.spill.as_ref().map_or(0, Spill::segment_count)
    }

    pub(super) fn spilled_bytes(&self) -> u64 {
        self.spill.as_ref().map_or(0, Spill::stored_bytes)
    }

    /// Replace the store. Only valid while nothing is on disk.
    pub(super) fn attach(&mut self, store: Box<dyn SpillStore>, limits: SpillLimits) {
        debug_assert!(!self.is_spilled());
        self.spill = Some(Spill::new(store, limits));
    }

    /// The pending value at `offset`, from memory or from disk.
    pub(super) fn get(&self, offset: u64) -> Result<Option<u8>, Error> {
        if let Some(&byte) = self.memory.get(&offset) {
            return Ok(Some(byte));
        }
        if self.restored.contains(&offset) {
            return Ok(None);
        }
        match &self.spill {
            Some(spill) => spill.get(offset),
            None => Ok(None),
        }
    }

    /// Whether `offset` has a pending value. A disk tier that cannot be read
    /// reports the byte as pending.
    pub(super) fn contains(&self, offset: u64) -> bool {
        self.get(offset).map_or(true, |value| value.is_some())
    }

    /// How many memory entries setting `value` at `offset` adds or removes.
    pub(super) fn memory_delta(&self, offset: u64, value: Option<u8>) -> isize {
        let before = self.memory.contains_key(&offset) || self.restored.contains(&offset);
        let after = value.is_some() || self.covered(offset);
        isize::from(after) - isize::from(before)
    }

    fn covered(&self, offset: u64) -> bool {
        self.spill
            .as_ref()
            .is_some_and(|spill| spill.covers(offset))
    }

    /// Set the pending value at `offset`; `None` shows the baseline byte.
    pub(super) fn set(&mut self, offset: u64, value: Option<u8>) {
        match value {
            Some(byte) => {
                self.memory.insert(offset, byte);
                self.restored.remove(&offset);
            }
            None => {
                self.memory.remove(&offset);
                if self.covered(offset) {
                    self.restored.insert(offset);
                } else {
                    self.restored.remove(&offset);
                }
            }
        }
    }

    /// Apply the pending values over baseline bytes read at `offset`.
    pub(super) fn apply_read(&self, offset: u64, out: &mut [u8]) -> Result<(), Error> {
        self.apply_visible(offset, out, &[])
    }

    pub(super) fn apply_visible(
        &self,
        offset: u64,
        out: &mut [u8],
        omitted: &[u64],
    ) -> Result<(), Error> {
        let end = offset + out.len() as u64;
        if let Some(spill) = self.spill.as_ref().filter(|spill| !spill.is_empty()) {
            let hidden = |range: Range<u64>| {
                let len = range.end - range.start;
                let count =
                    self.memory.range(range.clone()).count() + self.restored.range(range).count();
                count as u64 == len
            };
            spill.visit_visible(
                spill.view(),
                offset..end,
                omitted,
                hidden,
                |position, byte| {
                    if !self.restored.contains(&position) {
                        out[(position - offset) as usize] = byte;
                    }
                },
            )?;
        }
        for (&position, &byte) in self.memory.range(offset..end) {
            out[(position - offset) as usize] = byte;
        }
        Ok(())
    }

    pub(super) fn damage(&self) -> Result<Vec<Range<u64>>, Error> {
        self.spill
            .as_ref()
            .map_or_else(|| Ok(Vec::new()), Spill::damage)
    }

    pub(super) fn newer(&self) -> impl Iterator<Item = u64> + '_ {
        super::spill::Updates::new(&self.memory, &self.restored).map(|(offset, _)| offset)
    }

    pub(super) fn checkpoint(&self, out: &mut impl std::io::Write) -> Result<(), Error> {
        out.write_all(&(self.memory_len() as u32).to_le_bytes())?;
        for (offset, value) in super::spill::Updates::new(&self.memory, &self.restored) {
            out.write_all(&offset.to_le_bytes())?;
            out.write_all(&value.map_or([2, 0], |byte| [1, byte]))?;
        }
        if let Some(spill) = &self.spill {
            spill.checkpoint(out)?;
        } else {
            out.write_all(&0_u32.to_le_bytes())?;
        }
        Ok(())
    }

    /// Visit every pending value in `range` in ascending order.
    pub(super) fn for_each(
        &self,
        range: Range<u64>,
        mut f: impl FnMut(u64, u8),
    ) -> Result<(), Error> {
        let mut memory = self.memory.range(range.clone()).peekable();
        if let Some(spill) = self.spill.as_ref().filter(|spill| !spill.is_empty()) {
            spill.for_each(range, |position, byte| {
                while let Some(&(&newer, &value)) = memory.peek()
                    && newer <= position
                {
                    f(newer, value);
                    memory.next();
                    if newer == position {
                        return;
                    }
                }
                if !self.restored.contains(&position) {
                    f(position, byte);
                }
            })?;
        }
        for (&position, &byte) in memory {
            f(position, byte);
        }
        Ok(())
    }

    /// Whether any byte in `range` is pending. An unreadable disk tier
    /// reports pending bytes.
    pub(super) fn any_in(&self, range: Range<u64>) -> bool {
        if self.memory.range(range.clone()).next().is_some() {
            return true;
        }
        if !self.is_spilled() {
            return false;
        }
        let mut any = false;
        self.for_each(range, |_, _| any = true)
            .map_or(true, |()| any)
    }

    /// Only small in-memory splices move the map's entries directly.
    pub(super) fn memory(&self) -> &BTreeMap<u64, u8> {
        debug_assert!(!self.is_spilled());
        &self.memory
    }

    pub(super) fn memory_mut(&mut self) -> &mut BTreeMap<u64, u8> {
        debug_assert!(!self.is_spilled());
        &mut self.memory
    }

    /// Move the memory tier to disk.
    pub(super) fn spill(&mut self) -> Result<Box<[Segment]>, Error> {
        let Self {
            memory,
            restored,
            spill,
        } = self;
        let Some(spill) = spill else {
            return Err(Error::Unavailable("No store for pending edits on disk"));
        };
        let previous = spill.absorb(memory, restored)?;
        memory.clear();
        restored.clear();
        Ok(previous)
    }

    /// The first copy of each spilled segment and its length.
    #[cfg(test)]
    pub(super) fn spill_copies(&self) -> Vec<(u64, u32)> {
        self.spill.as_ref().map_or_else(Vec::new, Spill::copies)
    }

    /// Forget the decoded segment, so that the next read checks the store.
    #[cfg(test)]
    pub(super) fn clear_spill_cache(&self) {
        if let Some(spill) = &self.spill {
            spill.clear_cache();
        }
    }

    /// Drop every pending value, in memory and on disk.
    pub(super) fn clear(&mut self) {
        self.memory.clear();
        self.restored.clear();
        self.release_store();
    }

    pub(super) fn release_store(&mut self) {
        if let Some(spill) = &mut self.spill {
            spill.clear();
        }
    }
}
