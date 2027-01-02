//! The pixels view of an extension (ADR 0015, pixels point 1).
//!
//! A pixels view is a resident view whose reports draw a grid of palette
//! indices. Each character shows two cells of a column with a half block,
//! the upper cell in its foreground color and the lower one in its
//! background color. The host owns the cell cursor; a printable key goes to
//! the plugin with the cell, and its reply may propose bytes that the
//! extension review decides.

use hiewbie_core::extensions::{Decision, Permission, ProposedEdit};
use hiewbie_core::pixels::{CellCursor, PixelGrid};
use hiewbie_core::{ByteSource, Command, FileOffset};
use ratatui::{
    Frame,
    crossterm::event::{KeyCode, KeyEvent, KeyModifiers},
    layout::Rect,
    style::{Color, Style},
    text::{Line, Span},
    widgets::Paragraph,
};

use super::{
    Dialog, ExtensionPicker, PANEL, ResidentExtension, Results, Ui, UiAction, escaped_text, row,
};
use crate::terminal::mouse::ListGesture;

/// The grid of a pixels view and what the host shows of it.
#[derive(Default)]
pub(in crate::terminal) struct PixelView {
    pub(in crate::terminal) grid: PixelGrid,
    pub(in crate::terminal) cursor: CellCursor,
    /// The first column and the first character row on screen. A character
    /// row shows two rows of cells.
    left: u16,
    top: u16,
    /// Columns and character rows of the last frame.
    shown: (u16, u16),
    /// The grid and the module's message before the reply to a key showed a
    /// proposal, until the user decides about it.
    before: Option<(PixelGrid, Option<String>)>,
    /// What became of the last proposal, until the next key in the view.
    pub(super) notice: Option<String>,
}

/// What a character of the grid shows.
const HALF_BLOCK: &str = "▀";

impl PixelView {
    pub(super) fn new(grid: PixelGrid) -> Self {
        Self {
            grid,
            ..Self::default()
        }
    }

    /// Show a new grid; the cursor stays on the same cell when it can.
    pub(super) fn replace(&mut self, grid: PixelGrid) {
        self.cursor = self.cursor.fit(&grid);
        self.grid = grid;
    }

    /// Show the grid of a reply that proposes bytes. Discarding the proposal
    /// shows the grid and the `message` before it again.
    pub(super) fn preview(&mut self, grid: PixelGrid, message: Option<String>) {
        let before = std::mem::replace(&mut self.grid, grid);
        self.before.get_or_insert((before, message));
        self.cursor = self.cursor.fit(&self.grid);
    }

    /// The proposal was applied: the preview is the document now.
    pub(super) fn keep(&mut self) {
        self.before = None;
    }

    /// The proposal was discarded. Returns the message from before it.
    pub(super) fn restore(&mut self) -> Option<Option<String>> {
        let (before, message) = self.before.take()?;
        self.replace(before);
        Some(message)
    }

    /// Move the cursor. Returns false for a key that does not move it.
    fn step(&mut self, key: KeyCode) -> bool {
        let page = i32::from(self.shown.1.max(1)) * 2;
        let (dx, dy) = match key {
            KeyCode::Left => (-1, 0),
            KeyCode::Right => (1, 0),
            KeyCode::Up => (0, -1),
            KeyCode::Down => (0, 1),
            KeyCode::PageUp => (0, -page),
            KeyCode::PageDown => (0, page),
            KeyCode::Home => (-i32::from(self.cursor.x), 0),
            KeyCode::End => (i32::from(self.grid.width()), 0),
            _ => return false,
        };
        self.cursor = self.cursor.step(dx, dy, &self.grid);
        true
    }

    /// The line under the grid: the cell, its palette index and its bytes.
    pub(super) fn cell_line(&self) -> String {
        let CellCursor { x, y } = self.cursor;
        let Some(index) = self.grid.index(x, y) else {
            return "No cells".into();
        };
        match self.grid.range_at(x, y) {
            Some(range) => format!("Cell {x},{y} = {index:X}  FO {:08X}", range.offset.get()),
            None => format!("Cell {x},{y} = {index:X}  no bytes"),
        }
    }

    /// The line the module did not fill with a message.
    pub(super) fn size_line(&self) -> String {
        format!("{} x {} cells", self.grid.width(), self.grid.height())
    }

