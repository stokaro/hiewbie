//! The list window of HIEW 8.63 for lists that HIEW does not have: a cyan
//! window over the view, its state in the lower border and, on the last rows
//! of the view, what the columns have no room for.

use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::style::{Color, Style};
use ratatui::text::Line;
use ratatui::widgets::{Clear, Paragraph};

use super::render::{BASE, FOCUSED_ROW, HEADER, list_surface_layout, popup};
use super::symbol_info::wrap;
use super::symbols::arrowed;

/// An ordinary row: 31h in HIEW 8.63.
pub(super) const ROW: Style = HEADER.fg(Color::Blue);
/// A row that does nothing now, in the color of an inactive caption: 37h.
pub(super) const INACTIVE_ROW: Style = HEADER.fg(Color::Gray);

/// The widest list of texts.
const MAX_WIDTH: u16 = 96;
/// The free rows above a list.
const TOP: u16 = 2;
/// The fewest rows of a window that has a margin around its frame.
const MIN_HEIGHT: u16 = 5;

/// The width of a list whose rows are names and sentences. At 80 columns this
/// is HIEW's widest list, and a wider screen shows more of a row.
pub(super) fn text_width(area: Rect) -> u16 {
    area.width.saturating_sub(4).min(MAX_WIDTH)
}

/// The width of a window over such a list. As in HIEW, the frame of the list
/// stays visible on both sides where the screen has the room.
pub(super) fn child_width(area: Rect) -> u16 {
    let list = text_width(area);
    list.saturating_sub(6).max(list.min(40))
}

/// A list window and the free rows under it.
pub(super) struct ListWindow {
    area: Rect,
    surface: Rect,
}

impl ListWindow {
    /// A centered window from the third row of the screen down to the `notes`
    /// rows above the function bar. A small terminal keeps the window and
    /// loses the notes first.
    pub(super) fn new(area: Rect, width: u16, notes: u16) -> Self {
        let available = area.height.saturating_sub(1);
        let height = available
            .saturating_sub(TOP + notes)
            .max(MIN_HEIGHT)
            .min(available);
        let mut surface = popup(area, width, height);
        surface.y = area.y + (available - height).min(TOP);
        Self { area, surface }
    }

    /// The cells between the corners of the frame.
    pub(super) fn border(&self) -> usize {
        usize::from(self.surface.width).saturating_sub(6)
    }

    /// An upper border with the names of the columns. A label stands over the
    /// cell of the row text that its number names.
    pub(super) fn columns(&self, labels: &[(usize, &str)]) -> String {
        let labels: Vec<_> = labels.iter().map(|&(at, label)| (at + 1, label)).collect();
        super::portable_header::titled(self.border() as u16 + 2, &labels)
    }

    /// The parts of the state that fit into the lower border, and the others
    /// for the note.
    pub(super) fn state(&self, parts: impl IntoIterator<Item = String>) -> (String, Vec<String>) {
        const GAP: &str = "   ";
        let room = self.border();
        let (mut shown, mut others) = (String::new(), Vec::new());
        for part in parts.into_iter().filter(|part| !part.is_empty()) {
            let gap = if shown.is_empty() { "" } else { GAP };
            if Line::raw(shown.as_str()).width() + gap.len() + Line::raw(part.as_str()).width()
                <= room
            {
                shown.push_str(gap);
                shown.push_str(&part);
            } else {
                others.push(part);
            }
        }
        if !shown.is_empty() && Line::raw(shown.as_str()).width() + 2 <= room {
            shown = format!(" {shown} ");
        }
        (shown, others)
    }

