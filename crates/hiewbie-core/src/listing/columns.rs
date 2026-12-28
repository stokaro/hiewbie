//! The columns of a page of Decode. They depend on the width of the screen and on
//! the size of the addresses, so they stay in place while the user moves.

use std::borrow::Cow;

use unicode_width::UnicodeWidthStr;

use super::names::{row_label, shorten_name};
use super::text::{TextKind, TextPart};
use super::{CodeRows, InstructionLayout, display_address, wide_display_address};
use crate::analysis::MAX_HEADER_ROW_BYTES;
use crate::formats::BinaryFormat;
use crate::instructions::{BundleRow, DecodeMode, DecodeStatus, MAX_INSTRUCTION_BYTES};
use crate::{ByteSource, CodeRow, FileOffset};

/// Cells that stay for the text beside the bytes of an instruction longer
/// than any x86 one, in edit, where a row has no keys.
const LONG_ROW_TEXT: usize = 30;

/// The widths of the opcode column in view, in bytes.
#[derive(Clone, Copy, Debug)]
pub struct OpcodeColumn {
    pub shown: usize,
    /// The width when the user did not set one.
    pub fixed: usize,
    /// The bytes that the screen has room for beside a mnemonic and a key.
    pub widest: usize,
    /// All bytes of the longest instruction, and at least 15 as in HIEW.
    pub whole: usize,
}

impl Default for OpcodeColumn {
    fn default() -> Self {
        Self {
            shown: MAX_INSTRUCTION_BYTES,
            fixed: MAX_INSTRUCTION_BYTES,
            widest: MAX_INSTRUCTION_BYTES,
            whole: MAX_INSTRUCTION_BYTES,
        }
    }
}

/// The bytes of an instruction that its opcode column shows.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct ByteWindow {
    pub start: usize,
    pub end: usize,
    /// A mark in the place of one byte tells that there are more. A column of
    /// one or two bytes has no room for it.
    pub cut_start: bool,
    pub cut_end: bool,
}

impl ByteWindow {
    /// The first bytes of `length`, or the ones around the selected byte.
    fn new(length: usize, column: usize, selected: Option<usize>) -> Self {
        let selected = selected.unwrap_or(0);
        if length <= column || column < 3 {
            let start = (selected + 1).saturating_sub(column).min(length);
            let end = (start + column).min(length);
            return Self {
                start,
                end,
                ..Self::default()
            };
        }
        if selected < column - 1 {
            return Self {
                end: column - 1,
                cut_end: true,
                ..Self::default()
            };
        }
        let last = length - (column - 1);
        if selected > last {
            return Self {
                start: last,
                end: length,
                cut_start: true,
                cut_end: false,
            };
        }
        Self {
            start: selected + 3 - column,
            end: selected + 1,
            cut_start: true,
            cut_end: true,
        }
    }

    /// The bytes of room that the window takes, with its marks.
    #[must_use]
    pub fn cells(self) -> usize {
        self.end - self.start + usize::from(self.cut_start) + usize::from(self.cut_end)
    }
}

/// Where a page has its columns.
#[derive(Clone, Copy)]
pub struct RowColumns {
    /// An address of the page needs two groups of digits.
    pub wide: bool,
    /// The address column has room for both groups.
    pub wide_row: bool,
    /// The first cell of the bytes.
    pub opcode: usize,
    /// The bytes that a row has room for.
    pub opcode_bytes: usize,
    /// The first cell of the text.
    pub mnemonic: usize,
    /// A row shows the byte of the cursor. A width that the user set shows the
    /// first bytes, as in HIEW.
    pub follows_byte: bool,
    pub width: OpcodeColumn,
    pub layout: InstructionLayout,
}

/// The cells of a row before its bytes, and the bytes that it shows.
pub struct RowStart {
    pub parts: Vec<TextPart>,
    pub bytes: ByteWindow,
    /// A long name takes the place of the bytes.
    pub covers_bytes: bool,
}