    /// Keep the cursor on screen in an area of `columns` by `rows`
    /// characters.
    fn scroll(&mut self, columns: u16, rows: u16) {
        self.shown = (columns, rows);
        let character_rows = self.grid.height().div_ceil(2);
        let fit = |first: &mut u16, at: u16, shown: u16, count: u16| {
            *first = (*first).min(count.saturating_sub(shown));
            if at < *first {
                *first = at;
            } else if shown > 0 && at >= *first + shown {
                *first = at + 1 - shown;
            }
        };
        fit(&mut self.left, self.cursor.x, columns, self.grid.width());
        fit(&mut self.top, self.cursor.y / 2, rows, character_rows);
    }

    /// Draw the grid into `area`. The selected cell shows in black or white,
    /// whichever stands out from its color.
    pub(super) fn render(&mut self, frame: &mut Frame<'_>, area: Rect) {
        self.scroll(area.width, area.height);
        let color = |x: u16, y: u16| {
            let [r, g, b] = self.grid.cell_color(x, y)?;
            Some(if (x, y) == (self.cursor.x, self.cursor.y) {
                contrast([r, g, b])
            } else {
                Color::Rgb(r, g, b)
            })
        };
        for line in 0..area.height {
            let upper = (self.top + line) * 2;
            let mut spans = Vec::with_capacity(usize::from(area.width));
            for column in 0..area.width {
                let x = self.left + column;
                match (color(x, upper), color(x, upper + 1)) {
                    (Some(top), bottom) => spans.push(Span::styled(
                        HALF_BLOCK,
                        Style::new()
                            .fg(top)
                            .bg(bottom.unwrap_or(PANEL.bg.unwrap_or(Color::Reset))),
                    )),
                    (None, _) => spans.push(Span::styled(" ", PANEL)),
                }
            }
            frame.render_widget(
                Paragraph::new(Line::from(spans)).style(PANEL),
                row(area, line),
            );
        }
    }

    /// The cell under a click at `column` of character row `line`: the upper
    /// cell, or the cursor when it is already in that character.
    fn cell_at(&self, column: u16, line: usize) -> CellCursor {
        let x = self.left.saturating_add(column);
        let upper = u16::try_from(line).unwrap_or(u16::MAX).saturating_mul(2);
        let cursor = if self.cursor.x == x && self.cursor.y / 2 * 2 == upper {
            self.cursor
        } else {
            CellCursor { x, y: upper }
        };
        cursor.fit(&self.grid)
    }

    /// The first character row on screen and the number of character rows,
    /// for the pointer.
    pub(super) fn lines(&self) -> (usize, usize) {
        (
            usize::from(self.top),
            usize::from(self.grid.height().div_ceil(2)),
        )
    }
}

/// Black on a light color, white on a dark one.
fn contrast([r, g, b]: [u8; 3]) -> Color {
    let luma = 299 * u32::from(r) + 587 * u32::from(g) + 114 * u32::from(b);
    if luma > 140_000 {
        Color::Rgb(0, 0, 0)
    } else {
        Color::Rgb(255, 255, 255)
    }
}

impl<S: ByteSource> Ui<S> {
    /// Keys of a focused pixels view: the arrows, PageUp, PageDown, Home and
    /// End move the cell cursor, Enter goes to the bytes of the cell, and a
    /// printable key goes to the plugin.
    pub(super) fn pixel_key(
        &mut self,
        mut resident: Box<ResidentExtension>,
        key: KeyEvent,
    ) -> UiAction {
        let Some(pixels) = resident.pixels.as_mut() else {
            self.extension_resident = Some(resident);
            return UiAction::Continue;
        };
        pixels.notice = None;
        match (key.code, key.modifiers) {
            (KeyCode::Esc | KeyCode::Tab, KeyModifiers::NONE) => {
                resident.focused = false;
                self.extension_resident = Some(resident);
                self.schedule_resident_extension();
                UiAction::Continue
            }
            (code, KeyModifiers::NONE) if pixels.step(code) => {
                self.extension_resident = Some(resident);
                UiAction::Continue
            }
            (KeyCode::Enter, KeyModifiers::NONE) => {
                let CellCursor { x, y } = pixels.cursor;
                let Some(offset) = pixels.grid.range_at(x, y).map(|range| range.offset) else {
                    self.extension_resident = Some(resident);
                    self.notice("This cell has no bytes");
                    return UiAction::Continue;
                };
                // As in the other resident views, the editor takes the keys.
                resident.focused = false;
                self.extension_resident = Some(resident);
                match self.dispatch_checked(Command::GotoFileTarget(offset)) {
                    Ok(action) => {
                        self.top = self.editor.cursor().get();
                        self.hex_unaligned = false;
                        action
                    }
                    Err(error) => {
                        self.notice(error.to_string());
                        UiAction::Continue
                    }
                }
            }
            (KeyCode::Char(character), KeyModifiers::NONE | KeyModifiers::SHIFT) => {
                self.extension_resident = Some(resident);
                self.start_resident_action(character);
                UiAction::Continue
            }
            _ => {
                self.extension_resident = Some(resident);
                UiAction::Continue
            }
        }
    }

