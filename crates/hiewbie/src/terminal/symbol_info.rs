//! The `Info` window of the symbol lists: the stored fields of the selected
//! row that the lists have no column for (UX register HDR-28).

use std::cell::Cell;

use hiewbie_core::formats::StructureRecord;
use hiewbie_core::symbols::{
    CoffAuxiliary, PeImportDescriptor, Symbol, SymbolKind, SymbolTable, undecorated_name,
};
use ratatui::Frame;
use ratatui::crossterm::event::{KeyCode, KeyEvent};
use ratatui::layout::Rect;
use ratatui::text::Line;
use ratatui::widgets::Paragraph;

use super::escaped_text;
use super::render::{HEADER, list_surface_layout, popup};
use super::symbols::target_text;

/// The least width of the label column, and the blanks after its longest label.
const LABEL: usize = 9;
const LABEL_GAP: usize = 2;
const MIN_WIDTH: usize = 32;

pub(super) struct SymbolInfo {
    title: &'static str,
    rows: Vec<(&'static str, String)>,
    first: usize,
    page_hint: bool,
    /// The text lines and the visible lines of the last drawing.
    drawn: Cell<(usize, usize)>,
}

impl SymbolInfo {
    /// The labeled rows of a window. An empty one is left out.
    pub fn new(title: &'static str, mut rows: Vec<(&'static str, String)>) -> Self {
        rows.retain(|(_, text)| !text.is_empty());
        Self {
            title,
            rows,
            first: 0,
            page_hint: false,
            drawn: Cell::new((0, 0)),
        }
    }

    pub fn with_page_hint(mut self) -> Self {
        self.page_hint = true;
        self
    }

    pub fn symbol(table: &SymbolTable, index: usize) -> Self {
        let symbol: &Symbol = &table.entries[index];
        let title = match symbol.kind {
            SymbolKind::Import => " Import ",
            SymbolKind::Export => " Export ",
            SymbolKind::Dependency => " DLL ",
            _ => " Symbol ",
        };
        let library = symbol.library.as_deref().unwrap_or_default();
        let auxiliary = match table.coff_auxiliaries(index).len() {
            0 => String::new(),
            count => format!("{count} auxiliary, A lists them"),
        };
        let logical =
            table.logical_target(index).is_some() || table.logical_record(index).is_some();
        let mut rows = vec![
            ("Name", escaped_text(&symbol.name)),
            ("C++", undecorated_name(&symbol.name).unwrap_or_default()),
            ("DLL", escaped_text(library)),
            ("Target", target_text(symbol.target)),
            (
                "Record",
                range(symbol.record.offset.get(), symbol.record.len),
            ),
            ("Details", escaped_text(&symbol.detail)),
            ("COFF", auxiliary),
            (
                "Bytes",
                if logical {
                    "D shows the logical bytes"
                } else {
                    ""
                }
                .to_owned(),
            ),
        ];
        rows.extend(
            table
                .coverage_notes()
                .map(|note| ("Note", escaped_text(note))),
        );
        Self::new(title, rows)
    }

    pub fn descriptor(table: &SymbolTable, descriptor: &PeImportDescriptor) -> Self {
        let record = descriptor.record;
        let mut rows = vec![
            ("Name", escaped_text(&descriptor.name)),
            ("Record", range(record.offset.get(), record.len)),
        ];
        rows.extend(
            table
                .coverage_notes()
                .map(|note| ("Note", escaped_text(note))),
        );
        Self::new(" DLL ", rows)
    }

    pub fn auxiliary(row: &CoffAuxiliary) -> Self {
        Self::new(
            " COFF auxiliary ",
            vec![
                ("Record", range(row.record.offset.get(), row.record.len)),
                ("Details", escaped_text(&row.detail)),
            ],
        )
    }

    /// The record and the target of a PE data directory.
    pub fn directory(name: String, record: &StructureRecord) -> Self {
        let target = record
            .target
            .map(|target| range(target.offset.get(), target.len))
            .or_else(|| {
                record
                    .target_point()
                    .map(|point| format!("FO {:X}", point.get()))
            })
            .unwrap_or_default();
        Self::new(
            " Directory ",
            vec![
                ("Name", name),
                (
                    "Record",
                    range(record.record.offset.get(), record.record.len),
                ),
                ("Target", target),
                ("Details", escaped_text(&record.detail)),
            ],
        )
    }

