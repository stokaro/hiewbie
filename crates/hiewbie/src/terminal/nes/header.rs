//! The header field list keeps physical offsets, even for bits sharing byte 6.

use super::{
    ByteSource, Cartridge, Editor, Error, HeaderEdit, HeaderEditField, Input, Panel, Pending,
    TextField,
};
use hiewbie_core::formats::nes::Version;

pub(super) const ROWS: usize = 17;
pub(super) const MIRROR: usize = 6;
pub(super) const BATTERY: usize = 7;
pub(super) const TIMING: usize = 13;

pub(super) const fn byte(row: usize) -> usize {
    if row <= MIRROR { row } else { row - 1 }
}

pub(super) fn field(row: usize, cart: &Cartridge) -> Option<HeaderEditField> {
    match row {
        MIRROR => Some(HeaderEditField::Mirroring),
        BATTERY => Some(HeaderEditField::Battery),
        TIMING if cart.version == Version::Nes2 => Some(HeaderEditField::Timing),
        _ => None,
    }
}

pub(super) fn options(field: HeaderEditField) -> &'static [&'static str] {
    match field {
        HeaderEditField::Mirroring => &["Horizontal", "Vertical"],
        HeaderEditField::Battery => &["No", "Yes"],
        HeaderEditField::Timing => &["NTSC", "PAL", "Multi-region", "Dendy"],
    }
}

pub(super) fn value(cart: &Cartridge, field: HeaderEditField) -> u8 {
    match field {
        HeaderEditField::Mirroring => cart.header[6] & 1,
        HeaderEditField::Battery => (cart.header[6] >> 1) & 1,
        HeaderEditField::Timing => cart.header[12] & 3,
    }
}

#[derive(Clone, Copy)]
pub(super) struct Choice {
    pub(super) field: HeaderEditField,
    pub(super) selected: u8,
}

impl Panel {
    pub(super) fn choose_field(&mut self, numeric: bool) -> Result<(), Error> {
        let field = field(self.field_row, &self.cartridge).ok_or(Error::Unavailable(
            "This header byte is for inspection only",
        ))?;
        let selected = value(&self.cartridge, field);
        if numeric {
            self.input = Some((
                Input::Header(field),
                TextField::extension_argument(&selected.to_string()),
            ));
        } else {
            self.choice = Some(Choice { field, selected });
        }
        Ok(())
    }

    pub(super) fn review_field<S: ByteSource>(
        &mut self,
        editor: &mut Editor<S>,
        choice: Choice,
    ) -> Result<(), Error> {
        self.pending = Some(Pending::Header(HeaderEdit::preview(
            editor.document_mut(),
            &self.cartridge,
            choice.field,
            choice.selected,
        )?));
        Ok(())
    }
}
