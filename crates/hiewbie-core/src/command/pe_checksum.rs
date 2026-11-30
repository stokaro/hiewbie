use std::sync::Arc;

use crate::document::DocumentRevision;
use crate::formats::{self, BinaryFormat, FileRange};
use crate::{ByteSource, Document, Error, FileOffset, MAX_READ_BYTES};

/// An incremental checksum of one logical PE document, including its overlay.
#[derive(Debug)]
pub struct PeChecksumRun {
    proposal: PeChecksumProposal,
    offset: u64,
    sum: u32,
}

/// A completed preview bound to the bytes that were scanned.
#[derive(Debug)]
pub struct PeChecksumProposal {
    revision: DocumentRevision,
    format: BinaryFormat,
    range: FileRange,
    length: u64,
    old: u32,
    new: u32,
    has_certificate: bool,
}

impl PeChecksumProposal {
    #[must_use]
    pub const fn format(&self) -> BinaryFormat {
        self.format
    }

    #[must_use]
    pub const fn range(&self) -> FileRange {
        self.range
    }

    #[must_use]
    pub const fn length(&self) -> u64 {
        self.length
    }

    #[must_use]
    pub const fn stored(&self) -> u32 {
        self.old
    }

    #[must_use]
    pub const fn proposed(&self) -> u32 {
        self.new
    }

    #[must_use]
    pub const fn has_certificate(&self) -> bool {
        self.has_certificate
    }
}

#[derive(Debug)]
pub enum PeChecksumProgress {
    Pending(PeChecksumRun),
    Ready(PeChecksumProposal),
}

impl PeChecksumRun {
    #[must_use]
    pub const fn position(&self) -> (u64, u64) {
        (self.offset, self.proposal.length)
    }

    pub(crate) fn start<S: ByteSource>(document: &mut Document<S>) -> Result<Self, Error> {
        let image = formats::inspect(document, None).map_err(|e| Error::Analysis(e.to_string()))?;
        let image = image
            .filter(|image| matches!(image.format, BinaryFormat::Pe32 | BinaryFormat::Pe64))
            .ok_or_else(|| {
                Error::Analysis("Checksum repair requires a valid PE32 or PE32+ image".into())
            })?;
        let field = image
            .fields
            .iter()
            .find(|field| field.name == "Optional.CheckSum" && field.range.len == 4)
            .ok_or_else(|| Error::Analysis("No complete PE checksum field is available".into()))?;
        Ok(Self {
            proposal: PeChecksumProposal {
                revision: document.revision()?,
                format: image.format,
                range: field.range,
                length: document.len(),
                old: field.value as u32,
                new: 0,
                has_certificate: matches!(
                    image.signature,
                    Some(formats::ImageSignature::Pe { .. })
                ),
            },
            offset: 0,
            sum: 0,
        })
    }

    pub(crate) fn step<S: ByteSource>(
        mut self,
        document: &mut Document<S>,
    ) -> Result<PeChecksumProgress, Error> {
        self.proposal.validate(document)?;
        let length = self.proposal.length;
        let count = (length - self.offset).min(MAX_READ_BYTES as u64) as usize;
        let mut bytes = [0; MAX_READ_BYTES];
        let input = &mut bytes[..count];
        let start = self.offset;
        let end = start + count as u64;
        if document.read_at(FileOffset::new(start), input)? != count {
            return Err(Error::Analysis("The PE checksum input ended early".into()));
        }
        let checksum = self.proposal.range.offset.get();
        let lo = start.max(checksum);
        let hi = end.min(checksum + 4);
        if lo < hi {
            input[(lo - start) as usize..(hi - start) as usize].fill(0);
        }
        // Each step starts on a word boundary. Only the final step may have an
        // odd byte, which is the low byte of a zero-padded word.
        let mut words = input.chunks_exact(2);
        let total = words.by_ref().fold(self.sum, |sum, pair| {
            sum + u32::from(u16::from_le_bytes([pair[0], pair[1]]))
        }) + words.remainder().first().copied().map_or(0, u32::from);
        let folded = (total & 0xffff) + (total >> 16);
        self.sum = (folded & 0xffff) + (folded >> 16);
        self.offset = end;
        if end == length {
            self.proposal.new = self.sum.wrapping_add(length as u32);
            Ok(PeChecksumProgress::Ready(self.proposal))
        } else {
            Ok(PeChecksumProgress::Pending(self))
        }
    }
}

impl PeChecksumProposal {
    fn validate<S: ByteSource>(&self, document: &Document<S>) -> Result<(), Error> {
        if self.revision.matches(document) {
            Ok(())
        } else {
            Err(Error::Analysis(
                "The PE checksum review is stale. Recalculate it for the current document.".into(),
            ))
        }
    }

    pub(crate) fn apply<S: ByteSource>(&self, document: &mut Document<S>) -> Result<bool, Error> {
        self.validate(document)?;
        let mut field = [0; 4];
        let count = document.read_at(self.range.offset, &mut field)?;
        if count != field.len() || field != self.old.to_le_bytes() {
            return Err(Error::Analysis(
                "The PE checksum field changed after review".into(),
            ));
        }
        if self.old == self.new {
            return Ok(false);
        }
        document.overwrite(self.range.offset, &self.new.to_le_bytes())?;
        Ok(true)
    }
}

impl<S: ByteSource> super::Editor<S> {
    /// Start an inspection that may also be used with a read-only document.
    pub fn begin_pe_checksum(&mut self) -> Result<PeChecksumRun, Error> {
        PeChecksumRun::start(&mut self.document)
    }

    /// Read at most one document chunk. Dropping the run cancels it.
    pub fn step_pe_checksum(&mut self, run: PeChecksumRun) -> Result<PeChecksumProgress, Error> {
        run.step(&mut self.document)
    }

    /// Stage the reviewed four-byte field as one undoable overwrite.
    pub fn apply_pe_checksum(&mut self, proposal: &PeChecksumProposal) -> Result<bool, Error> {
        if self.read_only {
            return Err(Error::ReadOnly);
        }
        let applied = proposal.apply(&mut self.document)?;
        if applied {
            self.interrupt_recording("A checksum repair has no portable command");
            if !self.is_editing() {
                self.edit_session = Some(Arc::new(()));
                self.insert_mode = false;
            }
        }
        Ok(applied)
    }
}

#[cfg(test)]
mod tests;
