//! Pixel views that extensions contribute (ADR 0015, pixels point 1).
//!
//! A plugin that declares `contributes=pixels@1` and a `view=` line of the
//! kind `pixels` draws a grid of palette indices, such as the tiles of a
//! cartridge. The host draws the cells, moves a cell cursor, goes to the bytes
//! behind a cell and passes a printable key with the cell to the plugin. With
//! `capability=edit` the reply to a key may propose bytes, which go through
//! the review of every extension edit.
//!
//! This module holds what both frontends and the plugin runtime share: the
//! checked grid, the cell cursor and the choice of the views. Nothing here
//! runs guest code.

use std::fmt;
use std::str::FromStr;

use crate::FileOffset;
use crate::extensions::Signature;
use crate::instructions::ContributedName;

/// The most cells of a row, and the most rows.
pub const MAX_GRID_CELLS: u16 = 256;
/// The most palette entries: one hexadecimal digit names a cell's color.
pub const MAX_PALETTE: usize = 16;
/// The most rectangles of cells with bytes behind them.
pub const MAX_CELL_RANGES: usize = 4096;

/// A pixel view of a loaded plugin, named `<plugin>.<view>`.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ContributedPixelView {
    pub name: ContributedName,
    /// The name of the `view=` line, for messages.
    pub title: String,
    /// The plugin's `format=` signatures, for the automatic choice.
    pub signatures: Vec<Signature>,
}

/// Which extensions' pixel views open.
#[derive(Clone, Copy, Debug, Default, Eq, Hash, PartialEq)]
pub enum PixelChoice {
    /// A view opens for a file that no built-in format claims and whose
    /// bytes match one of the plugin's `format=` signatures, unless the user
    /// set raw addressing or a raw base: the rule of address maps.
    #[default]
    Auto,
    /// No extension's pixel view opens.
    Off,
    /// This view opens for any file; the others keep the automatic rule.
    Selected(ContributedName),
}

impl fmt::Display for PixelChoice {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Auto => formatter.write_str("auto"),
            Self::Off => formatter.write_str("none"),
            Self::Selected(view) => formatter.write_str(view.as_str()),
        }
    }
}

/// `auto`, `none` or `<plugin>.<view>`.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct ParsePixelChoiceError;

impl fmt::Display for ParsePixelChoiceError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("expected auto, none, or <plugin>.<view> of a pixel view")
    }
}

impl FromStr for PixelChoice {
    type Err = ParsePixelChoiceError;

    fn from_str(value: &str) -> Result<Self, Self::Err> {
        match value {
            "auto" => Ok(Self::Auto),
            "none" => Ok(Self::Off),
            _ => ContributedName::parse_architecture(value)
                .map(Self::Selected)
                .ok_or(ParsePixelChoiceError),
        }
    }
}

/// The pixel views of the loaded extensions and the user's choice.
#[derive(Clone, Debug, Default)]
pub(crate) struct PixelViews {
    pub views: Vec<ContributedPixelView>,
    pub choice: PixelChoice,
    /// Views whose plugin failed for this document, with the reason. A view
    /// stays stopped while its plugin is loaded.
    pub stopped: Vec<(ContributedName, String)>,
}

/// A rectangle of cells and the bytes behind it: a `Z` record.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct CellRange {
    pub x: u16,
    pub y: u16,
    pub width: u16,
    pub height: u16,
    pub offset: FileOffset,
    pub len: u64,
}

impl CellRange {
    #[must_use]
    pub fn contains(&self, x: u16, y: u16) -> bool {
        (self.x..self.x + self.width).contains(&x) && (self.y..self.y + self.height).contains(&y)
    }
}

/// A checked grid of palette indices; see [`GridBuilder`].
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct PixelGrid {
    width: u16,
    height: u16,
    palette: [Option<[u8; 3]>; MAX_PALETTE],
    /// Row after row, one palette index for each cell.
    cells: Vec<u8>,
    ranges: Vec<CellRange>,
}

impl PixelGrid {
    #[must_use]
    pub const fn width(&self) -> u16 {
        self.width
    }

    #[must_use]
    pub const fn height(&self) -> u16 {
        self.height
    }

    /// A grid without cells: the plugin has nothing to draw.
    #[must_use]
    pub const fn is_empty(&self) -> bool {
        self.height == 0
    }

    /// The palette index of a cell.
    #[must_use]
    pub fn index(&self, x: u16, y: u16) -> Option<u8> {
        if x >= self.width || y >= self.height {
            return None;
        }
        self.cells
            .get(usize::from(y) * usize::from(self.width) + usize::from(x))
            .copied()
    }

    /// The color of a palette entry, as red, green and blue.
    #[must_use]
    pub fn color(&self, index: u8) -> Option<[u8; 3]> {
        self.palette.get(usize::from(index)).copied().flatten()
    }

    /// The color of a cell.
    #[must_use]
    pub fn cell_color(&self, x: u16, y: u16) -> Option<[u8; 3]> {
        self.color(self.index(x, y)?)
    }

    /// The palette indices of a row.
    #[must_use]
    pub fn row(&self, y: u16) -> &[u8] {
        let width = usize::from(self.width);
        let start = usize::from(y) * width;
        self.cells.get(start..start + width).unwrap_or_default()
    }

