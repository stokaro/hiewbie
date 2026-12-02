//! Read-only windows across LE/LX pages, with backing per span.

use super::{BinaryFormat, Executable, FileRange, FormatError, LogicalLocation, PageBacking};
use crate::formats::compressed::{
    CompressedSection, DecodeSection, LogicalOffset, MAX_COMPRESSED_SECTION_OUTPUT,
};
use crate::{ByteSource, Document, FileOffset, MAX_READ_BYTES};

pub(super) const MAX_RANGE_BYTES: u64 = MAX_COMPRESSED_SECTION_OUTPUT as u64;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct LinearRangeRef {
    generation: u64,
    slice: FileRange,
    location: LogicalLocation,
}

impl LinearRangeRef {
    pub(in crate::formats) fn from_location(
        image: &Executable,
        location: LogicalLocation,
    ) -> Option<Self> {
        let map = &image.linear_pages;
        if !matches!(image.format, BinaryFormat::Le | BinaryFormat::Lx)
            || location.offset.get() >= map.size
            || location.offset.get().checked_add(location.len)? <= map.size
        {
            return None;
        }
        let first = location.section.checked_sub(1)?;
        let mapped = map.pages.get(first)?.as_ref()?;
        let object = image.linear_objects.get(mapped.object)?;
        let delta =
            (first as u64).checked_sub(object.first_page)? * map.size + location.offset.get();
        (super::logical_target(image, object, delta, location.len)? == location).then_some(Self {
            generation: image.generation,
            slice: image.slice,
            location,
        })
    }

    fn is_current(self, generation: u64, image: &Executable) -> bool {
        generation != u64::MAX
            && self.generation == generation
            && self.slice == image.slice
            && image.generation == generation
            && matches!(image.format, BinaryFormat::Le | BinaryFormat::Lx)
    }
}

/// Provenance of one consecutive fragment in the logical window.
#[derive(Clone, Copy, Debug)]
pub enum LinearRangeBacking {
    Stored(FileRange),
    Packed(CompressedSection),
    ZeroFill,
}

#[derive(Clone, Copy, Debug)]
pub enum LinearRangeOrigin {
    Page {
        number: usize,
        offset: u64,
        record: FileRange,
    },
    ZeroTail {
        offset: u64,
        object: FileRange,
    },
}

#[derive(Clone, Copy, Debug)]
pub struct LinearRangePart {
    pub offset: usize,
    pub len: usize,
    pub origin: LinearRangeOrigin,
    pub backing: LinearRangeBacking,
}

#[derive(Debug)]
pub struct DecodedLinearRange {
    reference: LinearRangeRef,
    parts: Vec<LinearRangePart>,
    bytes: Vec<u8>,
}

impl DecodedLinearRange {
    pub const fn location(&self) -> LogicalLocation {
        self.reference.location
    }

    pub fn parts(&self) -> &[LinearRangePart] {
        &self.parts
    }

    pub const fn len(&self) -> usize {
        self.bytes.len()
    }

    pub const fn is_empty(&self) -> bool {
        self.bytes.is_empty()
    }

    pub fn read(&self, offset: usize, len: usize) -> Option<&[u8]> {
        self.bytes.get(offset..offset.checked_add(len)?)
    }

    pub fn is_current(&self, generation: u64, image: &Executable) -> bool {
        self.reference.is_current(generation, image)
    }
}

/// A bounded job. Each step reads a chunk, advances one packed page, or fills
/// one zero fragment. Dropping the job discards all partial output.
#[derive(Debug)]
pub struct DecodeLinearRange {
    reference: LinearRangeRef,
    parts: Vec<LinearRangePart>,
    bytes: Vec<u8>,
    packed: Option<DecodeSection>,
    next: usize,
    finished: bool,
}

