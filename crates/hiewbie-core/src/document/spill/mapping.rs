//! A segment is a logical window into an immutable, independently checked
//! record. Ordered windows can share bytes after a block copy or overlap.

use super::{BTreeMap, BTreeSet, Decoded, Error, Range, Segment, Spill, Writer, integrity};

impl Segment {
    pub(super) fn visit(&self, decoded: &Decoded, range: Range<u64>, f: &mut impl FnMut(u64, u8)) {
        let start = range.start.max(self.first);
        let end = range.end.min(self.end);
        if start >= end {
            return;
        }
        let source = self.source + (start - self.first);
        decoded.for_each(&(source..source + (end - start)), &mut |at, byte| {
            f(start + (at - source), byte);
        });
    }

    /// Keep the first and last *present* byte. A gap between runs must not
    /// turn into an empty window that still counts as a pending edit.
    fn clip(&self, spill: &Spill, range: &Range<u64>, dest: u64) -> Result<Option<Self>, Error> {
        let mut start = self.first.max(range.start);
        let mut end = self.end.min(range.end);
        if start >= end {
            return Ok(None);
        }
        if start != self.first || end != self.end {
            let decoded = spill.decode(self)?;
            let from = self.source + (start - self.first);
            let to = self.source + (end - self.first);
            let low = decoded
                .runs
                .partition_point(|&(at, _, len)| at + u64::from(len) <= from);
            let high = decoded.runs.partition_point(|&(at, _, _)| at < to);
            if low >= high {
                return Ok(None);
            }
            let (last, _, len) = decoded.runs[high - 1];
            start += decoded.runs[low].0.saturating_sub(from);
            end -= to.saturating_sub(last + u64::from(len));
        }
        Ok(Some(Self {
            first: dest
                .checked_add(start - range.start)
                .ok_or_else(integrity)?,
            end: dest.checked_add(end - range.start).ok_or_else(integrity)?,
            source: self.source + (start - self.first),
            ..self.clone()
        }))
    }
}

/// A private candidate. The original memory map and index stay live until
/// the layout and history have also passed their checks.
pub(in crate::document) struct Mapping {
    basis: Option<Box<[Segment]>>,
    next: Vec<Segment>,
    writer: Writer,
}

pub(in crate::document) struct MappedIndex {
    pub(in crate::document) index: Box<[Segment]>,
    pub(in crate::document) basis: Option<Box<[Segment]>>,
}

impl Spill {
    pub(in crate::document) fn view(&self) -> &[Segment] {
        &self.segments
    }

    pub(in crate::document) fn verify_view(&self, view: &[Segment]) -> Result<(), Error> {
        for segment in view {
            self.decode(segment)?;
        }
        Ok(())
    }

    pub(in crate::document) fn mapping(
        &mut self,
        memory: &BTreeMap<u64, u8>,
        restored: &BTreeSet<u64>,
    ) -> Result<Mapping, Error> {
        self.verify_exchange(&[])?;
        let basis = if memory.is_empty() && restored.is_empty() {
            None
        } else {
            let merged = self.merge(memory, restored)?.into_boxed_slice();
            self.verify_view(&merged)?;
            Some(merged)
        };
        Ok(Mapping {
            basis,
            next: Vec::new(),
            writer: Writer::default(),
        })
    }

    pub(in crate::document) fn abandon(&mut self, start: u64) {
        self.clear_cache();
        // A short write can leave a tail even if the store's logical
        // length did not advance. No window addresses a failed append.
        let _ = self.store.truncate(start);
    }
}

impl Mapping {
    /// Append a span from the pre-edit view, possibly at a different offset.
    pub(in crate::document) fn copy(
        &mut self,
        spill: &mut Spill,
        range: Range<u64>,
        dest: u64,
    ) -> Result<(), Error> {
        if range.is_empty() {
            return Ok(());
        }
        let input = self.basis.as_deref().unwrap_or(&spill.segments);
        let first = input.partition_point(|segment| segment.end <= range.start);
        let last = input.partition_point(|segment| segment.first < range.end);
        for i in first..last {
            let input = self.basis.as_deref().unwrap_or(&spill.segments);
            let Some(view) = input[i].clip(spill, &range, dest)? else {
                continue;
            };
            self.writer.close(spill, &mut self.next)?;
            if let Some(previous) = self.next.last_mut() {
                if previous.end > view.first {
                    return Err(integrity());
                }
                if previous.at == view.at
                    && previous.end == view.first
                    && previous.source + (previous.end - previous.first) == view.source
                {
                    previous.end = view.end;
                    continue;
                }
            }
            spill.check_segments(self.next.len() + 1)?;
            self.next.push(view);
        }
        Ok(())
    }

    pub(in crate::document) fn write(
        &mut self,
        spill: &mut Spill,
        start: u64,
        bytes: &[Option<u8>],
    ) -> Result<(), Error> {
        for (i, &byte) in bytes.iter().enumerate() {
            if let Some(value) = byte {
                self.writer
                    .push(start + i as u64, value, spill, &mut self.next)?;
            }
        }
        Ok(())
    }

    pub(in crate::document) fn finish(mut self, spill: &mut Spill) -> Result<MappedIndex, Error> {
        self.writer.close(spill, &mut self.next)?;
        spill.verify_view(&self.next)?;
        Ok(MappedIndex {
            index: self.next.into_boxed_slice(),
            basis: self.basis,
        })
    }
}