    /// The movement keys scroll a text that is longer than the window. As in
    /// HIEW's alerts, any other key closes it.
    pub fn key(mut self, key: KeyEvent) -> Option<Self> {
        let (lines, page) = self.drawn.get();
        let last = lines.saturating_sub(page);
        if last == 0 || !key.modifiers.is_empty() {
            return None;
        }
        self.first = match key.code {
            KeyCode::Up => self.first.saturating_sub(1),
            KeyCode::Down => self.first + 1,
            KeyCode::PageUp => self.first.saturating_sub(page),
            KeyCode::PageDown => self.first + page,
            KeyCode::Home => 0,
            KeyCode::End => last,
            _ => return None,
        }
        .min(last);
        Some(self)
    }

    pub fn render(&self, frame: &mut Frame<'_>, area: Rect) {
        self.render_closable(frame, area);
    }

    /// Draw the window and return the place of its close button.
    pub fn render_closable(&self, frame: &mut Frame<'_>, area: Rect) -> Rect {
        // Eight columns of the screen stay free on each side.
        let label_width = self
            .rows
            .iter()
            .map(|(label, _)| label.chars().count())
            .max();
        let label_width = LABEL.max(label_width.unwrap_or_default() + LABEL_GAP);
        let room = usize::from(area.width)
            .saturating_sub(24)
            .max(label_width + 1);
        let longest = self.rows.iter().map(|(_, text)| text.chars().count()).max();
        let width = (label_width + longest.unwrap_or_default())
            .max(MIN_WIDTH)
            .min(room);
        let mut lines = Vec::new();
        for (label, text) in &self.rows {
            for (part, text) in wrap(text, width - label_width).into_iter().enumerate() {
                let label = if part == 0 { label } else { "" };
                lines.push(format!("{label:<label_width$}{text}"));
            }
        }
        let height = (lines.len() + 4).min(usize::from(area.height).saturating_sub(4));
        let outer = popup(area, width as u16 + 8, height as u16);
        let title = Line::from(self.title).centered();
        // The key that shows the rest of a text that is longer than the window.
        let page = height.saturating_sub(4);
        let last = lines.len().saturating_sub(page);
        let first = self.first.min(last);
        let rest = if !self.page_hint || last == 0 {
            ""
        } else if first < last {
            " PgDn "
        } else {
            " PgUp "
        };
        let surface = list_surface_layout(frame, area, outer, title, Line::from(rest).centered());
        let body = surface.content;
        let page = usize::from(body.height);
        self.drawn.set((lines.len(), page));
        for (line, y) in lines.into_iter().skip(first).zip(body.y..body.bottom()) {
            frame.render_widget(
                Paragraph::new(line).style(HEADER),
                Rect::new(body.x, y, body.width, 1),
            );
        }
        surface.close
    }
}

fn range(offset: u64, len: u64) -> String {
    format!("FO {offset:X}+{len:X}")
}

/// Split `text` at blanks into lines of `width`. A longer word is cut, and
/// nothing is left out.
pub(super) fn wrap(text: &str, width: usize) -> Vec<String> {
    let mut lines = vec![String::new()];
    let mut used = 0;
    for word in text.split_inclusive(' ') {
        let length = word.trim_end().chars().count();
        if used > 0 && used + length > width {
            lines.push(String::new());
            used = 0;
        }
        for character in word.chars() {
            if used == width {
                // The blank after a full line needs no line of its own.
                if character == ' ' {
                    continue;
                }
                lines.push(String::new());
                used = 0;
            }
            if let Some(line) = lines.last_mut() {
                line.push(character);
            }
            used += 1;
        }
    }
    lines
}

#[cfg(test)]
mod tests {
    use super::wrap;

    #[test]
    fn wrapping_keeps_every_word_and_cuts_only_long_ones() {
        assert_eq!(
            wrap("hint 7; delay slot", 8),
            ["hint 7; ", "delay ", "slot"]
        );
        assert_eq!(wrap("abcdefghij kl", 4), ["abcd", "efgh", "ij ", "kl"]);
        assert_eq!(wrap("abcd efgh", 4), ["abcd", "efgh"]);
        assert_eq!(wrap("", 4), [""]);
    }
}
