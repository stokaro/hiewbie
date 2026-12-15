//! Reversible NES CHR-ROM tile reads and reviewed pixel replacements.

use super::{AddressDomain, Cartridge};
use crate::{ByteSource, Document, DocumentRevision, Error, FileOffset, LiteralReplacement};

const TILE_BYTES: u64 = 16;
const TILES_PER_BANK: u64 = super::CHR_BANK_LEN / TILE_BYTES;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Tile {
    /// NES CHR bitplane rows: low plane in bytes 0..8, high plane in 8..16.
    pub planes: [u8; 16],
}

impl Tile {
    #[must_use]
    pub fn pixel(self, x: u8, y: u8) -> Option<u8> {
        if x >= 8 || y >= 8 {
            return None;
        }
        let bit = 7 - x;
        Some(
            ((self.planes[usize::from(y)] >> bit) & 1)
                | (((self.planes[8 + usize::from(y)] >> bit) & 1) << 1),
        )
    }

    /// Changes one color index. The other fourteen bytes and seven pixels in
    /// each affected bitplane row retain their exact original values.
    pub fn paint(&mut self, x: u8, y: u8, color: u8) -> Result<bool, Error> {
        if x >= 8 || y >= 8 || color >= 4 {
            return Err(Error::Unavailable(
                "CHR pixel coordinates or color index are out of range",
            ));
        }
        let row = usize::from(y);
        let mask = 1 << (7 - x);
        let before = self.planes;
        self.planes[row] = (self.planes[row] & !mask) | ((color & 1) << (7 - x));
        self.planes[8 + row] = (self.planes[8 + row] & !mask) | (((color >> 1) & 1) << (7 - x));
        Ok(before != self.planes)
    }

    pub fn read<S: ByteSource>(
        document: &mut Document<S>,
        cartridge: &Cartridge,
        bank: u64,
        tile: u64,
    ) -> Result<(FileOffset, Self), Error> {
        if tile >= TILES_PER_BANK || cartridge.generation != document.generation() {
            return Err(Error::Unavailable(
                "CHR tile selection is unavailable or stale",
            ));
        }
        let range = cartridge
            .bank_range(AddressDomain::ChrBank, bank)
            .ok_or(Error::Unavailable("CHR bank is incomplete or unavailable"))?;
        let offset = range
            .offset
            .get()
            .checked_add(tile * TILE_BYTES)
            .ok_or(Error::Unavailable("CHR tile offset overflow"))?;
        let mut planes = [0; 16];
        if document.read_at(FileOffset::new(offset), &mut planes)? != planes.len() {
            return Err(Error::Unavailable("CHR tile bytes are incomplete"));
        }
        Ok((FileOffset::new(offset), Self { planes }))
    }
}

#[derive(Clone, Debug)]
pub struct TileEdit {
    revision: DocumentRevision,
    pub offset: FileOffset,
    pub bank: u64,
    pub tile: u64,
    pub x: u8,
    pub y: u8,
    pub before: Tile,
    pub after: Tile,
}

impl TileEdit {
    pub fn preview<S: ByteSource>(
        document: &mut Document<S>,
        cartridge: &Cartridge,
        bank: u64,
        tile: u64,
        x: u8,
        y: u8,
        color: u8,
    ) -> Result<Self, Error> {
        let revision = document.revision()?;
        let (offset, before) = Tile::read(document, cartridge, bank, tile)?;
        let mut after = before;
        after.paint(x, y, color)?;
        Ok(Self {
            revision,
            offset,
            bank,
            tile,
            x,
            y,
            before,
            after,
        })
    }

    /// A preview is valid only for the exact document revision it inspected.
    pub fn checked_replacement<S: ByteSource>(
        &self,
        document: &mut Document<S>,
    ) -> Result<Option<LiteralReplacement>, Error> {
        if !self.revision.matches(document) {
            return Err(Error::Unavailable(
                "CHR edit review is stale; reopen the tile",
            ));
        }
        let mut current = [0; 16];
        if document.read_at(self.offset, &mut current)? != current.len()
            || current != self.before.planes
        {
            return Err(Error::Unavailable("CHR tile bytes changed since review"));
        }
        Ok((self.before != self.after).then(|| LiteralReplacement {
            offset: self.offset,
            removed: TILE_BYTES,
            bytes: self.after.planes.to_vec(),
        }))
    }
}
