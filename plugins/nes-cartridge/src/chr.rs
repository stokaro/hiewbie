//! CHR-ROM tiles: two bitplanes of eight bytes and one pixel's place in them.

use crate::Source;
use crate::cartridge::{Cartridge, Domain};

pub const TILE_BYTES: u64 = 16;
/// Tiles of one 8 KiB CHR bank.
pub const TILES: u64 = crate::cartridge::CHR_BANK_LEN / TILE_BYTES;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Tile {
    /// The low plane in bytes 0..8, the high plane in 8..16.
    pub planes: [u8; 16],
}

/// The bytes of one pixel.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct PixelSource {
    pub low: u64,
    pub high: u64,
    pub mask: u8,
}

impl Tile {
    pub fn pixel_source(offset: u64, x: u8, y: u8) -> Option<PixelSource> {
        if x >= 8 || y >= 8 {
            return None;
        }
        let low = offset.checked_add(u64::from(y))?;
        Some(PixelSource {
            low,
            high: low.checked_add(8)?,
            mask: 0x80 >> x,
        })
    }

    /// The color index of a pixel, `None` outside the tile.
    pub fn pixel(self, x: u8, y: u8) -> Option<u8> {
        if x >= 8 || y >= 8 {
            return None;
        }
        let bit = 7 - x;
        let row = usize::from(y);
        Some(((self.planes[row] >> bit) & 1) | (((self.planes[row + 8] >> bit) & 1) << 1))
    }

    /// The tile with one color index changed. The other fourteen bytes and
    /// seven pixels of each affected row keep their values.
    pub fn painted(self, x: u8, y: u8, color: u8) -> Option<Self> {
        if x >= 8 || y >= 8 || color >= 4 {
            return None;
        }
        let (row, bit) = (usize::from(y), 7 - x);
        let mut planes = self.planes;
        for (at, value) in [(row, color & 1), (row + 8, color >> 1)] {
            planes[at] = (planes[at] & !(1 << bit)) | (value << bit);
        }
        Some(Self { planes })
    }

    /// Read tile `index` of a complete physical bank, with its file offset.
    pub fn read(
        source: &mut dyn Source,
        cartridge: &Cartridge,
        bank: u64,
        index: u64,
    ) -> Result<(u64, Self), String> {
        if index >= TILES {
            return Err(format!("A CHR bank has tiles 0 to {}", TILES - 1));
        }
        let range = cartridge
            .bank_range(Domain::Chr, bank)
            .ok_or("CHR bank is incomplete or unavailable")?;
        let offset = range.offset + index * TILE_BYTES;
        let mut planes = [0; 16];
        source.read(offset, &mut planes)?;
        Ok((offset, Self { planes }))
    }
}

/// A new color index for one pixel, before the user reviews it.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct TileEdit {
    pub offset: u64,
    pub x: u8,
    pub y: u8,
    pub before: Tile,
    pub after: Tile,
}

impl TileEdit {
    pub fn new(offset: u64, before: Tile, x: u8, y: u8, color: u8) -> Result<Self, String> {
        let after = before
            .painted(x, y, color)
            .ok_or("CHR pixel coordinates or color index are out of range")?;
        Ok(Self {
            offset,
            x,
            y,
            before,
            after,
        })
    }

    /// The offset of the row in the low plane (`high` false) or the high one
    /// and its bytes before and after.
    pub fn row(&self, high: bool) -> (u64, u8, u8) {
        let at = usize::from(self.y) + if high { 8 } else { 0 };
        (
            self.offset + at as u64,
            self.before.planes[at],
            self.after.planes[at],
        )
    }

    /// The first byte that changes: the low plane, unless it stays.
    pub fn first_change(&self) -> u64 {
        let (low, before, after) = self.row(false);
        if before == after {
            self.row(true).0
        } else {
            low
        }
    }
}
