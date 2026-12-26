//! The values of header windows over a checked image or over the tolerant
//! reading of a header that strict parsing refused (UX register HDR-05).

use hiewbie_core::formats::{Executable, FieldState};
use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::style::Color;
use ratatui::text::{Line, Span};
use ratatui::widgets::Paragraph;

use super::cursor_offsets::column;
use super::escaped_text;
use super::render::{PANEL, dimmed_dialog_at, lower_center_surface};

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

/// The rows of [`HeaderWindow`] below the header's own rows: a rule across the
/// frame, because the decoder belongs to hiewbie and not to the header, and
/// the decoder.
pub(super) const DECODER_ROWS: u16 = 2;

/// The border and the blank row above and below the rows of a header window.
const HEADER_FRAME_ROWS: u16 = 4;

/// Where the decoder's name goes in the row. A longer name takes more cells.
#[derive(Clone, Copy)]
pub(super) enum DecoderColumn {
    /// It starts at this cell.
    Start(u16),
    /// It ends before this cell.
    End(u16),
}

/// The window of an F8 header: the rows of the header, and below them the
/// decoder of the file (UX register DEC-02).
pub(super) struct HeaderWindow<'a> {
    pub width: u16,
    /// The header's own rows.
    pub rows: u16,
    pub title: Line<'a>,
    /// `Decoder` as the window writes its labels.
    pub label: &'a str,
    pub decoder: &'a str,
    pub column: DecoderColumn,
}

impl HeaderWindow<'_> {
    /// Draw the frame and the decoder. Returns the cells of the header's rows.
    pub(super) fn render(self, frame: &mut Frame<'_>, area: Rect) -> Rect {
        let header = self.rows.saturating_add(HEADER_FRAME_ROWS);
        // The title, the message and the key bar stay visible. On a low
        // terminal the decoder gives way for them.
        let height = Some(header.saturating_add(DECODER_ROWS))
            .filter(|height| *height <= area.height.saturating_sub(3))
            .unwrap_or(header);
        let mut surface = lower_center_surface(area, self.width, height);
        // The row above the key bar has the message of the header.
        let message = area.bottom().saturating_sub(2);
        if surface.bottom() > message && surface.y > area.y.saturating_add(1) {
            surface.y -= 1;
        }
        let content = dimmed_dialog_at(frame, area, surface, self.title, PANEL).content;
        let Some(body_height) = content
            .height
            .checked_sub(DECODER_ROWS)
            .filter(|height| *height >= self.rows)
        else {
            return content;
        };
        let body = Rect {
            height: body_height,
            ..content
        };
        // The rule joins the double frame on both sides.
        let rule = Rect::new(
            content.x.saturating_sub(1),
            body.bottom(),
            content.width.saturating_add(2),
            1,
        );
        let line = format!("╟{}╢", "─".repeat(usize::from(content.width)));
        frame.render_widget(Paragraph::new(line).style(PANEL), rule);
        // One blank cell stays at each end of the row and after the label.
        let label = format!(" {} ", self.label);
        let first = label.chars().count();
        let last = usize::from(content.width).saturating_sub(1);
        let value = column(&escaped_text(self.decoder), last.saturating_sub(first), "");
        let value = value.trim_end();
        let len = Span::raw(value).width();
        let start = match self.column {
            DecoderColumn::Start(start) => usize::from(start),
            DecoderColumn::End(end) => usize::from(end).saturating_sub(len),
        }
        .min(last.saturating_sub(len))
        .max(first);
        frame.render_widget(
            Paragraph::new(format!("{label:<start$}{value}")).style(PANEL),
            Rect::new(content.x, rule.bottom(), content.width, 1),
        );
        body
    }
}

/// Join the rule between two columns at `x`, which ends at `row`, to the rule
/// of [`HeaderWindow`] when that is the next row.
pub(super) fn join_column_rule(frame: &mut Frame<'_>, x: u16, row: u16) {
    let below = (x, row.saturating_add(1));
    if let Some(cell) = frame.buffer_mut().cell_mut(below)
        && cell.symbol() == "─"
    {
        cell.set_symbol("┴");
    }
}
