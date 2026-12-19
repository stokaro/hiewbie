//! The values of header windows over a checked image or over the tolerant
//! reading of a header that strict parsing refused (UX register HDR-05).

use hiewbie_core::formats::{Executable, FieldState};
use ratatui::style::Color;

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
