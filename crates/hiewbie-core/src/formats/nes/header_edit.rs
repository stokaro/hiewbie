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
    pub(crate) context: super::BankContext,
    field: HeaderEditField,
    offset: FileOffset,
    before: u8,
    after: u8,
}

impl HeaderEdit {
    #[must_use]
    pub const fn field(&self) -> HeaderEditField {
        self.field
    }

    #[must_use]
    pub const fn offset(&self) -> FileOffset {
        self.offset
    }

    #[must_use]
    pub const fn before(&self) -> u8 {
        self.before
    }

    #[must_use]
    pub const fn after(&self) -> u8 {
        self.after
    }

    pub fn preview<S: ByteSource>(
        document: &mut Document<S>,
        cartridge: &Cartridge,
        field: HeaderEditField,
        value: u8,
    ) -> Result<Self, Error> {
        if !cartridge.is_current(document) {
            return Err(Error::Unavailable("NES header analysis is stale"));
        }
        if cartridge.profile == super::MapperProfile::Unqualified {
            return Err(Error::Unavailable(
                "Header edits require a qualified NES board layout",
            ));
        }
        let revision = document.revision()?;
        let (index, mask) = match field {
            HeaderEditField::Mirroring
                if value <= 1 && cartridge.mirroring != Mirroring::FourScreen =>
            {
                (6, 1)
            }
            HeaderEditField::Battery if value <= 1 => {
                if cartridge.version == Version::Nes2
                    && (value == 1)
                        != (cartridge.prg_nvram.is_some() || cartridge.chr_nvram.is_some())
                {
                    return Err(Error::Unavailable(
                        "Battery flag must match the declared NVRAM on this board",
                    ));
                }
                (6, 2)
            }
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
            context: cartridge.context,
            field,
            offset: FileOffset::new(index),
            before: current[0],
            after,
        })
    }

    pub(crate) fn checked_replacement<S: ByteSource>(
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
