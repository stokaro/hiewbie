use std::collections::VecDeque;
use std::ops::Range;

use hiewbie_core::{ByteSource, Command, Document, Error, FileOffset, MAX_READ_BYTES};
use ratatui::Frame;
use ratatui::buffer::CellWidth;
use ratatui::crossterm::event::{KeyCode, KeyEvent};
use ratatui::layout::{Margin, Rect};
use ratatui::style::Color;
use ratatui::text::Line;
use ratatui::widgets::Paragraph;
use unicode_segmentation::UnicodeSegmentation;

use super::hex_view::{BYTE_BODY, pc_glyph, scrollbar_track};
use super::render::{FOCUSED_ROW, HEADER, MARK, dialog_surface};
use super::text_encoding::{TextDecoder, TextEncoding};
use super::{Dialog, Ui, UiAction, unsafe_terminal_character};

const LINE_COLUMNS: usize = 512;
const ROW_BYTES: usize = LINE_COLUMNS + 2;
const UTF8_ROW_BYTES: usize = LINE_COLUMNS * 4 + 4;
const TEXT_SAMPLE_BYTES: usize = 4096;
const ROW_LOOKAHEAD: usize = 4;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum LineFeed {
    Auto,
    CrLf,
    Cr,
    Lf,
    Null,
}

impl LineFeed {
    const ALL: [Self; 4] = [Self::CrLf, Self::Cr, Self::Lf, Self::Null];
    pub(super) const LABELS: [&str; 4] = ["CR/LF", "CR", "LF", "NULL"];

    fn len_at(self, bytes: &[u8]) -> usize {
        match (self, bytes) {
            (Self::Auto | Self::CrLf, [b'\r', b'\n', ..]) => 2,
            (Self::Auto, [b'\r' | b'\n', ..]) => 1,
            (Self::Cr, [b'\r', ..]) | (Self::Lf, [b'\n', ..]) | (Self::Null, [0, ..]) => 1,
            _ => 0,
        }
    }

    pub(super) fn index(self) -> usize {
        Self::ALL.iter().position(|mode| *mode == self).unwrap_or(0)
    }
}

#[derive(Clone, Copy)]
struct TextOptions {
    line_feed: LineFeed,
    wrap: bool,
    tabs: bool,
    utf8: bool,
}

impl TextOptions {
    fn detect(bytes: &[u8], sample_cut: bool) -> Self {
        let sample = &bytes[..bytes.len().min(TEXT_SAMPLE_BYTES)];
        let sample_cut = sample_cut || sample.len() < bytes.len();
        let utf8_text = match std::str::from_utf8(sample) {
            Ok(text) => Some(text),
            Err(error) if sample_cut && error.error_len().is_none() => {
                std::str::from_utf8(&sample[..error.valid_up_to()]).ok()
            }
            Err(_) => None,
        }
        .is_some_and(|text| {
            text.chars()
                .all(|character| matches!(character, '\t' | '\r' | '\n') || !character.is_control())
        });
        let pc_text = sample
            .iter()
            .all(|byte| matches!(byte, b'\t' | b'\r' | b'\n' | 0x20..=0x7e | 0x80..=0xff));
        let line_feed = if utf8_text || pc_text {
            match sample.iter().position(|byte| matches!(byte, b'\r' | b'\n')) {
                Some(index) if bytes[index..].starts_with(b"\r\n") => LineFeed::CrLf,
                Some(index) if bytes[index] == b'\n' => LineFeed::Lf,
                Some(_) => LineFeed::Cr,
                None => LineFeed::Auto,
            }
        } else {
            LineFeed::CrLf
        };
        Self {
            line_feed,
            wrap: !utf8_text,
            tabs: utf8_text,
            utf8: utf8_text,
        }
    }
}

pub(super) struct TextView {
    pub(super) encoding: TextEncoding,
    options: Option<TextOptions>,
    columns: usize,
    horizontal: usize,
}

impl Default for TextView {
    fn default() -> Self {
        Self {
            encoding: TextEncoding::default(),
            options: None,
            columns: 79,
            horizontal: 0,
        }
    }
}

