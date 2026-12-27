//! Addresses of operands in a view that shows file offsets.

use std::borrow::Cow;
use std::ops::Range;

use super::{CodeRow, LoaderOperand};
use crate::address_map::{AddressMap, Resolved};
use crate::formats::{Executable, VirtualAddress};
use crate::instructions::{AddressOperand, DecodeMode, OperandRole};
use crate::{DisplayBase, FileOffset};

/// Where the file keeps what an operand addresses.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum DataPlace {
    File(FileOffset),
    /// Only memory has it, or no single place of the file. A view with file
    /// offsets shows the address with a dot.
    NotStored(VirtualAddress),
}

/// How a view with file offsets finds the place of an address.
#[derive(Clone, Copy, Debug)]
pub(crate) enum OffsetView<'a> {
    Image(&'a Executable),
    Raw(RawView),
    /// A file whose addresses come from the map of an extension.
    Map(MapOffsets<'a>),
}

/// The address map of an extension.
#[derive(Clone, Copy, Debug)]
pub(crate) struct MapOffsets<'a> {
    pub map: &'a AddressMap,
    /// The range or mirror that the user selected for a byte with more than
    /// one address.
    pub alias: Option<u64>,
    /// The length of the file.
    pub len: u64,
}

impl MapOffsets<'_> {
    fn offset(self, address: VirtualAddress) -> Option<FileOffset> {
        match self.map.resolve(address.get()) {
            Resolved::File(offset) if offset.get() < self.len => Some(offset),
            _ => None,
        }
    }
}

/// A file with raw code.
#[derive(Clone, Copy, Debug)]
pub(crate) struct RawView {
    /// The address of the first byte.
    pub base: VirtualAddress,
    /// The length of the file.
    pub len: u64,
}

impl RawView {
    /// Whether the code has addresses that differ from file offsets.
    pub const fn has_addresses(self) -> bool {
        self.base.get() != 0
    }

    /// The offset of `address`. Without addresses of its own, the code can
    /// also name an offset behind the end of the file.
    fn offset(self, address: VirtualAddress) -> Option<FileOffset> {
        let offset = address.get().checked_sub(self.base.get())?;
        (offset < self.len || !self.has_addresses()).then_some(FileOffset::new(offset))
    }
}

impl OffsetView<'_> {
    fn place(self, address: VirtualAddress) -> DataPlace {
        let offset = match self {
            Self::Image(image) => image.file_view_offset(address).ok(),
            Self::Raw(raw) => raw.offset(address),
            Self::Map(map) => map.offset(address),
        };
        offset.map_or(DataPlace::NotStored(address), DataPlace::File)
    }
}

impl CodeRow {
    /// The place of an address that the decoder reports in this row. A row
    /// without an address counts in file offsets.
    pub(crate) fn address_place(&self, view: OffsetView<'_>, address: VirtualAddress) -> DataPlace {
        if self.mapped {
            view.place(address)
        } else {
            DataPlace::File(FileOffset::new(address.get()))
        }
    }

    /// The place of the data that the operand addresses. A number that only
    /// looks like an address has no place.
    pub(crate) fn data_place(&self, view: OffsetView<'_>) -> Option<DataPlace> {
        let operand = self.instruction.address_operand?;
        let mode = self.mode?;
        if mode.is_x86() {
            // An immediate stays as it is, and a 16-bit operand counts from a
            // segment that the file does not tell. Without addresses only a
            // RIP operand is relative to the row.
            let addressed = self.mapped
                && match view {
                    OffsetView::Image(_) | OffsetView::Map(_) => true,
                    OffsetView::Raw(raw) => raw.has_addresses(),
                };
            if matches!(operand, AddressOperand::Literal(_))
                || mode == DecodeMode::X86_16
                || !(addressed || self.instruction.x86_rip_relative)
            {
                return None;
            }
        }
        Some(match self.loader_operand {
            LoaderOperand::Stored => self.address_place(view, operand.address()),
            LoaderOperand::Fixed(address) => self.address_place(view, address),
            LoaderOperand::Unknown => DataPlace::NotStored(operand.address()),
        })
    }

    /// The operands of the row for a view with file offsets, without comments:
    /// the addresses that the decoder reports become the file offsets of their
    /// bytes.
    pub(crate) fn file_offset_operands(
        &self,
        view: OffsetView<'_>,
        base: DisplayBase,
    ) -> Cow<'_, str> {
        let instruction = &self.instruction;
        let text = instruction.text.as_str();
        let found = if let Some((at, name)) = self.external_text() {
            Some((at, name.to_owned()))
        } else {
            let place = match (instruction.address_operand, instruction.direct_branch) {
                (Some(operand), _) => self
                    .data_place(view)
                    .and_then(|place| Some((self.operand_text(operand.address())?, place))),
                (None, Some(target)) => instruction
                    .branch_text(target.address)
                    .map(|at| (at, self.address_place(view, target.address))),
                (None, None) => None,
            };
            place.map(|(at, place)| {
                let shown = place.text(&text[at.clone()], base);
                (at, shown)
            })
        };
        match found {
            Some((at, shown)) => {
                let mut text = text.to_owned();
                text.replace_range(at, &shown);
                text.into()
            }
            None => text.into(),
        }
    }

    /// The text of a plugin row for a view with file offsets: every address
    /// operand as the row shows it, also one that has no key.
    pub(crate) fn extension_operands(&self, view: OffsetView<'_>, base: DisplayBase) -> String {
        let instruction = &self.instruction;
        if instruction.operand_spans.is_empty() {
            return self.file_offset_operands(view, base).into_owned();
        }
        let mut text = instruction.text.clone();
        // From the end, so that the places of the earlier spans stay.
        for span in instruction.operand_spans.iter().rev() {
            if span.role != OperandRole::Address {
                continue;
            }
            let Some(written) = instruction.text.get(span.start..span.end) else {
                continue;
            };
            if let Some(address) = written_address(written) {
                let place = self.address_place(view, VirtualAddress::new(address));
                text.replace_range(span.start..span.end, &place.text(written, base));
            }
        }
        text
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
    pub(crate) fn external_text(&self) -> Option<(Range<usize>, &str)> {
        let name = self.external_branch.as_deref()?;
        let target = self.instruction.direct_branch?;
        Some((self.instruction.branch_text(target.address)?, name))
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
                let Ok(magnitude) = u64::try_from(value.unsigned_abs()) else {
                    return "!????????`????????".into();
                };
                let sign = if value < 0 { "-" } else { "" };
                let digits = written.strip_prefix("0x").unwrap_or(written);
                let width = if digits.starts_with('0') {
                    digits.len()
                } else {
                    0
                };
                format!("{sign}0x{magnitude:0width$x}")
            }
            Self::NotStored(address) if written_address(written) == Some(address.get()) => {
                let digits = written.trim_start_matches(['#', '$']);
                let sign = &written[..written.len() - digits.len()];
                format!("{sign}.{}", digits.strip_prefix("0x").unwrap_or(digits))
            }
            Self::NotStored(address) => format!(".{:x}", address.get()),
        }
    }
}

/// The number that a decoder wrote as an address, such as `0x1010` or `#20A`.
pub(crate) fn written_address(text: &str) -> Option<u64> {
    let digits = text.trim_start_matches(['#', '$']);
    let digits = digits.strip_prefix("0x").unwrap_or(digits);
    u64::from_str_radix(digits, 16).ok()
}
