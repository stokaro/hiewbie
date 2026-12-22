//! The name mask of the stored ELF and Mach-O symbol table (HDR-27).

use hiewbie_core::symbols::SymbolTable;
use ratatui::Frame;
use ratatui::layout::Rect;

use super::field::History;
use super::wildcard_filter::{self, FilterInput};
use super::{KeyCode, KeyEvent, is_control_char};

pub(super) struct SymbolTableFilter {
    rows: Vec<usize>,
    mask: String,
    input: Option<FilterInput>,
    history: History<String>,
}

/// The stored names of either table, in row order. An image has only one.
fn names(table: &SymbolTable) -> impl Iterator<Item = &str> {
    table
        .elf_rows()
        .iter()
        .map(|row| row.name.as_str())
        .chain(table.macho_rows().iter().map(|row| row.name.as_str()))
}

impl SymbolTableFilter {
    pub(super) fn new(table: &SymbolTable) -> Self {
        Self {
            rows: (0..names(table).count()).collect(),
            mask: "*".into(),
            input: None,
            history: History::default(),
        }
    }

    /// The stored rows that match the mask.
    pub(super) fn rows(&self) -> &[usize] {
        &self.rows
    }

    /// The applied mask, or `None` when every row shows.
    pub(super) fn mask(&self) -> Option<&str> {
        (self.mask != "*").then_some(self.mask.as_str())
    }

    pub(super) fn filter(&self) -> Option<&FilterInput> {
        self.input.as_ref()
    }

    pub(super) fn filter_mut(&mut self) -> Option<&mut FilterInput> {
        self.input.as_mut()
    }

    pub(super) fn open_filter(&mut self) {
        let mut input = FilterInput::new(&self.mask);
        input.replace_on_next_input();
        self.input = Some(input);
    }

    pub(super) fn close_filter(&mut self) {
        self.input = None;
    }

    /// Handle a key of the mask field and return the selected row.
    pub(super) fn filter_key(
        &mut self,
        table: &SymbolTable,
        selected: usize,
        key: KeyEvent,
    ) -> usize {
        let Some(mut input) = self.input.take() else {
            return selected;
        };
        if input.has_caret() && (key.code == KeyCode::Esc || is_control_char(key, 'c')) {
            return selected;
        }
        if input.has_caret() && key.code == KeyCode::Enter && key.modifiers.is_empty() {
            self.mask = input.finish();
            self.history.remember(self.mask.clone());
            let current = self.rows.get(selected).copied();
            self.rows.clear();
            self.rows.extend(
                names(table)
                    .enumerate()
                    .filter(|(_, name)| wildcard_filter::matches(&self.mask, name))
                    .map(|(index, _)| index),
            );
            return current
                .and_then(|current| self.rows.iter().position(|&row| row == current))
                .unwrap_or(0);
        }
        input.edit(key, &self.history);
        self.input = Some(input);
        selected
    }

    pub(super) fn render_filter(&self, frame: &mut Frame<'_>, area: Rect, show_caret: bool) {
        if let Some(input) = &self.input {
            input.render(frame, area, show_caret, &self.history);
        }
    }
}
