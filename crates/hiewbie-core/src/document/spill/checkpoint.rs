//! Journal each active immutable record once. A copied, clipped or moved
//! window reuses that record when the following session rebuilds its index.

use super::{Error, HEADER_BYTES, SEGMENT_BYTES, Segment, Spill, integrity, parse};
use crate::document::pending::Input;
use std::{collections::BTreeMap, io::Write};

impl Spill {
    pub(in crate::document) fn checkpoint(&self, out: &mut impl Write) -> Result<(), Error> {
        let count = u32::try_from(self.segments.len()).map_err(|_| integrity())?;
        out.write_all(&count.to_le_bytes())?;
        let mut written = BTreeMap::<u64, u32>::new();
        for (i, segment) in self.segments.iter().enumerate() {
            out.write_all(&segment.first.to_le_bytes())?;
            out.write_all(&segment.end.to_le_bytes())?;
            out.write_all(&segment.source.to_le_bytes())?;
            if let Some(alias) = written.get(&segment.at) {
                out.write_all(&0_u32.to_le_bytes())?;
                out.write_all(&alias.to_le_bytes())?;
            } else {
                let (encoded, _) = self.read_record(segment)?;
                out.write_all(&segment.len.to_le_bytes())?;
                out.write_all(&encoded)?;
                written.insert(segment.at, i as u32);
            }
        }
        Ok(())
    }

    pub(in crate::document) fn read_checkpoint(
        &mut self,
        image: &mut Input,
        len: u64,
    ) -> Result<Box<[Segment]>, Error> {
        let count = image.count()?;
        self.check_segments(count)?;
        // An adapter may supply a larger limit than the native configuration.
        // Never reserve an untrusted count before seeing the records.
        let mut views = Vec::<Segment>::new();
        let mut previous = 0;
        for _ in 0..count {
            let first = image.number()?;
            let end = image.number()?;
            let source = image.number()?;
            if first < previous || first >= end || end > len {
                return Err(integrity());
            }
            previous = end;
            let size = image.count()?;
            if size == 0 {
                let record = views.get(image.count()?).ok_or_else(integrity)?;
                let view = Segment {
                    first,
                    end,
                    source,
                    ..record.clone()
                };
                // Validate this window separately. The normal read cache
                // assumes all windows of a given record have been checked.
                self.read_record(&view)?;
                views.push(view);
            } else {
                if !(HEADER_BYTES..=SEGMENT_BYTES).contains(&size) {
                    return Err(integrity());
                }
                let bytes = image.bytes(size)?;
                self.append(bytes, &mut views, first, end)?;
                let view = views.last_mut().ok_or_else(integrity)?;
                view.source = source;
                parse(bytes, view).ok_or_else(integrity)?;
            }
        }
        Ok(views.into_boxed_slice())
    }
}

impl Segment {
    pub(in crate::document) fn checkpoint_covers(views: &[Self], at: u64) -> bool {
        let index = views.partition_point(|view| view.end <= at);
        views.get(index).is_some_and(|view| view.first <= at)
    }
}
