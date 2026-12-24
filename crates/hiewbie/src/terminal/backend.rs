use std::io::{self, BufWriter, Write};

use ratatui::backend::{Backend, ClearType, CrosstermBackend, WindowSize};
use ratatui::buffer::Cell;
use ratatui::crossterm::{
    cursor::{Hide, MoveTo, Show},
    queue,
    terminal::{BeginSynchronizedUpdate, EndSynchronizedUpdate},
};
use ratatui::layout::{Position, Size};

use crate::settings::Theme;

/// More than the cells of a large window with a color change in each.
const FRAME_BYTES: usize = 256 * 1024;

/// Send Ratatui's cell diff and final caret position in a single flush.
pub(super) struct EditorBackend<W: Write> {
    inner: CrosstermBackend<BufWriter<W>>,
    cursor_position: Option<Position>,
    cursor_visible: Option<bool>,
    show_cursor: bool,
    suppress_caret: bool,
    theme: Theme,
    themed_cells: Vec<(u16, u16, Cell)>,
    /// The terminal holds back the cells of a frame until its end.
    synchronized: bool,
    updating: bool,
}

impl<W: Write> EditorBackend<W> {
    pub(super) fn new(writer: W, synchronized: bool) -> Self {
        Self {
            inner: CrosstermBackend::new(BufWriter::with_capacity(FRAME_BYTES, writer)),
            cursor_position: None,
            cursor_visible: None,
            show_cursor: false,
            suppress_caret: false,
            theme: Theme::Classic,
            themed_cells: Vec::new(),
            synchronized,
            updating: false,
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
            if self.synchronized && !self.updating {
                queue!(self.inner, BeginSynchronizedUpdate)?;
                self.updating = true;
            }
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
        if std::mem::take(&mut self.updating) {
            queue!(self.inner, EndSynchronizedUpdate)?;
        }
        Backend::flush(&mut self.inner)
    }
}

#[cfg(test)]
mod tests {
    use ratatui::{Terminal, TerminalOptions, Viewport, layout::Rect, widgets::Paragraph};
    use std::{cell::RefCell, rc::Rc};

    use super::*;

    #[derive(Clone, Default)]
    struct Shared(Rc<RefCell<(Vec<u8>, usize)>>);

    impl Write for Shared {
        fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
            let mut output = self.0.borrow_mut();
            output.0.extend_from_slice(bytes);
            output.1 += 1;
            Ok(bytes.len())
        }

        fn flush(&mut self) -> io::Result<()> {
            Ok(())
        }
    }

    fn frames(synchronized: bool) -> Vec<(String, usize)> {
        let output = Shared::default();
        let area = Rect::new(0, 0, 320, 54);
        let mut terminal = Terminal::with_options(
            EditorBackend::new(output.clone(), synchronized),
            TerminalOptions {
                viewport: Viewport::Fixed(area),
            },
        )
        .unwrap();
        ["first", "first", "second"]
            .into_iter()
            .map(|text| {
                output.0.replace(Default::default());
                let text = vec![text.repeat(60); 54].join("\n");
                terminal
                    .draw(|frame| frame.render_widget(Paragraph::new(text), area))
                    .unwrap();
                let (bytes, writes) = output.0.take();
                (String::from_utf8(bytes).unwrap(), writes)
            })
            .collect()
    }

    #[test]
    fn a_changed_frame_reaches_the_terminal_as_one_update() {
        for (at, (bytes, writes)) in frames(true).into_iter().enumerate() {
            let count = |text| bytes.matches(text).count();
            let changed = usize::from(at != 1);
            assert_eq!(count("\x1b[?2026h"), changed, "frame {at}");
            assert_eq!(count("\x1b[?2026l"), changed, "frame {at}");
            assert_eq!(bytes.starts_with("\x1b[?2026h"), at != 1);
            assert_eq!(bytes.ends_with("\x1b[?2026l"), at != 1);
            assert!(writes <= 1, "frame {at} took {writes} writes");
        }
        assert!(
            frames(false)
                .iter()
                .all(|(bytes, _)| !bytes.contains("2026"))
        );
    }
}
