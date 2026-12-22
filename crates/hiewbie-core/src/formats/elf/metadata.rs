//! Shared byte access for ELF tables. Decoded offsets stay inside their section.

use std::collections::BTreeMap;
use std::io;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use super::Layout;
use super::sections::{SHF_COMPRESSED, Section, compression_descriptor};
use crate::formats::compressed::{DecodeSection, DecodedSection, LogicalLocation, LogicalOffset};
use crate::formats::{FileRange, FormatError};
use crate::{Error, FileOffset};

pub(crate) const MAX_METADATA_BYTES: u64 = 2 * 1024 * 1024;
pub(crate) const MAX_METADATA_SECTIONS: usize = 16;
pub(crate) const MAX_METADATA_STEPS: usize = 16_384;

#[derive(Clone, Debug)]
pub(crate) enum Contents {
    Stored { offset: u64, len: u64 },
    Logical(Arc<DecodedSection>),
}

impl Contents {
    pub(crate) fn len(&self) -> u64 {
        match self {
            Self::Stored { len, .. } => *len,
            Self::Logical(decoded) => decoded.len() as u64,
        }
    }

    pub(crate) fn read(
        &self,
        at: u64,
        bytes: &mut [u8],
        mut read: impl FnMut(u64, &mut [u8]) -> Result<(), FormatError>,
    ) -> Result<(), FormatError> {
        if at > self.len() || bytes.len() as u64 > self.len() - at {
            return Err(FormatError::Unsupported(
                "ELF metadata extent is out of range",
            ));
        }
        match self {
            Self::Stored { offset, .. } => read(offset + at, bytes),
            Self::Logical(decoded) => {
                let block = decoded.read(LogicalOffset::new(at), bytes.len()).ok_or(
                    FormatError::Unsupported("decoded ELF metadata extent is out of range"),
                )?;
                bytes.copy_from_slice(block);
                Ok(())
            }
        }
    }

    pub(crate) fn string(&self, at: u32, max: usize) -> Result<&[u8], FormatError> {
        match self.string_prefix(at, max)? {
            (name, false) => Ok(name),
            (_, true) => Err(FormatError::Unsupported("decoded ELF name is too long")),
        }
    }

    /// Up to `max` bytes of a string, and whether the string is longer.
    pub(crate) fn string_prefix(&self, at: u32, max: usize) -> Result<(&[u8], bool), FormatError> {
        let Self::Logical(decoded) = self else {
            return Err(FormatError::Unsupported(
                "string requires a decoded ELF view",
            ));
        };
        let bytes = decoded.bytes();
        if bytes.is_empty() && at == 0 {
            return Ok((bytes, false));
        }
        if bytes.first() != Some(&0) || bytes.last() != Some(&0) {
            return Err(FormatError::Unsupported(
                "decoded ELF string table must start and end with NUL",
            ));
        }
        let start = at as usize;
        let tail = bytes
            .get(start..start.saturating_add(max + 1).min(bytes.len()))
            .ok_or(FormatError::Unsupported(
                "decoded ELF string index is out of range",
            ))?;
        // The table ends with NUL, so a string without one here goes on.
        Ok(match tail.iter().position(|&byte| byte == 0) {
            Some(end) => (&tail[..end], false),
            None => (&tail[..max.min(tail.len())], true),
        })
    }

    pub(crate) fn record(
        &self,
        at: u64,
        len: u64,
        slice: FileRange,
    ) -> Result<(FileRange, Option<LogicalLocation>), FormatError> {
        if at > self.len() || len > self.len() - at {
            return Err(FormatError::Unsupported(
                "ELF metadata record is out of range",
            ));
        }
        match self {
            Self::Stored { offset, .. } => Ok((
                FileRange {
                    offset: FileOffset::new(slice.offset.get() + offset + at),
                    len,
                },
                None,
            )),
            Self::Logical(decoded) => Ok((
                decoded.source().compression_header,
                Some(LogicalLocation {
                    section: decoded.source().index,
                    offset: LogicalOffset::new(at),
                    len,
                }),
            )),
        }
    }
}