impl TextView {
    fn layout(&self, options: TextOptions) -> TextLayout<'_> {
        TextLayout {
            options,
            decoder: self.encoding.decoder(options.utf8),
            columns: if options.wrap {
                self.columns
            } else {
                LINE_COLUMNS
            },
        }
    }

    pub(super) fn utf8_detected(&self) -> bool {
        self.options.is_some_and(|options| options.utf8)
    }

    pub(super) fn restore_horizontal(&mut self, column: u16) {
        self.horizontal = usize::from(column).min(LINE_COLUMNS - 1);
    }

    pub(super) fn horizontal(&self) -> Option<usize> {
        self.options
            .filter(|options| !options.wrap)
            .map(|_| self.horizontal)
    }
}

enum Unit<'a> {
    Byte(u8),
    Unicode(&'a str),
}

enum Glyph<'a> {
    Tab,
    Single(char),
    Unicode(&'a str),
}

impl<'a> Unit<'a> {
    fn len(&self) -> usize {
        match self {
            Self::Byte(_) => 1,
            Self::Unicode(text) => text.len(),
        }
    }

    fn glyph(self, decoder: TextDecoder<'_>) -> Glyph<'a> {
        match self {
            Self::Byte(byte) => Glyph::Single(decoder.glyph(byte)),
            Self::Unicode(text) => match text.as_bytes() {
                [ascii] => Glyph::Single(pc_glyph(*ascii)),
                _ if text.contains(unsafe_terminal_character) || text.cell_width() == 0 => {
                    Glyph::Single('�')
                }
                _ => Glyph::Unicode(text),
            },
        }
    }
}

impl Glyph<'_> {
    fn columns(&self, column: usize) -> usize {
        match self {
            Self::Tab => 8 - column % 8,
            Self::Single(_) => 1,
            Self::Unicode(text) => usize::from(text.cell_width()),
        }
    }
}

struct TextLayout<'a> {
    options: TextOptions,
    columns: usize,
    decoder: TextDecoder<'a>,
}

struct TextReadWindow {
    bytes: Vec<u8>,
    start: u64,
    limit: usize,
    row_read: usize,
}

impl TextReadWindow {
    fn new(rows: usize, row_bytes: usize) -> Self {
        let row_read = row_bytes + ROW_LOOKAHEAD;
        Self {
            bytes: Vec::new(),
            start: 0,
            limit: (rows * row_read).min(MAX_READ_BYTES),
            row_read,
        }
    }

    fn row<S: ByteSource>(
        &mut self,
        document: &mut Document<S>,
        offset: u64,
    ) -> Result<&[u8], Error> {
        let available = document.len().saturating_sub(offset);
        if available == 0 {
            return Ok(&[]);
        }
        let index = offset - self.start;
        let needed = available.min(self.row_read as u64);
        if index + needed <= self.bytes.len() as u64 {
            return Ok(&self.bytes[index as usize..]);
        }

        // Start the next read at the next complete row. Keep enough lookahead
        // to recognize a CRLF or UTF-8 sequence at the end of the window.
        self.start = offset;
        self.bytes
            .resize(available.min(self.limit as u64) as usize, 0);
        let count = document.read_at(FileOffset::new(offset), &mut self.bytes)?;
        self.bytes.truncate(count);
        Ok(&self.bytes)
    }
}

