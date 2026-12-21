//! A read-only recovery of the verified parts of one pending transaction.

use std::{io, ops::Range, sync::Arc};

use super::{ByteSource, Document, DocumentRevision, Error, FileOffset};

/// The only logical windows that may be omitted from this revision's save.
/// Normal reads, the pending transaction and both history stacks stay intact.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct SpillReview {
    revision: DocumentRevision,
    omitted: Arc<[u64]>,
    ranges: Arc<[Range<u64>]>,
}

impl<S: ByteSource> Document<S> {
    /// Recheck both copies where necessary. A transient I/O failure is an
    /// error, never a request to discard data. Only live windows count.
    pub fn review_spill(&self) -> Result<Option<SpillReview>, Error> {
        let damage = self.overlay.damage()?;
        if damage.is_empty() {
            return Ok(None);
        }
        let mut omitted = Vec::with_capacity(damage.len());
        let mut ranges = Vec::new();
        let mut newer = self.overlay.newer().peekable();
        for span in damage {
            // Account for every newer byte and explicit restore, including
            // values within the opaque gaps of a damaged sparse record.
            let mut start = span.start;
            while let Some(&offset) = newer.peek().filter(|&&at| at < span.end) {
                newer.next();
                if offset < start {
                    continue;
                }
                add_range(&mut ranges, start..offset);
                start = offset + 1;
            }
            add_range(&mut ranges, start..span.end);
            omitted.push(span.start);
        }
        if ranges.is_empty() {
            return Ok(None);
        }
        Ok(Some(SpillReview {
            revision: self.revision()?,
            omitted: omitted.into(),
            ranges: ranges.into(),
        }))
    }
}

fn add_range(ranges: &mut Vec<Range<u64>>, next: Range<u64>) {
    if !next.is_empty() {
        if let Some(last) = ranges.last_mut()
            && last.end == next.start
        {
            last.end = next.end;
        } else {
            ranges.push(next);
        }
    }
}

impl SpillReview {
    /// Half-open logical ranges that keep their underlying piece bytes.
    /// A sparse segment's interior may include already unchanged bytes.
    #[must_use]
    pub fn ranges(&self) -> &[Range<u64>] {
        &self.ranges
    }

    /// Reject a changed document, a repaired copy or additional damage.
    pub fn verify<S: ByteSource>(&self, document: &Document<S>) -> Result<(), Error> {
        self.check_revision(document)?;
        if document.review_spill()?.as_ref() != Some(self) {
            return Err(Error::Unavailable(
                "Pending edit damage changed. Review the ranges again.",
            ));
        }
        Ok(())
    }

    fn check_revision<S: ByteSource>(&self, document: &Document<S>) -> Result<(), Error> {
        if !self.revision.matches(document) {
            return Err(Error::Unavailable(
                "Pending edits changed. Review the ranges again.",
            ));
        }
        Ok(())
    }

    /// Read the reviewed output. The caller must verify the review before
    /// staging and before publication. No other failed window is omitted.
    pub fn read_at<S: ByteSource>(
        &self,
        document: &mut Document<S>,
        offset: FileOffset,
        out: &mut [u8],
    ) -> Result<usize, Error> {
        self.check_revision(document)?;
        let count = document.logical_read_len(offset, out)?;
        let out = &mut out[..count];
        Document::<S>::read_pieces(&document.layout, &mut document.source, offset, out)?;
        document
            .overlay
            .apply_visible(offset.get(), out, &self.omitted)?;
        Ok(count)
    }

    /// Read a reviewed copy through the adapter's verified alternate source,
    /// with the same baseline contract as [`Document::read_at_from`].
    pub fn read_at_from<S: ByteSource>(
        &self,
        document: &Document<S>,
        baseline: &mut impl ByteSource,
        offset: FileOffset,
        out: &mut [u8],
    ) -> Result<usize, Error> {
        self.check_revision(document)?;
        if baseline.len() != document.source_len {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "recovery baseline length changed",
            )
            .into());
        }
        let count = document.logical_read_len(offset, out)?;
        let out = &mut out[..count];
        Document::<S>::read_pieces(&document.layout, baseline, offset, out)?;
        document
            .overlay
            .apply_visible(offset.get(), out, &self.omitted)?;
        Ok(count)
    }
}
