//! Ordering and wildcard selection over checked PE import records.

use std::cmp::Ordering;

use hiewbie_core::symbols::{Symbol, SymbolKind, SymbolTable, SymbolTarget};
use ratatui::{Frame, layout::Rect};

use super::field::History;
use super::wildcard_filter::{self, FilterInput};
use super::{KeyCode, KeyEvent, is_control_char};

#[derive(Clone, Copy)]
pub(super) enum Sort {
    Ordinal,
    Name,
    Dll,
}

#[derive(Clone, Copy)]
pub(super) enum MaskField {
    Name,
    Dll,
}

impl MaskField {
    pub(super) fn label(self) -> &'static str {
        match self {
            Self::Name => "Name",
            Self::Dll => "DLL",
        }
    }

    fn value(self, symbol: &Symbol) -> &str {
        match self {
            Self::Name if symbol.ordinal.is_some() => "",
            Self::Name => &symbol.name,
            Self::Dll if symbol.kind == SymbolKind::Dependency => &symbol.name,
            Self::Dll => symbol.library.as_deref().unwrap_or_default(),
        }
    }
}

struct Mask {
    value: String,
    history: History<String>,
}

impl Default for Mask {
    fn default() -> Self {
        Self {
            value: "*".into(),
            history: History::default(),
        }
    }
}

#[derive(Default)]
pub(super) struct ImportList {
    rows: Vec<usize>,
    library: Option<usize>,
    sort: Option<Sort>,
    name: Mask,
    dll: Mask,
    matching_named_slots: usize,
    input: Option<(MaskField, FilterInput)>,
}

impl ImportList {
    pub(super) fn new(table: &SymbolTable) -> Self {
        let mut list = Self::default();
        list.update(table, 0);
        list
    }

    pub(super) fn rows<'a>(
        &'a self,
        table: &'a SymbolTable,
    ) -> impl Iterator<Item = (usize, &'a Symbol)> {
        self.rows
            .iter()
            .filter_map(|&index| Some((index, table.entries.get(index)?)))
    }

    pub(super) fn library(&self) -> Option<usize> {
        self.library
    }

    pub(super) fn select_library(&mut self, table: &SymbolTable, library: Option<usize>) {
        self.library = library;
        self.update(table, 0);
    }

    pub(super) fn sort(&mut self, table: &SymbolTable, order: Sort) {
        self.sort = Some(order);
        self.update(table, 0);
    }

    fn update(&mut self, table: &SymbolTable, selected: usize) -> usize {
        let current = self.rows.get(selected).copied();
        let range = match self.library {
            Some(index) => table
                .pe_import_descriptors()
                .get(index)
                .map_or(0..0, |descriptor| descriptor.symbols.clone()),
            None => 0..table.entries.len(),
        };
        self.rows.clear();
        self.matching_named_slots = 0;
        self.rows.extend(range.filter(|&index| {
            let item = &table.entries[index];
            if !item.kind.matches_view(Some(SymbolKind::Import))
                || !wildcard_filter::matches(&self.name.value, MaskField::Name.value(item))
            {
                return false;
            }
            if item.ordinal.is_none() && matches!(item.target, SymbolTarget::ImportSlot(_)) {
                self.matching_named_slots += 1;
            }
            wildcard_filter::matches(&self.dll.value, MaskField::Dll.value(item))
        }));
        if let Some(sort) = self.sort {
            self.rows.sort_unstable_by(|&left, &right| {
                let left_symbol = &table.entries[left];
                let right_symbol = &table.entries[right];
                let metadata = |symbol: &Symbol| symbol.kind == SymbolKind::Dependency;
                metadata(left_symbol)
                    .cmp(&metadata(right_symbol))
                    .then_with(|| match sort {
                        Sort::Ordinal => left_symbol
                            .ordinal
                            .unwrap_or_default()
                            .cmp(&right_symbol.ordinal.unwrap_or_default()),
                        Sort::Name => {
                            compare_mask_value(MaskField::Name, left_symbol, right_symbol)
                        }
                        Sort::Dll => compare_mask_value(MaskField::Dll, left_symbol, right_symbol),
                    })
                    .then(left.cmp(&right))
            });
        }
        current
            .and_then(|current| self.rows.iter().position(|&index| index == current))
            .unwrap_or(0)
    }

    pub(super) fn can_refer_any(&self) -> bool {
        self.name.value != "*" && self.matching_named_slots >= 2
    }

    fn mask_state(&self, field: MaskField) -> &Mask {
        match field {
            MaskField::Name => &self.name,
            MaskField::Dll => &self.dll,
        }
    }

    pub(super) fn active_masks(&self) -> impl Iterator<Item = (MaskField, &str)> {
        [MaskField::Name, MaskField::Dll]
            .into_iter()
            .map(|field| (field, self.mask_state(field).value.as_str()))
            .filter(|&(_, value)| value != "*")
    }

    pub(super) fn filter_open(&self) -> bool {
        self.input.is_some()
    }

    pub(super) fn paste_limit(&self) -> Option<usize> {
        self.input.as_ref()?.1.paste_limit()
    }

    pub(super) fn open_filter(&mut self, field: MaskField) {
        let mut input = FilterInput::new(&self.mask_state(field).value);
        input.replace_on_next_input();
        self.input = Some((field, input));
    }

    pub(super) fn close_filter(&mut self) {
        self.input = None;
    }

    pub(super) fn paste(&mut self, data: Result<&str, &'static str>) {
        if let Some((_, input)) = &mut self.input
            && input.has_caret()
        {
            input.paste(data);
        }
    }

    pub(super) fn filter_key(
        &mut self,
        table: &SymbolTable,
        selected: usize,
        key: KeyEvent,
    ) -> Option<usize> {
        let (field, mut input) = self.input.take()?;
        if input.has_caret() && (key.code == KeyCode::Esc || is_control_char(key, 'c')) {
            return None;
        }
        if input.has_caret() && key.code == KeyCode::Enter && key.modifiers.is_empty() {
            let state = match field {
                MaskField::Name => &mut self.name,
                MaskField::Dll => &mut self.dll,
            };
            state.value = input.finish();
            state.history.remember(state.value.clone());
            Some(self.update(table, selected))
        } else {
            input.edit(key, &self.mask_state(field).history);
            self.input = Some((field, input));
            None
        }
    }

    pub(super) fn render_filter(&self, frame: &mut Frame<'_>, area: Rect, show_caret: bool) {
        if let Some((field, input)) = &self.input {
            let title = match field {
                MaskField::Name => "Import name mask",
                MaskField::Dll => "Import DLL mask",
            };
            input.render_titled(
                frame,
                area,
                title,
                show_caret,
                &self.mask_state(*field).history,
            );
        }
    }
}

fn compare_mask_value(field: MaskField, left: &Symbol, right: &Symbol) -> Ordering {
    let lowercase = |byte: u8| byte.to_ascii_lowercase();
    field
        .value(left)
        .bytes()
        .map(lowercase)
        .cmp(field.value(right).bytes().map(lowercase))
}
