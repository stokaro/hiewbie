//! The pixels point of ADR 0015 over the plugin runtime.
//!
//! A pixels view is a resident view of ADR 0013 whose module declares
//! `contributes=pixels@1` and reads the document. Its command opens it with
//! `hiewbie_analyze`; each later change it subscribes to, and each printable
//! key on a cell, is one call of `hiewbie_update` on the same instance. Every
//! reply replaces the whole grid:
//!
//! ```text
//! Q <index> <rrggbb>                              palette entry, index 0-F
//! Y <row> <cells>                                 a row, one hex digit per cell
//! Z <x> <y> <width> <height> <offset> <length>    the bytes behind a rectangle
//! E <offset> <hex bytes>                          a proposed change
//! M <message>                                     at most one
//! ```
//!
//! With `capability=edit`, the reply to a key may propose bytes with up to
//! [`MAX_PATCHES`] `E` records; its grid then shows the cells as they
//! would be after the change. The host reviews the proposal like any other
//! extension edit. Each call has [`MAX_SCREEN_FUEL`] and [`MAX_SCREEN_TIME`].
//!
//! [`MAX_PATCHES`]: hiewbie_core::format_view::MAX_PATCHES

use hiewbie_core::FileOffset;
use hiewbie_core::pixels::{CellRange, GridBuilder, MAX_GRID_CELLS};

use crate::format_view::{Patches, canonical};
use crate::{
    Analysis, MAX_MESSAGE_CHARS, MAX_SCREEN_FUEL, MAX_SCREEN_TIME, Phase, Plugin, Rejection,
};
use crate::{Report, label};

impl Plugin {
    /// Whether the module declares `contributes=pixels@1`.
    #[must_use]
    pub const fn draws_pixels(&self) -> bool {
        self.rights.pixels
    }

    /// Whether the reply to a key on a cell may propose bytes:
    /// `capability=edit` with `contributes=pixels@1`.
    #[must_use]
    pub const fn edits_cells(&self) -> bool {
        self.rights.cells
    }
}

impl Analysis {
    /// Draw a pixels view instead of a list, with the budget of a screen for
    /// each call. Call this on a fresh analysis of a module with
    /// `contributes=pixels@1`; it returns false for any other.
    pub fn with_pixels(&mut self) -> bool {
        if !self.rights.pixels || !matches!(self.phase, Phase::Version) {
            return false;
        }
        self.pixels = true;
        self.budget = MAX_SCREEN_FUEL;
        self.run_time = MAX_SCREEN_TIME;
        self.long = false;
        true
    }

    /// Whether the calls draw a pixels view.
    #[must_use]
    pub const fn draws_pixels(&self) -> bool {
        self.pixels
    }
}

/// Where `E` records may appear.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum Proposals {
    /// The manifest has no `capability=edit`.
    Refused,
    /// The call is not the reply to a key.
    NotAKey,
    Allowed,
}

/// Read the reply of a pixels view: a grid, the bytes behind its cells, an
/// optional message and, in the reply to a key, a proposal.
pub(crate) fn parse_pixel_reply(
    reply: &[u8],
    document_len: u64,
    proposals: Proposals,
) -> Result<Report, Rejection> {
    let text =
        std::str::from_utf8(reply).map_err(|_| Rejection::Output("the reply is not UTF-8"))?;
    let mut report = Report::default();
    let mut grid = GridBuilder::default();
    let mut patches = Patches::new("a reply proposes at most 16 ranges");
    let mut cells = Vec::with_capacity(usize::from(MAX_GRID_CELLS));
    for line in text.lines() {
        let (record, fields) = line.split_at_checked(2).unwrap_or((line, ""));
        match record {
            "M " => {
                if report.message.is_some() {
                    return Err(Rejection::Output("more than one message"));
                }
                report.message = Some(label(fields, MAX_MESSAGE_CHARS)?);
            }
            "Q " => {
                const FORM: &str = "expected Q <index> <rrggbb>";
                let (index, color) = fields.split_once(' ').ok_or(Rejection::Output(FORM))?;
                let index = hex_digit(index).ok_or(Rejection::Output(
                    "a palette index is one hexadecimal digit",
                ))?;
                if color.len() != 6 || !color.bytes().all(|digit| digit.is_ascii_hexdigit()) {
                    return Err(Rejection::Output(
                        "a palette color has six hexadecimal digits",
                    ));
                }
                let channel = |at: usize| u8::from_str_radix(&color[at..at + 2], 16).unwrap_or(0);
                grid.color(index, [channel(0), channel(2), channel(4)])
                    .map_err(Rejection::Output)?;
            }
            "Y " => {
                const FORM: &str = "expected Y <row> <cells>";
                let (row, digits) = fields.split_once(' ').ok_or(Rejection::Output(FORM))?;
                let row = canonical(row)
                    .and_then(|row| u16::try_from(row).ok())
                    .ok_or(Rejection::Output(FORM))?;
                cells.clear();
                for digit in digits.bytes() {
                    if cells.len() > usize::from(MAX_GRID_CELLS) {
                        break;
                    }
                    cells.push(
                        char::from(digit)
                            .to_digit(16)
                            .ok_or(Rejection::Output("a cell is one hexadecimal digit"))?
                            as u8,
                    );
                }
                grid.row(row, &cells).map_err(Rejection::Output)?;
            }
            "Z " => {
                const FORM: &str = "expected Z <x> <y> <width> <height> <offset> <length>";
                let mut numbers = fields.split(' ').map(canonical);
                let mut next = || numbers.next().flatten().ok_or(Rejection::Output(FORM));
                let cell = |value: u64| {
                    u16::try_from(value)
                        .ok()
                        .filter(|value| *value <= MAX_GRID_CELLS)
                        .ok_or(Rejection::Output("a rectangle lies outside the grid"))
                };
                let (x, y, width, height) = (next()?, next()?, next()?, next()?);
                let (offset, len) = (next()?, next()?);
                if numbers.next().is_some() {
                    return Err(Rejection::Output(FORM));
                }
                let range = CellRange {
                    x: cell(x)?,
                    y: cell(y)?,
                    width: cell(width)?,
                    height: cell(height)?,
                    offset: FileOffset::new(offset),
                    len,
                };
                grid.range(range, document_len).map_err(Rejection::Output)?;
            }
            "E " => match proposals {
                Proposals::Refused => {
                    return Err(Rejection::Output(
                        "a pixels view proposes bytes only with capability=edit in the manifest",
                    ));
                }
                Proposals::NotAKey => {
                    return Err(Rejection::Output(
                        "a pixels view proposes bytes only in the reply to a key",
                    ));
                }
                Proposals::Allowed => patches.record(fields, document_len)?,
            },
            _ if line.is_empty() => {}
            _ => {
                return Err(Rejection::Output(
                    "a pixels view has only Q, Y, Z, E and M records",
                ));
            }
        }
    }
    report.pixels = Some(grid.finish().map_err(Rejection::Output)?);
    report.edited = patches.finish();
    Ok(report)
}

fn hex_digit(text: &str) -> Option<u8> {
    let mut chars = text.chars();
    let digit = chars.next()?.to_digit(16)?;
    // One digit, so it fits.
    chars.next().is_none().then_some(digit as u8)
}