    /// Draws the empty window. Its content is the rows, one cell inside the
    /// frame on each side.
    pub(super) fn render<'a>(
        &self,
        frame: &mut Frame<'_>,
        title: impl Into<Line<'a>>,
        state: impl Into<Line<'a>>,
    ) -> super::render::DialogSurface {
        list_surface_layout(frame, self.area, self.surface, title.into(), state.into())
    }

    /// Draws `text` under the window, in the colors of a message of the view.
    /// It ends on the last row. A text that is too long ends with an arrow.
    pub(super) fn note(&self, frame: &mut Frame<'_>, text: &str) {
        let (width, rows) = self.free();
        if !text.is_empty() && width > 0 && rows > 0 {
            self.draw_note(frame, fitted_lines(text, width, rows));
        }
    }

    /// The same for texts with a row of their own.
    pub(super) fn notes(&self, frame: &mut Frame<'_>, texts: &[String]) {
        let (width, rows) = self.free();
        let texts = &texts[texts.len().saturating_sub(rows)..];
        let lines = texts.iter().map(|text| arrowed(text, width)).collect();
        self.draw_note(frame, lines);
    }

    /// The columns and rows under the window.
    fn free(&self) -> (usize, usize) {
        let bottom = self.area.bottom().saturating_sub(1);
        (
            self.area.width.saturating_sub(1).into(),
            bottom.saturating_sub(self.surface.bottom()).into(),
        )
    }

    fn draw_note(&self, frame: &mut Frame<'_>, lines: Vec<String>) {
        let bottom = self.area.bottom().saturating_sub(1);
        let width = self.area.width.saturating_sub(1);
        let top = bottom.saturating_sub(lines.len() as u16);
        for (line, y) in lines.into_iter().zip(top..) {
            let row = Rect::new(self.area.x + 1, y, width, 1);
            frame.render_widget(Clear, row);
            frame.render_widget(Paragraph::new(line).style(BASE.fg(Color::Yellow)), row);
        }
    }
}

/// Up to `rows` lines of `text`. An arrow in the last column marks a cut.
pub(super) fn fitted_lines(text: &str, width: usize, rows: usize) -> Vec<String> {
    let mut lines = wrap(text, width);
    if lines.len() > rows {
        lines.truncate(rows);
        if let Some(last) = lines.last_mut() {
            *last = arrowed(&format!("{last:<width$} "), width);
        }
    }
    lines
}

/// The style of a row.
pub(super) fn row_style(selected: bool) -> Style {
    if selected { FOCUSED_ROW } else { ROW }
}

/// Draws one row of a list. An arrow in the last column marks a cut.
pub(super) fn render_row(frame: &mut Frame<'_>, body: Rect, y: usize, text: &str, style: Style) {
    let area = Rect::new(body.x, body.y + y as u16, body.width, 1).intersection(body);
    frame.render_widget(
        Paragraph::new(arrowed(text, usize::from(body.width))).style(style),
        area,
    );
}

/// The first row of a list that scrolls only as far as the selection needs.
pub(super) fn first_row(selected: usize, rows: usize) -> usize {
    (selected + 1).saturating_sub(rows.max(1))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_window_leaves_rows_for_its_notes_and_keeps_a_small_terminal() {
        let place = |width, height, notes| {
            let window = ListWindow::new(Rect::new(0, 0, width, height), 76, notes);
            let Rect {
                x,
                y,
                width,
                height,
            } = window.surface;
            (x, y, width, height)
        };
        assert_eq!(place(80, 25, 1), (2, 2, 76, 21));
        assert_eq!(place(80, 25, 2), (2, 2, 76, 20));
        assert_eq!(place(100, 35, 1), (12, 2, 76, 31));
        assert_eq!(place(40, 12, 1), (0, 2, 40, 8));
        assert_eq!(place(40, 7, 2), (0, 1, 40, 5));
        assert_eq!(place(23, 5, 1), (0, 0, 23, 4));
    }

    #[test]
    fn the_state_keeps_whole_parts_and_returns_the_rest() {
        let window = ListWindow::new(Rect::new(0, 0, 40, 12), 76, 1);
        let parts = ["1/3", "'Tab' = findings", "Enter opens it", "end"];
        let (shown, rest) = window.state(parts.map(str::to_owned));
        assert_eq!(shown, " 1/3   'Tab' = findings   end ");
        assert_eq!(rest, ["Enter opens it"]);
        assert_eq!(window.state([String::new()]), (String::new(), Vec::new()));
        // A text that fills the border has no blanks beside it.
        let full = "x".repeat(window.border());
        assert_eq!(window.state([full.clone()]), (full, Vec::new()));
    }

    #[test]
    fn a_note_marks_only_a_cut_text() {
        assert_eq!(fitted_lines("one two three", 7, 2), ["one two", "three"]);
        assert_eq!(fitted_lines("one two three", 7, 1), ["one tw→"]);
        assert_eq!(fitted_lines("one fourteen", 9, 1), ["one     →"]);
    }
}
