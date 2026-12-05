use std::io::{self, BufWriter, Write};

use ratatui::backend::{Backend, ClearType, CrosstermBackend, WindowSize};
use ratatui::buffer::Cell;
use ratatui::crossterm::{
    cursor::{Hide, MoveTo, Show},
    queue,
};
use ratatui::layout::{Position, Size};

use crate::settings::Theme;

/// Send Ratatui's cell diff and final caret position in a single flush.
pub(super) struct EditorBackend<W: Write> {
    inner: CrosstermBackend<BufWriter<W>>,
    cursor_position: Option<Position>,
    cursor_visible: Option<bool>,
    show_cursor: bool,
    suppress_caret: bool,
    theme: Theme,
    themed_cells: Vec<(u16, u16, Cell)>,
}

impl<W: Write> EditorBackend<W> {
    pub(super) fn new(writer: W) -> Self {
        Self {
            inner: CrosstermBackend::new(BufWriter::new(writer)),
            cursor_position: None,
            cursor_visible: None,
            show_cursor: false,
            suppress_caret: false,
            theme: Theme::Classic,
            themed_cells: Vec::new(),
        }
    }

    pub(super) fn set_theme(&mut self, theme: Theme) {
        self.theme = theme;
    }

    pub(super) fn suppress_caret_for_frame(&mut self) {
        self.suppress_caret = true;
    }
}

impl<W: Write> Backend for EditorBackend<W> {
    type Error = io::Error;

    fn draw<'a, I>(&mut self, content: I) -> io::Result<()>
    where
        I: Iterator<Item = (u16, u16, &'a Cell)>,
    {
        let mut content = content.peekable();
        if content.peek().is_some() {
            // Writing a cell advances the physical cursor.
            self.cursor_position = None;
            if self.theme == Theme::Classic {
                self.inner.draw(content)?;
            } else {
                self.themed_cells.clear();
                self.themed_cells.extend(
                    content.map(|(x, y, cell)| (x, y, super::palette::adapted(self.theme, cell))),
                );
                self.inner
                    .draw(self.themed_cells.iter().map(|(x, y, cell)| (*x, *y, cell)))?;
            }
        }
        Ok(())
    }

    fn hide_cursor(&mut self) -> io::Result<()> {
        self.show_cursor = false;
        Ok(())
    }

    fn show_cursor(&mut self) -> io::Result<()> {
        self.show_cursor = true;
        Ok(())
    }

    fn get_cursor_position(&mut self) -> io::Result<Position> {
        self.flush()?;
        self.inner.get_cursor_position()
    }

    fn set_cursor_position<P: Into<Position>>(&mut self, position: P) -> io::Result<()> {
        let position = position.into();
        if self.cursor_position != Some(position) {
            queue!(self.inner, MoveTo(position.x, position.y))?;
            self.cursor_position = Some(position);
        }
        Ok(())
    }

    fn clear(&mut self) -> io::Result<()> {
        self.clear_region(ClearType::All)
    }

    fn clear_region(&mut self, region: ClearType) -> io::Result<()> {
        // A resize or resume can invalidate the terminal's cursor state.
        self.cursor_position = None;
        self.cursor_visible = None;
        self.inner.clear_region(region)
    }

    fn size(&self) -> io::Result<Size> {
        self.inner.size()
    }

    fn window_size(&mut self) -> io::Result<WindowSize> {
        self.inner.window_size()
    }

    fn flush(&mut self) -> io::Result<()> {
        // Ratatui requests visibility on every frame. Send it only on a
        // transition and after any cursor move already queued for the frame.
        let suppress = std::mem::take(&mut self.suppress_caret);
        let visible = self.show_cursor && !suppress;
        if self.cursor_visible != Some(visible) {
            if visible {
                queue!(self.inner, Show)?;
            } else {
                queue!(self.inner, Hide)?;
            }
            self.cursor_visible = Some(visible);
        }
        Backend::flush(&mut self.inner)
    }
}
