//! The Ctrl+A decoder chooser in the frame of HIEW 8.63's F4 Select mode
//! window (HDR-04): the decoders as rows, a divider, then the settings.

use ratatui::{Frame, layout::Rect, style::Color, widgets::Paragraph};

use super::render::{FOCUSED_ROW, HEADER, chooser_dialog, row};

/// The window width, as in the approved layout: two margin columns, the
/// frame, and 28 cells of rows.
const WIDTH: u16 = 34;
/// The panel and the frame take two rows above and two below the rows.
const CHROME: u16 = 4;

/// A setting that the chooser's function keys change.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum Setting {
    Endian,
    Raw,
    Base,
    ArmRevision,
    Cpu,
}

/// One label and value row; a long label gives way to the value.
pub(super) struct Row {
    pub(super) label: String,
    pub(super) value: String,
}

/// Draw the chooser. The decoder rows scroll when the screen is too short
/// for all of them; the settings always stay visible.
pub(super) fn render(
    frame: &mut Frame<'_>,
    area: Rect,
    decoders: &[Row],
    selected: usize,
    settings: &[Row],
) {
    let rows = decoders
        .len()
        .saturating_add(1)
        .saturating_add(settings.len());
    let height = u16::try_from(rows)
        .unwrap_or(u16::MAX)
        .saturating_add(CHROME);
    let surface = chooser_dialog(frame, area, WIDTH, height, " Decoder ");
    let content = surface.content;
    let inner = usize::from(content.height);
    let visible = inner.saturating_sub(settings.len() + 1).max(1);
    let first = selected.saturating_sub(visible.saturating_sub(1));
    let width = usize::from(content.width);
    for (line, (index, decoder)) in decoders
        .iter()
        .enumerate()
        .skip(first)
        .take(visible)
        .enumerate()
    {
        let style = if index == selected {
            FOCUSED_ROW
        } else {
            HEADER.fg(Color::Blue)
        };
        frame.render_widget(
            Paragraph::new(text(decoder, width)).style(style),
            row(content, line as u16),
        );
    }
    let divider = visible.min(decoders.len()) as u16;
    if divider < content.height {
        // The divider joins the double frame on both sides.
        let rule = Rect::new(
            content.x.saturating_sub(1),
            content.y.saturating_add(divider),
            content.width.saturating_add(2),
            1,
        );
        let line = format!("╟{}╢", "─".repeat(usize::from(content.width)));
        frame.render_widget(Paragraph::new(line).style(HEADER), rule);
    }
    for (line, setting) in settings.iter().enumerate() {
        let y = divider.saturating_add(1).saturating_add(line as u16);
        if y >= content.height {
            break;
        }
        frame.render_widget(
            Paragraph::new(text(setting, width)).style(HEADER),
            row(content, y),
        );
    }
}

/// A row is ` label  value `: the label on the left, the value on the right,
/// one blank cell at each end. The label keeps its first 14 cells; past
/// that a value or label that does not fit ends in `►`.
fn text(row: &Row, width: usize) -> String {
    let inner = width.saturating_sub(2);
    let label_width = row.label.chars().count();
    let kept = label_width.min(LABEL_CELLS);
    let value = clip(
        &row.value,
        inner.saturating_sub(kept + usize::from(kept > 0)),
    );
    let value_width = value.chars().count();
    let label = clip(
        &row.label,
        inner.saturating_sub(value_width + usize::from(value_width > 0)),
    );
    format!(
        " {label:<pad$}{value} ",
        pad = inner.saturating_sub(value_width)
    )
}

/// The cells a label keeps before its value is clipped.
const LABEL_CELLS: usize = 14;

fn clip(text: &str, cells: usize) -> String {
    if text.chars().count() <= cells {
        return text.to_owned();
    }
    let mut clipped: String = text.chars().take(cells.saturating_sub(1)).collect();
    if cells > 0 {
        clipped.push('►');
    }
    clipped
}

#[cfg(test)]
mod tests {
    use super::{Row, text};

    fn row(label: &str, value: &str) -> Row {
        Row {
            label: label.to_owned(),
            value: value.to_owned(),
        }
    }

    #[test]
    fn a_row_puts_the_value_on_the_right_and_clips_what_does_not_fit() {
        assert_eq!(
            text(&row("Auto", "x86-64"), 28),
            " Auto                x86-64 "
        );
        assert_eq!(text(&row("x86-16", ""), 28), " x86-16                     ");
        assert_eq!(
            text(&row("chip8-decoder.chip8", "CHIP-8"), 28),
            " chip8-decoder.chip8 CHIP-8 "
        );
        assert_eq!(
            text(&row("ARM revision", "a-very-long-profile-name"), 28),
            " ARM revision a-very-long-► "
        );
        assert_eq!(
            text(&row("an-extension-with-a-long-name", "Title"), 28),
            " an-extension-with-a► Title "
        );
        assert_eq!(text(&row("a", "b"), 2), "  ");
    }
}
