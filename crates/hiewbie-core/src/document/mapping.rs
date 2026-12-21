//! Atomic commands over the immutable spill records of a document.
//!
//! Build a candidate index in final logical order. The previous index stays
//! active until every read, append, layout and history check has succeeded.

use std::{ops::Range, sync::Arc};

use super::{
    ByteSource, Document, Edit, Error, Exchange, Layout, LiteralReplacement, MAX_HISTORY_BYTES,
    Origin, spill::Mapping,
};

#[derive(Debug)]
pub(super) struct Mapped {
    pub(super) before: Arc<Layout>,
    pub(super) after: Arc<Layout>,
    pub(super) exchange: Exchange,
    pub(super) literal_bytes: usize,
}

impl Mapped {
    pub(super) fn changes_layout(&self) -> bool {
        !Arc::ptr_eq(&self.before, &self.after)
    }

    pub(super) fn payload_bytes(&self) -> usize {
        let layout = if self.changes_layout() {
            self.after.retained_bytes()
        } else {
            0
        };
        self.exchange
            .payload_bytes()
            .saturating_add(layout)
            .saturating_add(self.literal_bytes)
    }
}

impl<S: ByteSource> Document<S> {
    /// A growing patch vector can reserve twice the number of live entries.
    /// Switch representations before that vector alone exhausts history.
    pub(super) fn map_splice(&self, removed: u64) -> bool {
        let capacity = MAX_HISTORY_BYTES / (2 * size_of::<(u64, u8)>());
        self.overlay.is_spilled()
            || (self.overlay.can_spill()
                && self.overlay.memory_len() > capacity
                && removed > capacity as u64)
    }

    pub(super) fn map_transfer(&self, len: u64) -> bool {
        let count = self.overlay.memory_len();
        let touched = len.min(count as u64) as usize;
        self.overlay.is_spilled()
            || (self.overlay.can_spill()
                && (count + touched > self.overlay.memory_limit()
                    || touched > MAX_HISTORY_BYTES / (6 * size_of::<(u64, u8)>())))
    }

    /// Literal batches that can cross a tier boundary use one exchange.
    /// In-memory batches never need to perform I/O to roll back staging.
    pub(super) fn map_batch(&self, order: &[&LiteralReplacement]) -> bool {
        if !self.overlay.can_spill() {
            return false;
        }
        let mut entries = self.overlay.memory_len();
        let mut removed = 0;
        for item in order {
            if item.removed == item.bytes.len() as u64 {
                entries = entries.saturating_add(item.bytes.len());
            } else {
                removed = removed.max(item.removed);
            }
        }
        let capacity = MAX_HISTORY_BYTES / (2 * size_of::<(u64, u8)>());
        self.overlay.is_spilled()
            || entries > self.overlay.memory_limit()
            || (entries > capacity && removed > capacity as u64)
    }

    pub(super) fn mapped(
        &mut self,
        build: impl FnOnce(&mut Self, &mut Mapping) -> Result<(Arc<Layout>, usize), Error>,
    ) -> Result<(), Error> {
        let start = self.overlay.spilled_bytes();
        let result = (|| {
            let mut mapping = self.overlay.mapping()?;
            let (after, literal_bytes) = build(self, &mut mapping)?;
            let view = mapping.finish(self.overlay.disk()?)?;
            let exchange = Exchange::mapped(&self.overlay, view.index, view.basis)?;
            self.commit_edit(Edit::Mapped(Box::new(Mapped {
                before: Arc::clone(&self.layout),
                after,
                exchange,
                literal_bytes,
            })))
        })();
        if result.is_err() {
            self.overlay.disk()?.abandon(start);
        }
        result
    }

    pub(super) fn splice_mapped(
        &mut self,
        at: u64,
        removed: u64,
        inserted: u64,
        after: Layout,
        literal_bytes: usize,
        patch: Option<(u64, u8)>,
    ) -> Result<(), Error> {
        self.mapped(|doc, mapping| {
            let spill = doc.overlay.disk()?;
            mapping.copy(spill, 0..at, 0)?;
            if let Some((position, value)) = patch {
                mapping.write(spill, position, &[Some(value)])?;
            }
            mapping.copy(spill, at + removed..doc.len, at + inserted)?;
            Ok((Arc::new(after), literal_bytes))
        })
    }

    /// Exclude the source from both surviving sides of a move. The placed
    /// span always comes from the original view, including overlapping moves.
    pub(super) fn transfer_mapped(
        &mut self,
        source: Range<u64>,
        replaced: Range<u64>,
        copying: bool,
        after: Arc<Layout>,
    ) -> Result<(), Error> {
        self.mapped(|doc, mapping| {
            let spill = doc.overlay.disk()?;
            let mut dest = 0u64;
            let mut append = |span: Range<u64>| -> Result<(), Error> {
                if !span.is_empty() {
                    let len = span.end - span.start;
                    mapping.copy(spill, span, dest)?;
                    dest += len;
                }
                Ok(())
            };
            for (i, span) in [0..replaced.start, replaced.end..doc.len]
                .into_iter()
                .enumerate()
            {
                if copying {
                    append(span.clone())?;
                } else {
                    append(span.start..span.end.min(source.start))?;
                    append(span.start.max(source.end)..span.end)?;
                }
                if i == 0 {
                    append(source.clone())?;
                }
            }
            debug_assert_eq!(dest, after.len());
            Ok((after, 0))
        })
    }

    pub(super) fn replace_mapped(
        &mut self,
        order: &[&LiteralReplacement],
        final_len: u64,
    ) -> Result<bool, Error> {
        let mut after = Arc::clone(&self.layout);
        let mut literal_bytes = 0usize;
        let mut changed = false;
        // The layout is edited from the right so every source offset still
        // belongs to the reviewed revision. A pure no-op never opens a store.
        for item in order.iter().rev() {
            if item.removed == item.bytes.len() as u64 {
                if !changed && self.stage_overwrite(item.offset, &item.bytes)?.changed {
                    changed = true;
                }
                continue;
            }
            changed = true;
            literal_bytes = literal_bytes.saturating_add(item.bytes.len());
            self.reserve_history(literal_bytes)?;
            let len = (after.len() - item.removed)
                .checked_add(item.bytes.len() as u64)
                .ok_or(Error::OutOfBounds {
                    offset: item.offset.get(),
                    length: item.bytes.len() as u64,
                    document_len: after.len(),
                })?;
            after = Arc::new(after.splice(
                item.offset.get(),
                item.removed,
                item.bytes.len() as u64,
                Origin::Literal {
                    bytes: Arc::from(item.bytes.as_slice()),
                    start: 0,
                    hex_append: false,
                },
            )?);
            debug_assert_eq!(after.len(), len);
        }
        if !changed {
            return Ok(false);
        }
        debug_assert_eq!(after.len(), final_len);
        self.mapped(|doc, mapping| {
            let mut from = 0;
            let mut to = 0;
            for item in order {
                let start = item.offset.get();
                mapping.copy(doc.overlay.disk()?, from..start, to)?;
                to += start - from;
                if item.removed == item.bytes.len() as u64 {
                    let staged = doc.stage_overwrite(item.offset, &item.bytes)?;
                    mapping.write(doc.overlay.disk()?, to, &staged.after)?;
                }
                from = start + item.removed;
                to += item.bytes.len() as u64;
            }
            mapping.copy(doc.overlay.disk()?, from..doc.len, to)?;
            Ok((after, literal_bytes))
        })?;
        Ok(true)
    }
}
