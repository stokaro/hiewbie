//! Ordering and wildcard selection for the native PE export list.

use std::borrow::Cow;

use hiewbie_core::symbols::{PeExportEntry, Symbol, SymbolTable, undecorated_signature};
use ratatui::Frame;
use ratatui::layout::Rect;

use super::field::History;
use super::wildcard_filter::{self, FilterInput};
use super::{KeyCode, KeyEvent, is_control_char};

#[derive(Clone, Copy)]
pub(super) enum Sort {
    Ordinal,
    Address,
    Name,
}

pub(super) struct ExportList {
    rows: Vec<usize>,
    sort: Sort,
    mask: String,
    undecorated: bool,
    input: Option<FilterInput>,
    history: History<String>,
}

fn named_export<'a>(entry: &PeExportEntry, symbol: &'a Symbol) -> Option<&'a str> {
    entry.has_name.then_some(symbol.name.as_str())
}

impl ExportList {
    pub(super) fn new(table: &SymbolTable, undecorated: bool) -> Self {
        let mut list = Self {
            rows: Vec::new(),
            sort: Sort::Ordinal,
            mask: "*".into(),
            undecorated,
            input: None,
            history: History::default(),
        };
        list.update(table, 0);
        list
    }

    pub(super) fn rows<'a>(
        &'a self,
        table: &'a SymbolTable,
    ) -> impl Iterator<Item = (usize, &'a Symbol)> {
        self.rows.iter().map(|&index| {
            let symbol = table.pe_exports()[index].symbol_index;
            (symbol, &table.entries[symbol])
        })
    }

    /// The visible entries with the symbols that describe them.
    pub(super) fn entries<'a>(
        &'a self,
        table: &'a SymbolTable,
    ) -> impl Iterator<Item = (&'a PeExportEntry, &'a Symbol)> {
        self.rows.iter().filter_map(|&index| {
            let entry = table.pe_exports().get(index)?;
            Some((entry, table.entries.get(entry.symbol_index)?))
        })
    }

    pub(super) fn sort(&mut self, table: &SymbolTable, selected: usize, sort: Sort) -> usize {
        self.sort = sort;
        self.update(table, selected)
    }

    fn update(&mut self, table: &SymbolTable, selected: usize) -> usize {
        let current = self.rows.get(selected).copied();
        let data = table.pe_exports();
        let symbol = |index: usize| &table.entries[data[index].symbol_index];
        let mut rows = std::mem::take(&mut self.rows);
        rows.clear();
        rows.extend((0..data.len()).filter(|&index| {
            let item = &data[index];
            let name = named_export(item, symbol(index)).unwrap_or_default();
            wildcard_filter::matches(&self.mask, name)
                || self.undecorated && wildcard_filter::matches(&self.mask, &self.shown(name))
                || item
                    .forwarder
                    .as_deref()
                    .is_some_and(|destination| wildcard_filter::matches(&self.mask, destination))
        }));
        rows.sort_unstable_by(|&left, &right| {
            let a = symbol(left);
            let b = symbol(right);
            let order = match self.sort {
                Sort::Ordinal => a.ordinal.cmp(&b.ordinal),
                Sort::Address => data[left].rva.cmp(&data[right].rva),
                Sort::Name => {
                    let names = |index| {
                        named_export(&data[index], symbol(index))
                            .map(|name| name.bytes().map(|byte| byte.to_ascii_lowercase()))
                    };
                    match (names(left), names(right)) {
                        (Some(a), Some(b)) => a.cmp(b),
                        (Some(_), None) => std::cmp::Ordering::Greater,
                        (None, Some(_)) => std::cmp::Ordering::Less,
                        (None, None) => std::cmp::Ordering::Equal,
                    }
                }
            };
            order.then(a.ordinal.cmp(&b.ordinal)).then(left.cmp(&right))
        });
        self.rows = rows;
        current
            .and_then(|current| self.rows.iter().position(|&index| index == current))
            .unwrap_or(0)
    }

    /// Switch between the stored names and the C++ declarations in them. A
    /// name that cannot be read stays as stored.
    pub(super) fn undecorate(&mut self, table: &SymbolTable, selected: usize) -> usize {
        self.undecorated = !self.undecorated;
        self.update(table, selected)
    }

    pub(super) fn undecorated(&self) -> bool {
        self.undecorated
    }

    /// The text of a name in the list.
    pub(super) fn shown<'a>(&self, name: &'a str) -> Cow<'a, str> {
        let read = self.undecorated.then(|| undecorated_signature(name));
        read.flatten().map_or(name.into(), Cow::Owned)
    }

    pub(super) fn mask(&self) -> &str {
        &self.mask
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
            self.update(table, selected)
        } else {
            input.edit(key, &self.history);
            self.input = Some(input);
            selected
        }
    }

    pub(super) fn render_filter(&self, frame: &mut Frame<'_>, area: Rect, show_caret: bool) {
        if let Some(input) = &self.input {
            input.render(frame, area, show_caret, &self.history);
        }
    }
}