impl DecodeLinearRange {
    pub fn start(image: &Executable, reference: LinearRangeRef) -> Result<Self, FormatError> {
        let location = reference.location;
        if !reference.is_current(image.generation, image)
            || LinearRangeRef::from_location(image, location) != Some(reference)
        {
            return Err(FormatError::Unsupported(
                "stale or unavailable logical page range",
            ));
        }
        let map = &image.linear_pages;
        let first = map.pages[location.section - 1].ok_or(FormatError::Unsupported(
            "logical page range has no starting page",
        ))?;
        let object = &image.linear_objects[first.object];
        let last = (object.first_page + object.pages) as usize;
        let mut parts = Vec::new();
        let mut offset = 0;
        let mut page_offset = location.offset.get();
        let mut number = location.section;
        while offset < location.len {
            if number > last {
                parts.push(LinearRangePart {
                    offset: offset as usize,
                    len: (location.len - offset) as usize,
                    origin: LinearRangeOrigin::ZeroTail {
                        offset: object.pages * map.size,
                        object: object.header,
                    },
                    backing: LinearRangeBacking::ZeroFill,
                });
                break;
            }
            let mapped = map.pages[number - 1].ok_or(FormatError::Unsupported(
                "logical page range has an unavailable page",
            ))?;
            let len = (location.len - offset).min(map.size - page_offset);
            let origin = |offset| LinearRangeOrigin::Page {
                number,
                offset,
                record: mapped.record,
            };
            let part = LinearRangePart {
                offset: offset as usize,
                len: len as usize,
                origin: origin(page_offset),
                backing: LinearRangeBacking::ZeroFill,
            };
            match mapped.backing {
                PageBacking::Packed(section) => parts.push(LinearRangePart {
                    backing: LinearRangeBacking::Packed(section),
                    ..part
                }),
                PageBacking::Stored(raw) => {
                    let backed = raw
                        .map_or(0, |span| span.len.saturating_sub(page_offset))
                        .min(len);
                    if let Some(span) = raw.filter(|_| backed != 0) {
                        parts.push(LinearRangePart {
                            len: backed as usize,
                            backing: LinearRangeBacking::Stored(FileRange {
                                offset: FileOffset::new(span.offset.get() + page_offset),
                                len: backed,
                            }),
                            ..part
                        });
                    }
                    if backed < len {
                        parts.push(LinearRangePart {
                            origin: origin(page_offset + backed),
                            offset: (offset + backed) as usize,
                            len: (len - backed) as usize,
                            ..part
                        });
                    }
                }
            }
            offset += len;
            number += 1;
            page_offset = 0;
        }
        Ok(Self {
            reference,
            parts,
            bytes: Vec::new(),
            packed: None,
            next: 0,
            finished: false,
        })
    }

    pub fn progress(&self) -> (usize, u64) {
        (self.bytes.len(), self.reference.location.len)
    }

    pub fn is_current(&self, generation: u64, image: &Executable) -> bool {
        self.reference.is_current(generation, image)
    }

    pub fn step(
        &mut self,
        document: &mut Document<impl ByteSource>,
    ) -> Result<Option<DecodedLinearRange>, FormatError> {
        if self.finished || document.generation() != self.reference.generation {
            return Err(FormatError::Unsupported(
                "finished or stale logical page range",
            ));
        }
        let result = self.advance(document);
        self.finished = !matches!(result, Ok(None));
        result
    }

    fn advance(
        &mut self,
        document: &mut Document<impl ByteSource>,
    ) -> Result<Option<DecodedLinearRange>, FormatError> {
        let Some(part) = self.parts.get(self.next).copied() else {
            return Ok(Some(DecodedLinearRange {
                reference: self.reference,
                parts: std::mem::take(&mut self.parts),
                bytes: std::mem::take(&mut self.bytes),
            }));
        };
        let written = self.bytes.len() - part.offset;
        let len = part.len - written;
        match part.backing {
            LinearRangeBacking::Stored(span) => {
                let at = FileOffset::new(span.offset.get() + written as u64);
                let len = len.min(MAX_READ_BYTES);
                let start = self.bytes.len();
                self.bytes.resize(start + len, 0);
                if document.read_at(at, &mut self.bytes[start..])? != len {
                    return Err(FormatError::Invalid {
                        message: "short stored page read",
                        offset: at,
                    });
                }
            }
            LinearRangeBacking::ZeroFill => self
                .bytes
                .resize(self.bytes.len() + len.min(MAX_READ_BYTES), 0),
            LinearRangeBacking::Packed(section) => {
                let LinearRangeOrigin::Page { offset, record, .. } = part.origin else {
                    return Err(FormatError::Unsupported("packed bytes have no page record"));
                };
                if self.packed.is_none() {
                    self.packed = Some(DecodeSection::new(
                        section,
                        self.reference.generation,
                        self.reference.slice,
                    )?);
                }
                if let Some(job) = &mut self.packed
                    && let Some(view) = job.step(document)?
                {
                    let bytes =
                        view.read(LogicalOffset::new(offset), len)
                            .ok_or(FormatError::Invalid {
                                message: "logical range exceeds its decoded page",
                                offset: record.offset,
                            })?;
                    self.bytes.extend_from_slice(bytes);
                    self.packed = None;
                }
            }
        }
        if self.bytes.len() == part.offset + part.len {
            self.next += 1;
        }
        Ok(None)
    }
}
