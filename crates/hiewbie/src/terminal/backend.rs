use std::io::{self, BufWriter, Write};
use std::ops::Range;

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

/// The longest gap between two changed cells that is written again. A move of
/// the cursor has six to ten bytes.
const LONGEST_GAP: u16 = 6;

/// Send Ratatui's cell diff and final caret position in a single flush.
pub(super) struct EditorBackend<W: Write> {
    inner: CrosstermBackend<BufWriter<W>>,
    cursor_position: Option<Position>,
    cursor_visible: Option<bool>,
    show_cursor: bool,
    suppress_caret: bool,
    theme: Theme,
    /// The cells of the next write, in the colors of the theme.
    cells: Vec<(u16, u16, Cell)>,
    /// The cells that the terminal got since it was cleared, by row.
    shown: Vec<Vec<Option<Cell>>>,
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
            cells: Vec::new(),
            shown: Vec::new(),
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

    /// Collect the changed cells of a frame. A short gap between two of them
    /// gets its unchanged cells, which have fewer bytes than a move of the
    /// cursor. In Hex this is the space between two bytes.
    fn collect<'a>(&mut self, changed: impl Iterator<Item = (u16, u16, &'a Cell)>) {
        self.cells.clear();
        // Some terminals draw a symbol outside ASCII with another width. Only
        // a move of the cursor finds the place of the next cell after it.
        let mut in_place = false;
        for (x, y, cell) in changed {
            let cell = match self.theme {
                Theme::Classic => cell.clone(),
                theme => super::palette::adapted(theme, cell),
            };
            let next = self.cells.last().map(|(x, y, _)| (x + 1, *y));
            if next != Some((x, y)) {
                if let Some((start, row)) = next
                    && in_place
                    && row == y
                {
                    self.fill(start..x, y);
                }
                in_place = true;
            }
            in_place &= cell.symbol().is_ascii();
            self.remember(x, y, &cell);
            self.cells.push((x, y, cell));
        }
    }

    /// Add the cells of a gap if they are known and cost one byte each.
    fn fill(&mut self, gap: Range<u16>, y: u16) {
        if gap.len() > usize::from(LONGEST_GAP) {
            return;
        }
        let Some((_, _, last)) = self.cells.last() else {
            return;
        };
        let style = last.style();
        let columns = usize::from(gap.start)..usize::from(gap.end);
        let Some(shown) = self
            .shown
            .get(usize::from(y))
            .and_then(|row| row.get(columns))
        else {
            return;
        };
        let same = |cell: &Cell| cell.style() == style && cell.symbol().is_ascii();
        if shown.iter().all(|cell| cell.as_ref().is_some_and(same)) {
            let cells = gap.zip(shown.iter().flatten());
            self.cells
                .extend(cells.map(|(x, cell)| (x, y, cell.clone())));
        }
    }

    fn remember(&mut self, x: u16, y: u16, cell: &Cell) {
        let (x, y) = (usize::from(x), usize::from(y));
        if self.shown.len() <= y {
            self.shown.resize(y + 1, Vec::new());
        }
        let row = &mut self.shown[y];
        if row.len() <= x {
            row.resize(x + 1, None);
        }
        row[x] = Some(cell.clone());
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
            self.collect(content);
            self.inner
                .draw(self.cells.iter().map(|(x, y, cell)| (*x, *y, cell)))?;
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
        self.shown.clear();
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
    use ratatui::style::{Color, Style};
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

    /// A terminal of one row that shows `cells`, and the bytes of each frame.
    fn row_frames(rows: &[&str]) -> (Vec<String>, String) {
        let output = Shared::default();
        let area = Rect::new(0, 0, 40, 1);
        let mut terminal = Terminal::with_options(
            EditorBackend::new(output.clone(), false),
            TerminalOptions {
                viewport: Viewport::Fixed(area),
            },
        )
        .unwrap();
        let style = Style::new().fg(Color::Cyan).bg(Color::Blue);
        let mut screen = vec![' '; 40];
        let mut frames = Vec::new();
        for row in rows {
            output.0.replace(Default::default());
            let text = format!("{row:40}");
            terminal
                .draw(|frame| frame.render_widget(Paragraph::new(text).style(style), area))
                .unwrap();
            let bytes = String::from_utf8(output.0.take().0).unwrap();
            // What a terminal does with the moves and the text of the frame.
            let mut column = 0;
            let mut rest = bytes.as_str();
            while let Some(symbol) = rest.chars().next() {
                if let Some(sequence) = rest.strip_prefix("\x1b[") {
                    let end = sequence.find(|c: char| c.is_ascii_alphabetic()).unwrap();
                    if sequence.as_bytes()[end] == b'H' {
                        let place = sequence[..end].split_once(';').unwrap().1;
                        column = place.parse::<usize>().unwrap() - 1;
                    }
                    rest = &sequence[end + 1..];
                } else {
                    screen[column] = symbol;
                    column += 1;
                    rest = &rest[symbol.len_utf8()..];
                }
            }
            assert_eq!(screen.iter().collect::<String>(), format!("{row:40}"));
            frames.push(bytes);
        }
        (frames, screen.into_iter().collect())
    }

    #[test]
    fn a_short_gap_is_written_again_and_a_long_one_is_skipped() {
        let moves = |row: &str, next: &str| {
            let (frames, _) = row_frames(&[row, next]);
            frames[1].matches('H').count()
        };
        // The changed bytes of a Hex row need one move.
        assert_eq!(moves("00 00 00 00 00 00", "11 22 33 44 55 66"), 1);
        assert_eq!(moves("0 abcde 0", "1 abcde 1"), 2);
        assert_eq!(moves("0 abcd 0", "1 abcd 1"), 1);
        // The width of a symbol outside ASCII is not certain.
        assert_eq!(moves("0  0", "\u{263a}  1"), 2);
        assert_eq!(moves("0 \u{263a} 0", "1 \u{263a} 1"), 2);
        assert_eq!(moves("00 0  0", "\u{263a}1 1  1"), 2);
    }

    #[test]
    fn a_cleared_screen_gives_no_cells_for_a_gap() {
        let output = Shared::default();
        let mut backend = EditorBackend::new(output, false);
        let cell = Cell::new("0");
        let row = |places: &[u16]| places.iter().map(|&x| (x, 0, &cell)).collect::<Vec<_>>();
        backend.draw(row(&[0, 1, 2]).into_iter()).unwrap();
        backend.draw(row(&[0, 2]).into_iter()).unwrap();
        assert_eq!(backend.cells.len(), 3);
        backend.clear().unwrap();
        backend.draw(row(&[0, 2]).into_iter()).unwrap();
        assert_eq!(backend.cells.len(), 2);
    }
}
