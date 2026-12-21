//! Reversible ownership of pending overwrites. An inactive disk index refers
//! to immutable store records. No history step writes to the store.

use std::{
    collections::{BTreeMap, BTreeSet},
    mem,
    ops::Range,
};

use super::{Overlay, Segment};
use crate::{Error, MAX_HISTORY_BYTES, document::spill::Updates};

/// The previous memory slot. Inheriting from the underlying tier and
/// explicitly hiding a spilled byte have different effects on Undo.
#[derive(Clone, Copy, Debug)]
pub(in crate::document) enum Slot {
    Inherit,
    Restored,
    Byte(u8),
}

impl Overlay {
    pub(in crate::document) fn slot(&self, offset: u64) -> Slot {
        if let Some(&byte) = self.memory.get(&offset) {
            Slot::Byte(byte)
        } else if self.restored.contains(&offset) {
            Slot::Restored
        } else {
            Slot::Inherit
        }
    }

    pub(in crate::document) fn restore_slot(&mut self, offset: u64, slot: Slot) {
        match slot {
            Slot::Inherit => {
                self.memory.remove(&offset);
                self.restored.remove(&offset);
            }
            Slot::Restored => self.set(offset, None),
            Slot::Byte(byte) => self.set(offset, Some(byte)),
        }
    }

    pub(in crate::document) fn verify_range(&self, range: Range<u64>) -> Result<(), Error> {
        if let Some(spill) = &self.spill {
            spill.clear_cache();
            spill.for_each(range, |_, _| {})?;
        }
        Ok(())
    }
}

/// A step within an existing transaction. Immediately after the move the
/// merged index contains every byte of the former memory tier. Remember where
/// those entries were, so Undo can reconstruct them without saving copies.
#[derive(Debug)]
struct Step {
    ranges: Box<[Range<u64>]>,
    /// When a structural change shifts offsets, reconstruct the previous
    /// memory entries from their unshifted, immutable view.
    basis: Option<Box<[Segment]>>,
    offset: u64,
    after: Vec<Option<u8>>,
    charge: usize,
}

#[derive(Debug, Default)]
pub(in crate::document) struct Tier {
    memory: BTreeMap<u64, u8>,
    restored: BTreeSet<u64>,
}

impl Tier {
    pub(in crate::document) fn len(&self) -> usize {
        self.memory.len() + self.restored.len()
    }

    pub(in crate::document) fn set(&mut self, at: u64, slot: Slot) {
        match slot {
            Slot::Byte(value) => {
                self.memory.insert(at, value);
                self.restored.remove(&at);
            }
            Slot::Restored => {
                self.memory.remove(&at);
                self.restored.insert(at);
            }
            Slot::Inherit => {
                self.memory.remove(&at);
                self.restored.remove(&at);
            }
        }
    }

    pub(in crate::document) fn restored(&self) -> impl Iterator<Item = u64> + '_ {
        self.restored.iter().copied()
    }
}

/// A run from a clean baseline lends its single map and index to Redo
/// while undone. For an individual move only the inactive index persists.
#[derive(Debug, Default)]
pub(in crate::document) struct Exchange {
    index: Box<[Segment]>,
    tier: Tier,
    step: Option<Step>,
    open: bool,
}

impl Exchange {
    /// Like a bulk run from a clean document, recovery lends its only map
    /// and index to Redo when undone. It is already one complete command.
    pub(in crate::document) fn recovered(index: Box<[Segment]>, tier: Tier) -> Self {
        Self {
            index,
            tier,
            ..Self::default()
        }
    }

    pub(in crate::document) fn run() -> Self {
        Self {
            open: true,
            ..Self::default()
        }
    }

    pub(in crate::document) const fn is_open(&self) -> bool {
        self.open
    }

    pub(in crate::document) const fn finish(&mut self) {
        self.open = false;
    }

