//! The numbers of the addresses in the rows, and what such a number means in the
//! assembler field.

use super::{address_digits, display_address, wide_display_address};
use crate::analysis::{DataPlace, MapOffsets, OffsetView, RawView};
use crate::assembly::{AssemblyError, DataAddress};
use crate::formats::{Executable, VirtualAddress};
use crate::instructions::DecodeMode;
use crate::{ByteSource, CodeRow, DisplayBase, Editor, FileOffset};

/// What the rows of a view show for an address.
#[derive(Clone, Copy)]
pub(crate) enum CodeOffsets<'a> {
    Virtual,
    File(&'a Executable),
    /// An object file, whose code counts in file offsets, and its length.
    Object(&'a Executable, u64),
    Raw(RawView),
    Map(MapOffsets<'a>),
}

impl<'a> CodeOffsets<'a> {
    pub fn of<S: ByteSource>(editor: &'a Editor<S>) -> Self {
        let context = editor.decode_context();
        let editing = editor.is_editing();
        let based = editor.display_base().delta() != 0;
        let offsets = based || editing || editor.shows_file_offsets();
        let len = editor.document().len();
        let view = if let Some(map) = editor.map_offsets() {
            Self::Map(map)
        } else if context.raw {
            let raw = RawView {
                base: context.base,
                len,
            };
            // Without a Base, code at address 0 has the same numbers.
            if !based && !raw.has_addresses() {
                return Self::Virtual;
            }
            Self::Raw(raw)
        } else if let Some(image) = editor.executable() {
            if editor.shows_object_file() {
                Self::Object(image, len)
            } else {
                Self::File(image)
            }
        } else {
            return Self::Virtual;
        };
        if offsets { view } else { Self::Virtual }
    }

    pub fn view(self) -> Option<OffsetView<'a>> {
        match self {
            Self::Virtual => None,
            Self::File(image) | Self::Object(image, _) => Some(OffsetView::Image(image)),
            Self::Raw(raw) => Some(OffsetView::Raw(raw)),
            Self::Map(map) => Some(OffsetView::Map(map)),
        }
    }

    /// The address of the byte at `offset` in an image or in an address map.
    fn address(self, offset: i128) -> Option<i128> {
        let offset = FileOffset::new(u64::try_from(offset).ok()?);
        let address = match self {
            Self::File(image) => image.file_view_address(offset).ok()?.get(),
            Self::Object(_, len) => Some(offset.get()).filter(|offset| *offset < len)?,
            Self::Map(view) => view.map.address_of(offset, view.alias)?,
            Self::Virtual | Self::Raw(_) => return None,
        };
        Some(address.into())
    }

    /// The file offset of a destination. `None` leaves its virtual address.
    pub fn branch_offset(self, row: &CodeRow, address: VirtualAddress) -> Option<FileOffset> {
        match row.address_place(self.view()?, address) {
            DataPlace::File(offset) => Some(offset),
            DataPlace::NotStored(_) => None,
        }
    }

    /// Whether a destination without a file offset needs the mark of a virtual
    /// address.
    pub const fn marks_virtual(self) -> bool {
        !matches!(self, Self::Virtual)
    }

    /// A destination in the assembler field. HIEW 8.63 has the number of the
    /// row there.
    pub fn field_target(self, row: &CodeRow, address: VirtualAddress, base: DisplayBase) -> String {
        let place = self.branch_offset(row, address);
        let value = place.map_or(address.get().into(), |offset| base.apply(offset.get()));
        let wide = wide_display_address(value);
        match place {
            None if self.marks_virtual() => display_address(value, '.', wide),
            _ if wide && value >= 0 => address_digits(value as u64, true),
            _ => display_address(value, '0', wide),
        }
    }
}

/// Where the instruction of an assembler field is.
#[derive(Clone, Copy)]
pub(crate) struct FieldSite {
    pub mode: DecodeMode,
    pub offset: FileOffset,
    pub address: VirtualAddress,
}

impl FieldSite {
    /// The address of the destination at the plain number `number`.
    pub fn target(
        self,
        offsets: CodeOffsets<'_>,
        base: DisplayBase,
        number: i128,
    ) -> Result<i128, AssemblyError> {
        let offset = number - base.delta();
        let address = match offsets {
            CodeOffsets::Virtual => return Ok(number),
            CodeOffsets::Raw(raw) => i128::from(raw.base.get()) + offset,
            CodeOffsets::File(_) | CodeOffsets::Object(..) | CodeOffsets::Map(_) => {
                match offsets.address(offset) {
                    Some(address) => address,
                    // HIEW 8.63 counts such a number from the instruction.
                    None if self.mode.is_x86() => {
                        i128::from(self.address.get()) + offset - i128::from(self.offset.get())
                    }
                    None => return Err(AssemblyError::NoAddress(number)),
                }
            }
        };
        // A plugin checks the address against its own space, so that a number
        // that is too large is refused and not cut to another place.
        if matches!(
            self.mode,
            DecodeMode::X86_64 | DecodeMode::Aarch64 | DecodeMode::Contributed(_)
        ) {
            Ok(address)
        } else {
            Ok(address.rem_euclid(1 << 32))
        }
    }

    /// The address of the data at the plain number `number`. Beside file offsets
    /// the number is one, and an offset without an address is refused.
    pub fn data(
        self,
        offsets: CodeOffsets<'_>,
        base: DisplayBase,
        number: i128,
    ) -> Result<DataAddress, AssemblyError> {
        let offset = number - base.delta();
        let (absolute, relative) = match offsets {
            CodeOffsets::Virtual => (number, number),
            // An operand of 16-bit code counts from a segment.
            _ if self.mode == DecodeMode::X86_16 => (number, number),
            // Without addresses of its own, the code has only numbers.
            CodeOffsets::Raw(raw) if !raw.has_addresses() => {
                (number, i128::from(raw.base.get()) + offset)
            }
            CodeOffsets::Raw(raw) => {
                if !(0..i128::from(raw.len)).contains(&offset) {
                    return Err(AssemblyError::NoAddress(number));
                }
                let address = i128::from(raw.base.get()) + offset;
                (address, address)
            }
            CodeOffsets::File(_) | CodeOffsets::Object(..) | CodeOffsets::Map(_) => {
                let address = offsets
                    .address(offset)
                    .ok_or(AssemblyError::NoAddress(number))?;
                (address, address)
            }
        };
        Ok(DataAddress {
            absolute,
            relative: (self.mode == DecodeMode::X86_64).then_some(relative),
        })
    }
}