impl<S: ByteSource> CodeRows<'_, S> {
    /// The columns on a screen of `screen` cells. `wanted` is the number of
    /// bytes that the user set. The rows in view have no part in it, so the
    /// columns stay in their places while the user moves.
    #[must_use]
    pub fn columns(&self, screen: usize, wanted: Option<usize>) -> RowColumns {
        let length = self.editor.document().len();
        let pe64 = self
            .image
            .is_some_and(|image| image.format == BinaryFormat::Pe64);
        let compact_pe64 = pe64 && !self.context.raw && screen < 89;
        let wide = length.saturating_sub(1) > u64::from(u32::MAX)
            || (pe64 && !compact_pe64)
            || (self.long_image() && !compact_pe64)
            || ((!compact_pe64 || self.base.delta() != 0) && self.long_file());
        let wide_row = wide && screen >= 36;
        let opcode = if wide_row { 21 } else { 12 };
        // One cell between the opcode and mnemonic holds the incoming label.
        let space = screen.saturating_sub(opcode + 1);
        let compact = screen < 63;
        let long_addresses = wide || (pe64 && !self.context.raw);
        let width = self.opcode_column(wanted, long_addresses, space);
        let opcode_bytes = if !self.editing {
            width.shown
        } else if compact {
            MAX_INSTRUCTION_BYTES.min((space.saturating_sub(12) / 2).max(1))
        } else {
            // A row has no keys in edit, so HIEW's 15 bytes fit. A longer
            // instruction gets its bytes as far as the text leaves room.
            let room = space.saturating_sub(LONG_ROW_TEXT) / 2;
            width.whole.min(room).max(MAX_INSTRUCTION_BYTES)
        };
        let mnemonic = opcode + 2 * opcode_bytes + 1;
        RowColumns {
            wide,
            wide_row,
            opcode,
            opcode_bytes,
            mnemonic,
            follows_byte: self.editing || wanted != Some(opcode_bytes),
            width,
            layout: InstructionLayout {
                wide_address: wide,
                compact,
                text_width: screen.saturating_sub(mnemonic),
            },
        }
    }

    /// Keep a full header field visible even with a narrow opcode setting.
    #[must_use]
    pub fn row_columns(&self, row: &CodeRow, mut columns: RowColumns) -> RowColumns {
        if row.instruction.status == DecodeStatus::Data && self.editor.is_decode_header(row.offset)
        {
            let extra = MAX_HEADER_ROW_BYTES.saturating_sub(columns.opcode_bytes);
            columns.opcode_bytes += extra;
            columns.mnemonic += 2 * extra;
            columns.layout.text_width = columns.layout.text_width.saturating_sub(2 * extra);
        }
        columns
    }

    /// The address of the row, or the name in its place. One blank cell follows
    /// the name and its colon. A longer name covers the opcode bytes, except
    /// where they are needed.
    #[must_use]
    pub fn start(&self, row: &CodeRow, columns: &RowColumns, cursor: FileOffset) -> RowStart {
        self.start_with_name(row, columns, cursor, self.name(row))
    }

    /// Begin an instruction whose name has already been drawn above it.
    #[must_use]
    pub fn start_at_address(
        &self,
        row: &CodeRow,
        columns: &RowColumns,
        cursor: FileOffset,
    ) -> RowStart {
        self.start_with_name(row, columns, cursor, None)
    }

    fn start_with_name(
        &self,
        row: &CodeRow,
        columns: &RowColumns,
        cursor: FileOffset,
        name: Option<String>,
    ) -> RowStart {
        let bundle = self.bundle_row(row);
        let joint = bundle_joint(bundle);
        let field = columns.opcode - 2;
        let selected = row.contains(cursor);
        let covers_bytes = name.as_ref().is_some_and(|name| {
            UnicodeWidthStr::width(name.as_str()) >= field
                && !self.editing
                && columns.opcode_bytes != 0
                && !selected
        });
        let parts = if let Some(name) = name {
            let (cells, column) = if covers_bytes {
                (columns.mnemonic - 2, columns.mnemonic - 1)
            } else {
                (field, columns.opcode)
            };
            let (shown, end) = if self.settings.readable_names {
                (shorten_name(&name, cells.saturating_sub(1)), ':')
            } else {
                let (shown, end) = row_label(&name, cells);
                (Cow::Borrowed(shown), end)
            };
            // A name over the bytes ends where the incoming label starts.
            let joint = if covers_bytes { "" } else { joint };
            let used = 2 + UnicodeWidthStr::width(shown.as_ref()) + joint.chars().count();
            let gap = " ".repeat(column.saturating_sub(used));
            vec![
                TextPart::plain(" "),
                TextPart::new(shown.into_owned(), TextKind::Name),
                TextPart::plain(format!("{end}{gap}{joint}")),
            ]
        } else {
            let value = self.address(row);
            let marker = if self.mapped(row) { '.' } else { ' ' };
            let cut = columns.wide && !columns.wide_row && wide_display_address(value);
            let address = match u64::try_from(value.unsigned_abs()) {
                Ok(magnitude) if cut => format!("…{:08X}", magnitude as u32),
                _ => display_address(value, marker, columns.wide_row),
            };
            let address = match bundle {
                // The rows of a bundle after the first one have no address.
                Some(bundle) if bundle.slot > 0 => {
                    " ".repeat(UnicodeWidthStr::width(address.as_str()))
                }
                _ => address,
            };
            vec![TextPart::plain(format!(" {address}:{joint}"))]
        };
        let bytes = if covers_bytes {
            ByteWindow::default()
        } else {
            let selected = (columns.follows_byte && selected)
                .then(|| (cursor.get() - row.offset.get()) as usize);
            ByteWindow::new(row.instruction.length, columns.opcode_bytes, selected)
        };
        RowStart {
            parts,
            bytes,
            covers_bytes,
        }
    }

    /// Whether the image has addresses of more than 32 bits. The whole image
    /// decides, not the rows in view, so the columns stay in their places while
    /// the user moves.
    pub fn long_image(&self) -> bool {
        self.show_virtual
            && self.addressed
            && self.image.is_some_and(|image| {
                let mut regions = image.regions.iter();
                regions.any(|region| wide_display_address(region.address.get().into()))
            })
    }

    /// Whether a byte of the file has an address of more than 32 bits.
    /// [`Self::long_image`] knows the addresses that the headers give.
    pub fn long_file(&self) -> bool {
        let last = self.editor.document().len().saturating_sub(1);
        let wide = |address| wide_display_address(self.base.apply(address));
        if !self.show_virtual {
            return wide(0) || wide(last);
        }
        if let Some((_, map)) = self.editor.address_map() {
            let ranges = map
                .ranges
                .iter()
                .filter(|range| range.file.is_some() || range.slot.is_some())
                .map(|range| range.end);
            let mirrors = map.mirrors.iter().map(|mirror| mirror.end);
            return ranges.chain(mirrors).any(wide);
        }
        let base = if self.context.raw {
            self.context.base.get()
        } else {
            0
        };
        wide(base.saturating_add(last) / self.editor.address_unit())
    }

    /// The opcode column. It depends on the width of the screen and on the size
    /// of addresses, never on the rows, so it stays in its place while the user
    /// moves. `space` counts the cells of the bytes and the text, and `wanted`
    /// is the width that the user set.
    pub fn opcode_column(
        &self,
        wanted: Option<usize>,
        long_addresses: bool,
        space: usize,
    ) -> OpcodeColumn {
        let mode = self.context.mode;
        let whole = match mode {
            Some(DecodeMode::Contributed(name)) => match self.editor.decoder_setup(name) {
                Some((setup, _)) => usize::from(setup.record),
                None => self
                    .editor
                    .contributed_architectures()
                    .iter()
                    .find(|architecture| architecture.name == name)
                    .map_or(0, |architecture| usize::from(architecture.longest)),
            },
            _ => 0,
        }
        .max(MAX_INSTRUCTION_BYTES);
        let text = match mode {
            // ldr         r12,[000000214] --↓1 ;=00402000 --↓2
            Some(DecodeMode::Arm | DecodeMode::Thumb | DecodeMode::Contributed(_)) => 47,
            // cmp         d,[00000001`40003010],012345678 --↓1
            _ if long_addresses => 48,
            // mov         d,[000402000],000402008 --↓1 --↓2
            _ => 45,
        };
        // Long operands give way to eight bytes at 80 columns, and to fewer
        // bytes on a narrower screen.
        let fixed = (space.saturating_sub(text) / 2)
            .max(space / 7)
            .clamp(1, whole);
        // A width that the user set may leave less room for the text, but a
        // mnemonic and a key always fit.
        let widest = whole.min((space.saturating_sub(12) / 2).max(1));
        OpcodeColumn {
            shown: wanted.map_or(fixed, |bytes| bytes.min(widest)),
            fixed,
            widest,
            whole,
        }
    }
}

/// The rows of a bundle share its address and the bytes at their borders, so a
/// bracket joins them.
pub fn bundle_joint(bundle: Option<BundleRow>) -> &'static str {
    bundle.map_or(" ", |bundle| match (bundle.slot, bundle.last) {
        (0, _) => "┌",
        (_, false) => "│",
        (_, true) => "└",
    })
}