    pub(in crate::document) fn step(
        overlay: &Overlay,
        offset: u64,
        after: Vec<Option<u8>>,
    ) -> Result<Self, Error> {
        let mut charge = overlay
            .spill_segments()
            .saturating_mul(size_of::<Segment>())
            .saturating_add(size_of_val(after.as_slice()));
        let mut ranges: Vec<Range<u64>> = Vec::new();
        for (position, _) in Updates::new(&overlay.memory, &overlay.restored) {
            if let Some(last) = ranges.last_mut()
                && last.end == position
            {
                last.end += 1;
                continue;
            }
            charge = charge.saturating_add(size_of::<Range<u64>>());
            if charge > MAX_HISTORY_BYTES {
                return Err(Error::LimitExceeded {
                    resource: "undo/redo payload bytes",
                    limit: MAX_HISTORY_BYTES,
                });
            }
            ranges.push(position..position + 1);
        }
        Ok(Self {
            step: Some(Step {
                ranges: ranges.into_boxed_slice(),
                basis: None,
                offset,
                after,
                charge,
            }),
            ..Self::default()
        })
    }

    pub(in crate::document) fn payload_bytes(&self) -> usize {
        self.step.as_ref().map_or(0, |step| step.charge)
    }

    pub(in crate::document) fn mapped(
        overlay: &Overlay,
        index: Box<[Segment]>,
        basis: Option<Box<[Segment]>>,
    ) -> Result<Self, Error> {
        let mut exchange = Self::step(overlay, 0, Vec::new())?;
        if let Some(step) = &mut exchange.step {
            step.charge = step
                .charge
                .saturating_add(basis.as_deref().map_or(0, size_of_val));
            step.basis = basis;
        }
        exchange.index = index;
        Ok(exchange)
    }

    pub(in crate::document) fn needs_store(&self) -> bool {
        !self.index.is_empty() || self.step.is_some()
    }

    /// The caller reserves the history budget before this first move.
    pub(in crate::document) fn move_to_disk(&mut self, overlay: &mut Overlay) -> Result<(), Error> {
        self.index = overlay.spill()?;
        self.apply_after(overlay);
        Ok(())
    }

    fn apply_after(&self, overlay: &mut Overlay) {
        if let Some(step) = &self.step {
            for (index, &value) in step.after.iter().enumerate() {
                overlay.set(step.offset + index as u64, value);
            }
        }
    }

    /// All fallible work precedes the exchange, including reconstruction
    /// into a temporary map. A failed read leaves both stacks intact.
    pub(in crate::document) fn prepare(
        &mut self,
        overlay: &Overlay,
        forward: bool,
    ) -> Result<(), Error> {
        if let Some(spill) = &overlay.spill {
            spill.verify_exchange(&self.index)?;
            if let Some(basis) = self.step.as_ref().and_then(|step| step.basis.as_deref()) {
                spill.verify_view(basis)?;
            }
            if !forward && let Some(step) = &self.step {
                let mut tier = Tier::default();
                for range in &step.ranges {
                    let mut next = range.start;
                    spill.visit(
                        step.basis.as_deref().unwrap_or_else(|| spill.view()),
                        range.clone(),
                        |offset, byte| {
                            tier.restored.extend(next..offset);
                            tier.memory.insert(offset, byte);
                            next = offset + 1;
                        },
                    )?;
                    tier.restored.extend(next..range.end);
                }
                self.tier = tier;
            }
        }
        Ok(())
    }

    pub(in crate::document) fn apply(&mut self, overlay: &mut Overlay, forward: bool) {
        self.finish();
        if let Some(spill) = &mut overlay.spill {
            spill.exchange(&mut self.index);
        }
        mem::swap(&mut self.tier.memory, &mut overlay.memory);
        mem::swap(&mut self.tier.restored, &mut overlay.restored);
        if self.step.is_some() {
            self.tier = Tier::default();
            if forward {
                self.apply_after(overlay);
            }
        }
    }
}
