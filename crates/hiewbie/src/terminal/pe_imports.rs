//! Ordering and wildcard selection over checked PE import records.

use std::cmp::Ordering;

use hiewbie_core::symbols::{PeImportKind, Symbol, SymbolKind, SymbolTable, SymbolTarget};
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
    pub(super) fn value(self, symbol: &Symbol) -> &str {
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

    /// Show the imports of one descriptor. As in HIEW, this clears both masks.
    pub(super) fn select_library(&mut self, table: &SymbolTable, library: Option<usize>) {
        self.library = library;
        if library.is_some() {
            self.name.value = "*".into();
            self.dll.value = "*".into();
        }
        self.update(table, 0);
    }

    /// The text in the border: the chosen DLL in the top one, or the mask.
    pub(super) fn mask<'a>(&'a self, table: &'a SymbolTable, field: MaskField) -> &'a str {
        match field {
            MaskField::Name => &self.name.value,
            MaskField::Dll => self
                .library
                .and_then(|index| table.pe_import_descriptors().get(index))
                .map_or(&self.dll.value, |descriptor| &descriptor.name),
        }
    }

    pub(super) fn sort(&mut self, table: &SymbolTable, order: Sort) {
        self.sort = Some(order);
        self.update(table, 0);
    }

    fn update(&mut self, table: &SymbolTable, selected: usize) -> usize {
        let current = self.rows.get(selected).copied();
        // A descriptor without readable names has one dependency row. The
        // other dependency records, such as bound DLLs, are not imports.
        let descriptors = table.pe_import_descriptors();
        let descriptors = match self.library {
            Some(index) => descriptors.get(index).map_or(&[][..], std::slice::from_ref),
            None => descriptors,
        };
        let rows = descriptors
            .iter()
            .flat_map(|descriptor| descriptor.symbols.clone());
        self.rows.clear();
        self.matching_named_slots = 0;
        self.rows.extend(rows.filter(|&index| {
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
                        Sort::Ordinal => label(table, left).0.cmp(&label(table, right).0),
                        Sort::Name => compare_names(label(table, left).1, label(table, right).1),
                        Sort::Dll => compare_names(
                            MaskField::Dll.value(left_symbol),
                            MaskField::Dll.value(right_symbol),
                        ),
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

    /// Whether a mask can hide imports of the shown descriptors.
    pub(super) fn is_masked(&self) -> bool {
        self.name.value != "*" || self.dll.value != "*"
    }

    pub(super) fn filter(&self) -> Option<&FilterInput> {
        self.input.as_ref().map(|(_, input)| input)
    }

    pub(super) fn filter_mut(&mut self) -> Option<&mut FilterInput> {
        self.input.as_mut().map(|(_, input)| input)
    }

    pub(super) fn open_filter(&mut self, table: &SymbolTable, field: MaskField) {
        let mut input = FilterInput::new(self.mask(table, field));
        input.replace_on_next_input();
        self.input = Some((field, input));
    }

    pub(super) fn close_filter(&mut self) {
        self.input = None;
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
            if matches!(field, MaskField::Dll) {
                self.library = None;
            }
            Some(self.update(table, selected))
        } else {
            input.edit(key, &self.mask_state(field).history);
            self.input = Some((field, input));
            None
        }
    }

    pub(super) fn render_filter(&self, frame: &mut Frame<'_>, area: Rect, show_caret: bool) {
        if let Some((field, input)) = &self.input {
            input.render(frame, area, show_caret, &self.mask_state(*field).history);
        }
    }
}

/// The number and name columns of HIEW 8.63: the ordinal and `<n/a>`, or the
/// hint and the name. In delay imports HIEW shows a zero hint, and no name for
/// an ordinal. A DLL without readable names has no number.
pub(super) fn label(table: &SymbolTable, index: usize) -> (Option<u64>, &str) {
    let symbol = &table.entries[index];
    if symbol.kind == SymbolKind::Dependency {
        return (None, "<names unavailable>");
    }
    let descriptor = table.pe_import_descriptor(index);
    let delay = descriptor.is_some_and(|descriptor| descriptor.kind == PeImportKind::Delay);
    match (symbol.ordinal, delay) {
        (Some(ordinal), false) => (Some(ordinal), "<n/a>"),
        (Some(ordinal), true) => (Some(ordinal), ""),
        (None, true) => (Some(0), &symbol.name),
        (None, false) => (
            descriptor
                .and_then(|descriptor| descriptor.hint(index))
                .map(u64::from),
            &symbol.name,
        ),
    }
}

pub(super) fn compare_names(left: &str, right: &str) -> Ordering {
    let lowercase = |byte: u8| byte.to_ascii_lowercase();
    left.bytes()
        .map(lowercase)
        .cmp(right.bytes().map(lowercase))
}
