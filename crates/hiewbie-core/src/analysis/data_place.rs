//! Addresses of operands in a view that shows file offsets.

use std::borrow::Cow;
use std::ops::Range;

use super::CodeRow;
use crate::formats::{Executable, VirtualAddress};
use crate::instructions::{AddressOperand, DecodeMode, OperandRole};
use crate::{DisplayBase, FileOffset};

/// Where the file keeps what an operand addresses.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum DataPlace {
    File(FileOffset),
    /// Only memory has it, or no single place of the file. A view with file
    /// offsets marks the address with `VA`.
    NotStored(VirtualAddress),
}

/// How a view with file offsets finds the place of an address.
#[derive(Clone, Copy, Debug)]
pub enum OffsetView<'a> {
    Image(&'a Executable),
    /// Raw code whose first byte has this address.
    Raw(VirtualAddress),
}

impl OffsetView<'_> {
    fn place(self, address: VirtualAddress) -> DataPlace {
        let offset = match self {
            Self::Image(image) => image.file_view_offset(address).ok(),
            Self::Raw(base) => address.get().checked_sub(base.get()).map(FileOffset::new),
        };
        offset.map_or(DataPlace::NotStored(address), DataPlace::File)
    }
}

impl CodeRow {
    /// The place of an address that the decoder reports in this row. A row
    /// outside the image counts its addresses in file offsets.
    #[must_use]
    pub fn address_place(&self, view: OffsetView<'_>, address: VirtualAddress) -> DataPlace {
        match view {
            OffsetView::Image(_) if !self.mapped => DataPlace::File(FileOffset::new(address.get())),
            view => view.place(address),
        }
    }

    /// The place of the data that the operand addresses. A number that only
    /// looks like an address has no place.
    #[must_use]
    pub fn data_place(&self, view: OffsetView<'_>) -> Option<DataPlace> {
        let operand = self.instruction.address_operand?;
        let mode = self.mode?;
        if mode.is_x86() {
            // An immediate stays as it is, and a 16-bit operand counts from a
            // segment that the file does not tell. Outside an image only a RIP
            // operand is relative to the row.
            let image = matches!(view, OffsetView::Image(_)) && self.mapped;
            if matches!(operand, AddressOperand::Literal(_))
                || mode == DecodeMode::X86_16
                || !(image || self.instruction.x86_rip_relative)
            {
                return None;
            }
        }
        // A fixup of a linear executable replaces the bytes of its operand.
        if let OffsetView::Image(image) = view
            && image.is_linear_image()
            && self.operand.is_none()
        {
            return None;
        }
        Some(self.address_place(view, operand.address()))
    }

    /// The plain text of the row for a view with file offsets: the addresses
    /// that the decoder reports become the file offsets of their bytes.
    #[must_use]
    pub fn file_offset_text(&self, view: OffsetView<'_>, base: DisplayBase) -> Cow<'_, str> {
        self.with_file_offsets(self.instruction.display_text(), view, base)
    }

    /// The same without the comments of the row.
    #[must_use]
    pub fn file_offset_operands(&self, view: OffsetView<'_>, base: DisplayBase) -> Cow<'_, str> {
        self.with_file_offsets(self.instruction.text.as_str().into(), view, base)
    }

    /// The plain text of the row. A branch to another file has the name of its
    /// destination in place of the number that the linker will replace.
    #[must_use]
    pub fn linked_text(&self) -> Cow<'_, str> {
        let text = self.instruction.display_text();
        match self.external_text() {
            Some((at, name)) => {
                let mut text = text.into_owned();
                text.replace_range(at, name);
                text.into()
            }
            None => text,
        }
    }

    /// The name of a destination in another file and its place in the text.
    fn external_text(&self) -> Option<(Range<usize>, &str)> {
        let name = self.external_branch.as_deref()?;
        let target = self.instruction.direct_branch?;
        Some((self.instruction.branch_text(target.address)?, name))
    }

    /// `text` starts with the text of the instruction.
    fn with_file_offsets<'a>(
        &self,
        text: Cow<'a, str>,
        view: OffsetView<'_>,
        base: DisplayBase,
    ) -> Cow<'a, str> {
        let instruction = &self.instruction;
        let shown = |at: &Range<usize>, place: DataPlace| place.text(&text[at.clone()], base);
        let mut found = Vec::new();
        if let Some((at, name)) = self.external_text() {
            found.push((at, name.to_owned()));
        } else if instruction.operand_spans.is_empty() {
            let place = match (instruction.address_operand, instruction.direct_branch) {
                (Some(operand), _) => self
                    .data_place(view)
                    .and_then(|place| Some((self.operand_text(operand.address())?, place))),
                (None, Some(target)) => {
                    let place = self.address_place(view, target.address);
                    let at = instruction.branch_text(target.address);
                    at.map(|at| (at, place))
                }
                (None, None) => None,
            };
            found.extend(place.map(|(at, place)| {
                let shown = shown(&at, place);
                (at, shown)
            }));
        } else {
            let source = instruction.text.as_str();
            let byte = |index| {
                let at = source.char_indices().nth(index);
                at.map_or(source.len(), |at| at.0)
            };
            for span in &instruction.operand_spans {
                let at = byte(span.start)..byte(span.end);
                if span.role == OperandRole::Address
                    && let Some(address) = written_address(&source[at.clone()])
                {
                    let place = self.address_place(view, VirtualAddress::new(address));
                    let shown = shown(&at, place);
                    found.push((at, shown));
                }
            }
        }
        if found.is_empty() {
            return text;
        }
        let mut result = String::with_capacity(text.len());
        let mut done = 0;
        for (at, shown) in found {
            result.push_str(&text[done..at.start]);
            result.push_str(&shown);
            done = at.end;
        }
        result.push_str(&text[done..]);
        result.into()
    }

    /// Where the text of a built-in decoder has `address` as the address of
    /// data, in bytes. An immediate of the same value does not count.
    fn operand_text(&self, address: VirtualAddress) -> Option<Range<usize>> {
        let text = self.instruction.text.as_str();
        let memory = self.mode.is_some_and(DecodeMode::is_x86);
        let from = if memory { text.find('[')? } else { 0 };
        text[from..].match_indices("0x").find_map(|(index, _)| {
            let start = from + index;
            let digits = &text[start + 2..];
            let length = digits
                .find(|next: char| !next.is_ascii_hexdigit())
                .unwrap_or(digits.len());
            let number = u64::from_str_radix(&digits[..length], 16).ok()?;
            (number == address.get()).then_some(start..start + 2 + length)
        })
    }
}

impl DataPlace {
    /// The number in place of `written`, the address in the plain text.
    fn text(self, written: &str, base: DisplayBase) -> String {
        match self {
            Self::File(offset) => {
                let value = base.apply(offset.get());
                let sign = if value < 0 { "-" } else { "" };
                let digits = written.strip_prefix("0x").unwrap_or(written);
                let width = if digits.starts_with('0') {
                    digits.len()
                } else {
                    0
                };
                format!("{sign}0x{:0width$x}", value.unsigned_abs())
            }
            Self::NotStored(_) => format!("VA {written}"),
        }
    }
}

/// The number that a decoder wrote as an address, such as `0x1010` or `#20A`.
#[must_use]
pub fn written_address(text: &str) -> Option<u64> {
    let digits = text.trim_start_matches(['#', '$']);
    let digits = digits.strip_prefix("0x").unwrap_or(digits);
    u64::from_str_radix(digits, 16).ok()
}
