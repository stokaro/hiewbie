//! Reviewed single-field header changes that preserve section geometry.

use super::{Cartridge, Mirroring, Version};
use crate::{ByteSource, Document, DocumentRevision, Error, FileOffset, LiteralReplacement};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum HeaderEditField {
    Mirroring,
    Battery,
    Timing,
}

#[derive(Clone, Debug)]
pub struct HeaderEdit {
    revision: DocumentRevision,
    pub field: HeaderEditField,
    pub offset: FileOffset,
    pub before: u8,
    pub after: u8,
}

impl HeaderEdit {
    pub fn preview<S: ByteSource>(
        document: &mut Document<S>,
        cartridge: &Cartridge,
        field: HeaderEditField,
        value: u8,
    ) -> Result<Self, Error> {
        if cartridge.generation != document.generation() {
            return Err(Error::Unavailable("NES header analysis is stale"));
        }
        let revision = document.revision()?;
        let (index, mask) = match field {
            HeaderEditField::Mirroring
                if value <= 1 && cartridge.mirroring != Mirroring::FourScreen =>
            {
                (6, 1)
            }
            HeaderEditField::Battery if value <= 1 => (6, 2),
            HeaderEditField::Timing if value <= 3 && cartridge.version == Version::Nes2 => (12, 3),
            _ => {
                return Err(Error::Unavailable(
                    "NES header field or value cannot be edited safely",
                ));
            }
        };
        let mut current = [0];
        if document.read_at(FileOffset::new(index), &mut current)? != 1
            || current[0] != cartridge.header[index as usize]
        {
            return Err(Error::Unavailable("NES header byte changed since analysis"));
        }
        let after = (current[0] & !mask)
            | ((value
                << if field == HeaderEditField::Battery {
                    1
                } else {
                    0
                })
                & mask);
        Ok(Self {
            revision,
            field,
            offset: FileOffset::new(index),
            before: current[0],
            after,
        })
    }

    pub fn checked_replacement<S: ByteSource>(
        &self,
        document: &mut Document<S>,
    ) -> Result<Option<LiteralReplacement>, Error> {
        if !self.revision.matches(document) {
            return Err(Error::Unavailable("NES header edit review is stale"));
        }
        let mut current = [0];
        if document.read_at(self.offset, &mut current)? != 1 || current[0] != self.before {
            return Err(Error::Unavailable("NES header byte changed since review"));
        }
        Ok((self.before != self.after).then(|| LiteralReplacement {
            offset: self.offset,
            removed: 1,
            bytes: vec![self.after],
        }))
    }
}