    /// A click selects a cell, a double click goes to its bytes and the wheel
    /// moves the cursor two rows.
    pub(super) fn pixel_gesture(&mut self, gesture: ListGesture, column: u16) -> Option<UiAction> {
        let resident = self.extension_resident.as_mut()?;
        let pixels = resident.pixels.as_mut()?;
        resident.focused = true;
        match gesture {
            ListGesture::Select(line) => {
                pixels.cursor = pixels.cell_at(column, line);
                Some(UiAction::Continue)
            }
            ListGesture::Activate(line) => {
                pixels.cursor = pixels.cell_at(column, line);
                self.resident_key(KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE))
            }
            ListGesture::Scroll(forward) => {
                pixels.cursor = pixels
                    .cursor
                    .step(0, if forward { 2 } else { -2 }, &pixels.grid);
                Some(UiAction::Continue)
            }
            ListGesture::Close => {
                self.resident_key(KeyEvent::new(KeyCode::Esc, KeyModifiers::NONE))
            }
        }
    }

    /// The reply to a key proposed bytes. The extension's decision for edits
    /// applies or discards them; otherwise the review asks, over the view
    /// that shows the cells as they would be.
    pub(super) fn review_cells(
        &mut self,
        edited: hiewbie_core::extensions::Edited,
        revision: hiewbie_core::DocumentRevision,
    ) {
        let Some(resident) = &self.extension_resident else {
            return;
        };
        let manifest = resident.results.manifest.clone();
        let message = resident.results.message.clone();
        if let Some(reason) = self.editor.extension_edit_blocker(&manifest) {
            self.discard_cells(format!("Proposed changes discarded: {reason}"));
            return;
        }
        let proposal = match ProposedEdit::new(
            self.editor.document_mut(),
            FileOffset::new(0),
            revision.clone(),
            Vec::new(),
            edited,
        ) {
            Ok(Some(proposal)) => proposal,
            Ok(None) => {
                self.discard_cells(
                    message
                        .as_deref()
                        .map_or_else(|| "The cells already have these bytes".into(), escaped_text),
                );
                return;
            }
            Err(error) => {
                self.discard_cells(format!("Proposed changes discarded: {error}"));
                return;
            }
        };
        match self.extension_grants.decision(&manifest, Permission::Edits) {
            Some(Decision::Allow) => {
                let allowed = format!("; {} edits allowed until unload", manifest.name);
                self.apply_cells(&proposal, &allowed);
            }
            Some(Decision::Deny) => {
                self.discard_cells("Proposed changes discarded: edits denied until unload".into());
            }
            None => {
                let Some(selected) = (0..self.extensions.len())
                    .find(|&index| self.extensions.id(index) == Some(manifest.id.as_str()))
                else {
                    self.discard_cells("The extension is no longer loaded".into());
                    return;
                };
                let results = Results::review(manifest, revision, proposal, message);
                self.dialog = Some(Dialog::Extensions(ExtensionPicker {
                    selected,
                    cells: true,
                    results: Some(Box::new(results)),
                    ..ExtensionPicker::default()
                }));
            }
        }
    }

    /// Stage the bytes the reply to a key proposed, as one undoable step.
    pub(super) fn apply_cells(&mut self, proposal: &ProposedEdit, allowed: &str) {
        match self.stage_edit(|editor| editor.apply_extension_field_edit(proposal)) {
            Ok(()) => {
                if let Some(pixels) = self
                    .extension_resident
                    .as_mut()
                    .and_then(|resident| resident.pixels.as_mut())
                {
                    pixels.keep();
                }
                self.tell_cells(format!(
                    "{}{allowed}; F9 saves, Ctrl+Z undoes",
                    proposal.staged()
                ));
            }
            Err(error) => self.discard_cells(error),
        }
    }

    /// Show the grid from before the proposal and say why it is gone.
    pub(super) fn discard_cells(&mut self, message: String) {
        if let Some(resident) = self.extension_resident.as_mut()
            && let Some(before) = resident.pixels.as_mut().and_then(|pixels| pixels.restore())
        {
            resident.results.message = before;
        }
        self.tell_cells(message);
    }

    /// Say it in the view and in the editor's message line.
    fn tell_cells(&mut self, message: String) {
        if let Some(pixels) = self
            .extension_resident
            .as_mut()
            .and_then(|resident| resident.pixels.as_mut())
        {
            pixels.notice = Some(escaped_text(&message));
        }
        self.notice(message);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use hiewbie_core::pixels::GridBuilder;

    fn grid(width: u16, height: u16) -> PixelGrid {
        let mut grid = GridBuilder::default();
        grid.color(0, [0, 0, 0]).unwrap();
        grid.color(1, [0xff, 0xff, 0xff]).unwrap();
        for y in 0..height {
            let cells: Vec<u8> = (0..width).map(|x| ((x + y) % 2) as u8).collect();
            grid.row(y, &cells).unwrap();
        }
        grid.finish().unwrap()
    }

    #[test]
    fn the_cursor_moves_by_cells_pages_and_rows() {
        let mut view = PixelView::new(grid(40, 40));
        view.scroll(10, 5);
        assert!(view.step(KeyCode::Right));
        assert!(view.step(KeyCode::Down));
        assert_eq!(view.cursor, CellCursor { x: 1, y: 1 });
        assert!(view.step(KeyCode::PageDown));
        assert_eq!(view.cursor, CellCursor { x: 1, y: 11 });
        assert!(view.step(KeyCode::End));
        assert_eq!(view.cursor.x, 39);
        assert!(view.step(KeyCode::Home));
        assert_eq!(view.cursor.x, 0);
        assert!(view.step(KeyCode::PageUp));
        assert_eq!(view.cursor.y, 1);
        assert!(!view.step(KeyCode::Enter));
    }

    #[test]
    fn the_screen_follows_the_cursor() {
        let mut view = PixelView::new(grid(40, 40));
        view.cursor = CellCursor { x: 25, y: 31 };
        view.scroll(10, 5);
        assert_eq!((view.left, view.top), (16, 11));
        view.cursor = CellCursor { x: 0, y: 0 };
        view.scroll(10, 5);
        assert_eq!((view.left, view.top), (0, 0));
        // A grid smaller than the area does not scroll.
        let mut small = PixelView::new(grid(4, 3));
        small.cursor = CellCursor { x: 3, y: 2 };
        small.scroll(10, 5);
        assert_eq!((small.left, small.top), (0, 0));
        assert_eq!(small.lines(), (0, 2));
    }

    #[test]
    fn a_click_picks_the_upper_cell_unless_the_cursor_is_there() {
        let mut view = PixelView::new(grid(8, 8));
        assert_eq!(view.cell_at(3, 2), CellCursor { x: 3, y: 4 });
        view.cursor = CellCursor { x: 3, y: 5 };
        assert_eq!(view.cell_at(3, 2), CellCursor { x: 3, y: 5 });
        assert_eq!(view.cell_at(30, 30), CellCursor { x: 7, y: 7 });
    }

    #[test]
    fn a_preview_returns_to_the_grid_before_it() {
        let mut view = PixelView::new(grid(2, 2));
        view.preview(grid(3, 1), Some("first".into()));
        view.preview(grid(4, 1), Some("second".into()));
        assert_eq!(view.grid.width(), 4);
        assert_eq!(view.restore(), Some(Some("first".into())));
        assert_eq!(view.grid.width(), 2);
        view.preview(grid(3, 1), None);
        view.keep();
        assert_eq!(view.restore(), None);
        assert_eq!(view.grid.width(), 3);
        assert_eq!(view.cell_line(), "Cell 0,0 = 0  no bytes");
        assert_eq!(view.size_line(), "3 x 1 cells");
        assert_eq!(PixelView::default().cell_line(), "No cells");
        assert_eq!(contrast([0xff, 0xff, 0xff]), Color::Rgb(0, 0, 0));
        assert_eq!(contrast([0, 0, 0x80]), Color::Rgb(255, 255, 255));
    }
}
