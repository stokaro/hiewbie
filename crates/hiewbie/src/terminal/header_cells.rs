//! The values of header windows over a checked image or over the tolerant
//! reading of a header that strict parsing refused (UX register HDR-05).

use hiewbie_core::formats::{Executable, FieldState};
use ratatui::style::Color;

use super::portable_header::clipped;

/// The color of a stored value that fails its check.
pub(super) const INVALID: Color = Color::Red;

pub(super) fn field(image: &Executable, name: &str) -> Option<u64> {
    image
        .fields
        .iter()
        .find(|field| field.name == name)
        .map(|field| field.value)
}

/// What one header value shows: a checked value, a stored value that fails its
/// check, or hex digits with `??` for the bytes past the end of the file
/// (UX register HDR-05).
#[derive(Clone, Debug, Eq, PartialEq)]
pub(super) enum Cell {
    Value(u64),
    Invalid(u64),
    Missing(String),
}

impl Default for Cell {
    fn default() -> Self {
        Self::Value(0)
    }
}

impl Cell {
    /// The value when it is stored and valid.
    pub(super) fn value(&self) -> Option<u64> {
        match self {
            Self::Value(value) => Some(*value),
            Self::Invalid(_) | Self::Missing(_) => None,
        }
    }

    pub(super) fn is_invalid(&self) -> bool {
        matches!(self, Self::Invalid(_))
    }

    /// Hex digits, at least `width` of them; missing bytes show as `??`.
    pub(super) fn hex(&self, width: usize) -> String {
        match self {
            Self::Value(value) | Self::Invalid(value) => format!("{value:0width$X}"),
            Self::Missing(text) => format!("{text:0>width$}"),
        }
    }
}

/// A header value from the checked image, or from the tolerant reading of a
/// header that strict parsing refused.
pub(super) fn cell(image: &Executable, name: &str) -> Option<Cell> {
    let Some(inspection) = &image.inspection else {
        return field(image, name).map(Cell::Value);
    };
    let field = inspection.field(name)?;
    Some(match (&field.state, field.value()) {
        (FieldState::Available, Some(value)) => Cell::Value(value),
        (FieldState::Invalid(_), Some(value)) => Cell::Invalid(value),
        _ => Cell::Missing(field.hex()),
    })
}

/// The label of the last header row when a loaded extension decodes the
/// file's machine (UX register DEC-02).
pub(super) const DECODER: &str = "Decoder";

/// The name of that decoder and the column where it starts: `column`, where
/// the other values start, or earlier when the name needs more of the cells
/// before `end`.
pub(super) fn decoder_value(decoder: &str, column: usize, end: usize) -> (String, usize) {
    let value = clipped(decoder, end.saturating_sub(DECODER.len() + 2));
    let column = column.min(end.saturating_sub(value.chars().count()));
    (value, column)
}