impl TextLayout<'_> {
    fn row_bytes(&self) -> usize {
        if self.decoder.is_utf8() {
            UTF8_ROW_BYTES
        } else {
            ROW_BYTES
        }
    }

    fn consume<'a>(
        &self,
        bytes: &'a [u8],
        emit: impl FnMut(Range<usize>, Range<usize>, Glyph<'a>),
    ) -> usize {
        let limit = self.row_bytes().min(bytes.len());
        let bytes = &bytes[..bytes.len().min(limit + ROW_LOOKAHEAD)];
        if self.decoder.is_utf8() && !bytes.is_ascii() {
            let units = bytes.utf8_chunks().flat_map(|chunk| {
                let graphemes = chunk.valid().graphemes(true).flat_map(|grapheme| {
                    // Unicode groups CRLF. The explicit CR and LF modes still
                    // have to see each byte independently.
                    if grapheme == "\r\n" {
                        [Some(Unit::Byte(b'\r')), Some(Unit::Byte(b'\n'))]
                    } else {
                        [Some(Unit::Unicode(grapheme)), None]
                    }
                    .into_iter()
                    .flatten()
                });
                graphemes.chain(chunk.invalid().iter().copied().map(Unit::Byte))
            });
            self.consume_units(bytes, limit, units, emit)
        } else {
            self.consume_units(bytes, limit, bytes.iter().copied().map(Unit::Byte), emit)
        }
    }

    fn consume_units<'a>(
        &self,
        bytes: &[u8],
        limit: usize,
        units: impl Iterator<Item = Unit<'a>>,
        mut emit: impl FnMut(Range<usize>, Range<usize>, Glyph<'a>),
    ) -> usize {
        let mut index = 0;
        let mut column = 0;
        for unit in units {
            if index >= limit {
                break;
            }
            let ending = self.options.line_feed.len_at(&bytes[index..]);
            if ending != 0 {
                return index + ending;
            }
            if column == self.columns {
                break;
            }
            let end = index + unit.len();
            if matches!(unit, Unit::Unicode("\u{feff}")) {
                index = end;
                continue;
            }
            let glyph = if bytes[index] == b'\t' && self.options.tabs {
                Glyph::Tab
            } else {
                unit.glyph(self.decoder)
            };
            let next = column + glyph.columns(column);
            if next > self.columns && matches!(glyph, Glyph::Unicode(_)) && column != 0 {
                break;
            }
            let next = next.min(self.columns);
            emit(index..end, column..next, glyph);
            index = end;
            column = next;
        }
        index
    }

    fn next(&self, bytes: &[u8]) -> usize {
        self.consume(bytes, |_, _, _| {})
    }

    fn move_forward<S: ByteSource>(
        &self,
        document: &mut Document<S>,
        mut offset: u64,
        count: usize,
    ) -> Result<u64, Error> {
        let mut window = TextReadWindow::new(count, self.row_bytes());
        let length = document.len();
        for _ in 0..count {
            let next = offset + self.next(window.row(document, offset)?) as u64;
            if next == offset || next >= length {
                break;
            }
            offset = next;
        }
        Ok(offset)
    }

    fn move_backward<S: ByteSource>(
        &self,
        document: &mut Document<S>,
        mut offset: u64,
        mut count: usize,
    ) -> Result<u64, Error> {
        let row_read = self.row_bytes() + ROW_LOOKAHEAD;
        // Reserve one additional row for finding a preceding line boundary.
        let rows_per_read = (MAX_READ_BYTES - ROW_LOOKAHEAD) / row_read - 1;
        let mut data = Vec::new();
        while count > 0 && offset > 0 {
            let batch = count.min(rows_per_read);
            let distance = offset.min(((batch + 1) * row_read) as u64) as usize;
            let start = offset - distance as u64;
            data.resize(distance + ROW_LOOKAHEAD, 0);
            let size = document.read_at(FileOffset::new(start), &mut data)?;
            offset = start + self.previous(&data[..size], distance, batch, start == 0) as u64;
            count -= batch;
        }
        Ok(offset)
    }

    fn previous(&self, bytes: &[u8], at: usize, count: usize, start_of_file: bool) -> usize {
        // If the read starts in an unfinished physical line, skip to the first
        // known boundary. With no boundary in range, align from the current row.
        let first = if start_of_file {
            0
        } else {
            (0..at)
                .find_map(|index| {
                    let ending = self.options.line_feed.len_at(&bytes[index..at]);
                    (ending != 0 && index + ending < at).then_some(index + ending)
                })
                .unwrap_or(at.saturating_sub(count * self.columns))
        };
        let mut starts = VecDeque::with_capacity(count);
        let mut row = first;
        while row < at {
            if starts.len() == count {
                starts.pop_front();
            }
            starts.push_back(row);
            row += self.next(&bytes[row..]);
        }
        starts.front().copied().unwrap_or(0)
    }
}