    /// The declared palette entries, with their indices.
    pub fn palette(&self) -> impl Iterator<Item = (u8, [u8; 3])> + '_ {
        (0u8..)
            .zip(&self.palette)
            .filter_map(|(index, color)| Some((index, (*color)?)))
    }

    /// The rectangles of cells with bytes behind them, in the reply's order.
    #[must_use]
    pub fn ranges(&self) -> &[CellRange] {
        &self.ranges
    }

    /// The bytes behind a cell, if the plugin named them.
    #[must_use]
    pub fn range_at(&self, x: u16, y: u16) -> Option<&CellRange> {
        self.ranges.iter().find(|range| range.contains(x, y))
    }
}

/// Collects the records of a reply and checks them: `Q` palette entries, `Y`
/// rows of cells and `Z` rectangles. The checks that need the whole grid run
/// in [`Self::finish`].
#[derive(Debug, Default)]
pub struct GridBuilder {
    grid: PixelGrid,
}

impl GridBuilder {
    /// `Q <index> <rrggbb>`: palette entry `index`.
    pub fn color(&mut self, index: u8, color: [u8; 3]) -> Result<(), &'static str> {
        let entry = self
            .grid
            .palette
            .get_mut(usize::from(index))
            .ok_or("a palette has the entries 0 to 15")?;
        if entry.replace(color).is_some() {
            return Err("a palette entry is declared twice");
        }
        Ok(())
    }

    /// `Y <row> <indices>`: the next row, one palette index for each cell.
    pub fn row(&mut self, row: u16, cells: &[u8]) -> Result<(), &'static str> {
        if row != self.grid.height {
            return Err("the rows of a grid come in order from 0");
        }
        if row == MAX_GRID_CELLS {
            return Err("a grid has at most 256 rows");
        }
        if cells.is_empty() || cells.len() > usize::from(MAX_GRID_CELLS) {
            return Err("a row has 1 to 256 cells");
        }
        if cells.iter().any(|index| usize::from(*index) >= MAX_PALETTE) {
            return Err("a cell is one hexadecimal digit");
        }
        if row > 0 && cells.len() != usize::from(self.grid.width) {
            return Err("the rows of a grid have the same number of cells");
        }
        // At most 256 cells, checked above.
        self.grid.width = cells.len() as u16;
        self.grid.height += 1;
        self.grid.cells.extend_from_slice(cells);
        Ok(())
    }

    /// `Z <x> <y> <width> <height> <offset> <length>`: the bytes behind a
    /// rectangle of cells. They lie inside a document of `document_len`
    /// bytes.
    pub fn range(&mut self, range: CellRange, document_len: u64) -> Result<(), &'static str> {
        if self.grid.ranges.len() == MAX_CELL_RANGES {
            return Err("a grid has at most 4096 rectangles with bytes");
        }
        if range.width == 0 || range.height == 0 {
            return Err("a rectangle has at least one cell");
        }
        if range.len == 0
            || range
                .offset
                .get()
                .checked_add(range.len)
                .is_none_or(|end| end > document_len)
        {
            return Err("the bytes of a rectangle lie outside the document");
        }
        self.grid.ranges.push(range);
        Ok(())
    }

    /// The grid, once every record is read. Each cell names a declared
    /// palette entry, and the rectangles lie inside the grid apart.
    pub fn finish(self) -> Result<PixelGrid, &'static str> {
        let grid = self.grid;
        if grid
            .cells
            .iter()
            .any(|index| grid.palette[usize::from(*index)].is_none())
        {
            return Err("a cell names a palette entry that no Q record declares");
        }
        let (width, height) = (usize::from(grid.width), usize::from(grid.height));
        let mut covered = vec![false; width * height];
        for range in &grid.ranges {
            let right = usize::from(range.x) + usize::from(range.width);
            let bottom = usize::from(range.y) + usize::from(range.height);
            if right > width || bottom > height {
                return Err("a rectangle lies outside the grid");
            }
            for y in usize::from(range.y)..bottom {
                for cell in &mut covered[y * width + usize::from(range.x)..y * width + right] {
                    if std::mem::replace(cell, true) {
                        return Err("two rectangles share a cell");
                    }
                }
            }
        }
        Ok(grid)
    }
}

/// The selected cell of a grid. The host owns it; the plugin gets it with a
/// key.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct CellCursor {
    pub x: u16,
    pub y: u16,
}

impl CellCursor {
    /// The cell `dx` columns and `dy` rows away, stopped at the edges.
    #[must_use]
    pub fn step(self, dx: i32, dy: i32, grid: &PixelGrid) -> Self {
        let clamp = |at: u16, by: i32, count: u16| {
            let last = i32::from(count.max(1)) - 1;
            // The result lies between 0 and 255.
            (i32::from(at) + by).clamp(0, last) as u16
        };
        Self {
            x: clamp(self.x, dx, grid.width),
            y: clamp(self.y, dy, grid.height),
        }
    }

    /// The same cell, or the nearest one when the grid became smaller.
    #[must_use]
    pub fn fit(self, grid: &PixelGrid) -> Self {
        self.step(0, 0, grid)
    }
}

#[cfg(test)]
mod tests;
