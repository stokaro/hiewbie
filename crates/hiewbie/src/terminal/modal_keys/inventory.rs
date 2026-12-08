use std::cell::RefCell;

use super::{Bar, Binding, KeyModifiers};

thread_local! {
    static TABLES: RefCell<Option<Vec<Table>>> = const { RefCell::new(None) };
}

pub(in crate::terminal) struct Table {
    pub(in crate::terminal) slots: u8,
    pub(in crate::terminal) modifiers: KeyModifiers,
    pub(in crate::terminal) bindings: Vec<Entry>,
}

pub(in crate::terminal) struct Entry {
    pub(in crate::terminal) slot: u8,
    pub(in crate::terminal) label: &'static str,
    pub(in crate::terminal) unavailable: Option<&'static str>,
    pub(in crate::terminal) help_fallback: bool,
}

pub(in crate::terminal) fn capture<T>(render: impl FnOnce() -> T) -> (T, Vec<Table>) {
    TABLES.with_borrow_mut(|tables| assert!(tables.replace(Vec::new()).is_none()));
    let frame = render();
    let tables = TABLES.with_borrow_mut(|tables| tables.take().unwrap());
    (frame, tables)
}

pub(super) fn record<Action>(bindings: &[Binding<Action>], style: &Bar, modifiers: KeyModifiers) {
    TABLES.with_borrow_mut(|tables| {
        let Some(tables) = tables else { return };
        let slots = match style {
            Bar::Compact => 10,
            _ => 12,
        };
        let mut bindings: Vec<_> = bindings
            .iter()
            .filter(|binding| binding.modifiers == modifiers)
            .map(|binding| Entry {
                slot: binding.slot,
                label: binding.label,
                unavailable: binding.unavailable,
                help_fallback: binding.help_fallback,
            })
            .collect();
        bindings.sort_by_key(|binding| binding.slot);
        tables.push(Table {
            slots,
            modifiers,
            bindings,
        });
    });
}