impl<S: ByteSource> Ui<S> {
    pub(super) fn text_navigation(&self) -> bool {
        self.editor.mode() == hiewbie_core::ViewMode::Text && !self.editor.is_editing()
    }

    pub(super) fn prepare_text(&mut self, area: Rect) {
        self.text.columns = usize::from(area.width.saturating_sub(1)).clamp(1, LINE_COLUMNS);
        self.visible_rows = usize::from(area.height.saturating_sub(2)).max(1);
        self.text_options();
    }

    fn text_options(&mut self) -> TextOptions {
        *self.text.options.get_or_insert_with(|| {
            let mut sample = [0; TEXT_SAMPLE_BYTES + ROW_LOOKAHEAD];
            let length = self.editor.document().len();
            let count = self
                .editor
                .document_mut()
                .read_at(FileOffset::new(0), &mut sample);
            count.map_or_else(
                |_| TextOptions::detect(&[], false),
                |count| TextOptions::detect(&sample[..count], (count as u64) < length),
            )
        })
    }

    pub(super) fn text_wrap_label(&self) -> &'static str {
        if self.text.horizontal().is_some() {
            "Wrap"
        } else {
            "Unwrap"
        }
    }

    pub(super) fn toggle_text_tabs(&mut self) -> UiAction {
        let mut options = self.text_options();
        options.tabs = !options.tabs;
        self.text.options = Some(options);
        UiAction::Continue
    }

    pub(super) fn text_key(&mut self, code: KeyCode) -> Option<UiAction> {
        let mut options = self.text_options();
        let column = &mut self.text.horizontal;
        match code {
            KeyCode::F(2) => {
                options.wrap = !options.wrap;
                *column = 0;
                self.text.options = Some(options);
            }
            KeyCode::F(3) => {}
            KeyCode::F(6) => self.dialog = Some(Dialog::LineFeed(options.line_feed)),
            KeyCode::F(8) => self.open_text_encoding(),
            KeyCode::Left if !options.wrap => *column = column.saturating_sub(1),
            KeyCode::Right if !options.wrap => *column = (*column + 1).min(LINE_COLUMNS - 1),
            KeyCode::Home if !options.wrap => *column = 0,
            KeyCode::Left | KeyCode::Right | KeyCode::Home | KeyCode::End => {}
            KeyCode::Up | KeyCode::Down | KeyCode::PageUp | KeyCode::PageDown => {
                let count = match code {
                    KeyCode::PageUp | KeyCode::PageDown => self.visible_rows,
                    _ => 1,
                };
                return Some(self.move_text(code, count, options));
            }
            _ => return None,
        }
        Some(UiAction::Continue)
    }

    pub(super) fn text_line_feed_key(&mut self, mut selected: LineFeed, key: KeyEvent) {
        let index = selected.index();
        if key.modifiers.is_empty() {
            let choice = match key.code {
                KeyCode::F(number @ 1..=4) => Some(usize::from(number - 1)),
                KeyCode::Enter => Some(index),
                KeyCode::F(6) => Some((index + 1) % LineFeed::ALL.len()),
                KeyCode::Up => {
                    selected = LineFeed::ALL[index.saturating_sub(1)];
                    None
                }
                KeyCode::Down => {
                    selected = LineFeed::ALL[(index + 1).min(LineFeed::ALL.len() - 1)];
                    None
                }
                _ => None,
            };
            if let Some(index) = choice {
                let mut options = self.text_options();
                options.line_feed = LineFeed::ALL[index];
                self.text.options = Some(options);
                return;
            }
        }
        self.dialog = Some(Dialog::LineFeed(selected));
    }

    fn move_text(&mut self, code: KeyCode, count: usize, options: TextOptions) -> UiAction {
        let layout = self.text.layout(options);
        let cursor = self.editor.cursor().get();
        let document = self.editor.document_mut();
        let next = if matches!(code, KeyCode::Up | KeyCode::PageUp) {
            layout.move_backward(document, cursor, count)
        } else {
            layout.move_forward(document, cursor, count)
        };
        match next {
            Ok(next) => self.dispatch(Command::Goto(FileOffset::new(next))),
            Err(error) => {
                self.notice(format!("Read failed: {error}"));
                UiAction::Continue
            }
        }
    }

    pub(super) fn render_text(&mut self, frame: &mut Frame<'_>, body: Rect) {
        self.mouse_map.begin(body);
        let cursor = self.editor.cursor().get();
        let length = self.editor.document().len();
        if self.reopen_required {
            frame.render_widget(
                Paragraph::new("<file was replaced; exit and reopen to verify its saved state>")
                    .style(BYTE_BODY),
                body,
            );
            return;
        }
        let options = self.text_options();
        let layout = self.text.layout(options);
        let scroll = self.text.horizontal().unwrap_or(0);
        let right = scroll + usize::from(body.width.saturating_sub(1));
        let marked = self.editor.block_selection().map(|block| block.range);
        let mut window = TextReadWindow::new(self.visible_rows, layout.row_bytes());
        let mut offset = cursor;
        for row in 0..self.visible_rows {
            let data = match window.row(self.editor.document_mut(), offset) {
                Ok([]) => break,
                Ok(data) => data,
                Err(error) => {
                    self.notice(format!("Read failed: {error}"));
                    break;
                }
            };
            let y = body.y + row as u16;
            offset += layout.consume(data, |source, columns, glyph| {
                let start = offset + source.start as u64;
                let end = offset + source.end as u64;
                let position = FileOffset::new(start);
                let style = if marked.is_some_and(|range| {
                    start < range.offset.get() + range.len && range.offset.get() < end
                }) {
                    MARK
                } else {
                    BYTE_BODY
                };
                let visible = columns.start.max(scroll)..columns.end.min(right);
                if visible.is_empty() || matches!(glyph, Glyph::Unicode(_)) && visible != columns {
                    return;
                }
                let left = 1 + visible.start - scroll;
                let width = visible.len();
                self.mouse_map.add(row, left..left + width, position, None);
                let x = body.x + left as u16;
                match glyph {
                    Glyph::Tab => {
                        for column in 0..width {
                            frame.buffer_mut()[(x + column as u16, y)]
                                .set_char(' ')
                                .set_style(style);
                        }
                    }
                    Glyph::Single(character) => {
                        frame.buffer_mut()[(x, y)]
                            .set_char(character)
                            .set_style(style);
                    }
                    Glyph::Unicode(text) => {
                        let buffer = frame.buffer_mut();
                        buffer.set_stringn(x, y, text, width, style);
                        for trailing in 1..width {
                            buffer[(x + trailing as u16, y)].set_style(style);
                        }
                    }
                }
            }) as u64;
        }
        let track = u128::from(scrollbar_track(body).height);
        let end = u128::from(offset.min(length));
        let filled = (end * track / u128::from(length.max(1))) as u16;
        self.draw_scrollbar(frame, body, 0..filled);
    }
}

pub(super) fn render_line_feed(frame: &mut Frame<'_>, area: Rect, selected: LineFeed) {
    let content = dialog_surface(
        frame,
        Rect::new(
            area.x,
            area.y + 1,
            area.width,
            area.height.saturating_sub(1),
        ),
        27,
        8,
        Line::from(" Select \"LineFeed\" ").centered(),
        HEADER,
    )
    .inner(Margin::new(1, 0));
    for (index, label) in LineFeed::LABELS
        .iter()
        .take(usize::from(content.height))
        .enumerate()
    {
        let style = if index == selected.index() {
            FOCUSED_ROW
        } else {
            HEADER.fg(Color::Blue)
        };
        let padding = usize::from(content.width.saturating_sub(5) / 2);
        frame.render_widget(
            Paragraph::new(format!("{:padding$}{label}", "")).style(style),
            Rect::new(content.x, content.y + index as u16, content.width, 1),
        );
    }
}