#[derive(Default)]
pub(crate) struct Metadata {
    decoded: BTreeMap<usize, Option<Arc<DecodedSection>>>,
    input: u64,
    output: u64,
    steps: usize,
}

impl Metadata {
    pub(crate) fn contents(
        &mut self,
        layout: &Layout,
        section: &Section,
        legacy: bool,
        slice: FileRange,
        canceled: Option<&AtomicBool>,
        mut read: impl FnMut(u64, &mut [u8]) -> Result<(), FormatError>,
    ) -> Result<Contents, FormatError> {
        check_canceled(canceled)?;
        if !legacy && section.flags & SHF_COMPRESSED == 0 {
            if section.offset > slice.len || section.size > slice.len - section.offset {
                return Err(FormatError::Unsupported(
                    "ELF metadata section lies outside its file",
                ));
            }
            return Ok(Contents::Stored {
                offset: section.offset,
                len: section.size,
            });
        }
        if let Some(retained) = self.decoded.get(&section.index) {
            return retained
                .clone()
                .map(Contents::Logical)
                .ok_or(FormatError::Unsupported(
                    "decoded ELF section was unavailable",
                ));
        }
        if self.decoded.len() >= MAX_METADATA_SECTIONS {
            return Err(FormatError::Limit {
                resource: "decoded ELF metadata sections",
                limit: MAX_METADATA_SECTIONS,
            });
        }
        self.decoded.insert(section.index, None);
        if layout.file_type != 1 && section.flags & 2 != 0 {
            return Err(FormatError::Unsupported(
                "allocated section compression requires ELF ET_REL",
            ));
        }
        let mut metadata_read = |at, bytes: &mut [u8]| {
            read(at, bytes).map_err(|error| localize_short_read(error, slice, at))
        };
        let source = compression_descriptor(layout, section, legacy, slice, &mut metadata_read)?;
        if source.payload.len > MAX_METADATA_BYTES - self.input
            || source.decoded_len > MAX_METADATA_BYTES - self.output
        {
            return Err(FormatError::Limit {
                resource: "cumulative ELF compressed metadata bytes per direction",
                limit: MAX_METADATA_BYTES as usize,
            });
        }
        self.input += source.payload.len;
        self.output += source.decoded_len;
        let mut job = DecodeSection::new(source, 0, slice)?;
        while self.steps < MAX_METADATA_STEPS {
            check_canceled(canceled)?;
            self.steps += 1;
            if let Some(decoded) = job.advance(&mut metadata_read)? {
                check_canceled(canceled)?;
                let decoded = Arc::new(decoded);
                self.decoded
                    .insert(section.index, Some(Arc::clone(&decoded)));
                return Ok(Contents::Logical(decoded));
            }
        }
        Err(FormatError::Limit {
            resource: "cumulative ELF metadata decode steps",
            limit: MAX_METADATA_STEPS,
        })
    }
}

fn localize_short_read(error: FormatError, slice: FileRange, at: u64) -> FormatError {
    match error {
        FormatError::Document(Error::Io(error)) if error.kind() == io::ErrorKind::UnexpectedEof => {
            let Some(offset) = slice.offset.get().checked_add(at) else {
                return FormatError::Document(Error::Io(error));
            };
            FormatError::Invalid {
                message: "compressed ELF metadata has a short read",
                offset: FileOffset::new(offset),
            }
        }
        error => error,
    }
}

fn check_canceled(canceled: Option<&AtomicBool>) -> Result<(), FormatError> {
    if canceled.is_some_and(|canceled| canceled.load(Ordering::Acquire)) {
        Err(FormatError::Document(Error::Canceled(
            "ELF metadata inspection",
        )))
    } else {
        Ok(())
    }
}
