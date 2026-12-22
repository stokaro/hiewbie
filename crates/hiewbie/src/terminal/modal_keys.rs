use ratatui::Frame;
use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use ratatui::layout::Rect;

use super::render::{
    render_full_function_bar, render_function_slots, render_function_slots_with_key,
};

#[derive(Clone, Copy)]
pub(super) struct Binding<Action> {
    slot: u8,
    label: &'static str,
    modifiers: KeyModifiers,
    description: Option<&'static str>,
    action: Action,
    unavailable: Option<&'static str>,
    help_fallback: bool,
}

impl<Action> Binding<Action> {
    pub(super) const fn new(slot: u8, label: &'static str, action: Action) -> Self {
        Self {
            slot,
            label,
            modifiers: KeyModifiers::NONE,
            description: None,
            action,
            unavailable: None,
            help_fallback: false,
        }
    }

    pub(super) const fn help_key(action: Action) -> Self {
        let mut binding = Self::new(1, "Help", action);
        binding.help_fallback = true;
        binding
    }

    pub(super) const fn modified(mut self, modifiers: KeyModifiers) -> Self {
        self.modifiers = modifiers;
        self
    }

    /// Whether the plain function key `slot` runs this binding.
    pub(super) fn is_slot(&self, slot: u8) -> bool {
        self.slot == slot && self.modifiers.is_empty()
    }

    pub(super) const fn documented(mut self, description: &'static str) -> Self {
        self.description = Some(description);
        self
    }

    pub(super) fn help(&self) -> Option<HelpBinding> {
        Some(HelpBinding {
            key: KeyEvent::new(KeyCode::F(self.slot), self.modifiers),
            label: self.label,
            description: self.unavailable.unwrap_or(self.description?),
            available: self.unavailable.is_none(),
        })
    }

    pub(super) const fn disabled_if(mut self, unavailable: bool, reason: &'static str) -> Self {
        self.unavailable = if unavailable { Some(reason) } else { None };
        self
    }
}

#[derive(Clone, Copy, Debug)]
pub(super) struct HelpBinding {
    pub(super) key: KeyEvent,
    pub(super) label: &'static str,
    pub(super) description: &'static str,
    pub(super) available: bool,
}

pub(super) fn action<Action: Copy>(
    bindings: &[Binding<Action>],
    key: KeyEvent,
) -> Option<Result<Action, &'static str>> {
    let (slot, modifiers, help_only) = match key.code {
        KeyCode::F(slot) => (slot, key.modifiers, false),
        _ if super::is_control_char(key, 'g') => (1, KeyModifiers::NONE, true),
        _ => return None,
    };
    let binding = bindings.iter().find(|binding| {
        binding.slot == slot
            && binding.modifiers == modifiers
            && (!help_only || binding.help_fallback)
    })?;
    Some(binding.unavailable.map_or(Ok(binding.action), Err))
}

pub(super) const HELP_KEYS: &[Binding<()>] = &[Binding::help_key(())];

/// A function key that a part of the program outside the editor names, such as
/// the view of an extension.
#[derive(Clone, Debug)]
pub(super) struct NamedKey {
    pub(super) key: KeyEvent,
    pub(super) label: String,
    /// What it does, or why it does nothing now.
    pub(super) description: String,
    pub(super) available: bool,
}

impl NamedKey {
    /// A slot that HIEW 8.63 leaves blank but draws in the available color.
    /// It runs nothing and has no Help row.
    pub(super) fn available_blank(slot: u8, modifiers: KeyModifiers) -> Self {
        Self {
            key: KeyEvent::new(KeyCode::F(slot), modifiers),
            label: " ".into(),
            description: String::new(),
            available: true,
        }
    }

    pub(super) fn help_row(&self) -> String {
        help_row(self.key, &self.label, &self.description)
    }
}

impl HelpBinding {
    pub(super) fn key_label(self) -> String {
        key_label(self.key)
    }
}

fn key_label(key: KeyEvent) -> String {
    match key.code {
        KeyCode::F(slot) => super::key_hints::function_key_label(slot, key.modifiers),
        KeyCode::Char(ch) => ch.to_ascii_uppercase().to_string(),
        code => code.to_string(),
    }
}

/// The row of a key with a label in the help.
pub(super) fn help_row(key: KeyEvent, label: &str, description: &str) -> String {
    format!("{:<8} - {label:<6} - {description}", key_label(key))
}

pub(super) enum Bar {
    Compact,
    TwelveSlots,
    TwelveSlotsWithKey(usize, &'static str),
    Wide,
}

pub(super) fn render<Action>(
    frame: &mut Frame<'_>,
    area: Rect,
    bindings: &[Binding<Action>],
    style: Bar,
) {
    render_layer(frame, area, bindings, style, KeyModifiers::NONE);
}

pub(super) fn render_layer<Action>(
    frame: &mut Frame<'_>,
    area: Rect,
    bindings: &[Binding<Action>],
    style: Bar,
    modifiers: KeyModifiers,
) {
    render_named(frame, area, bindings, &[], style, modifiers);
}

/// Draw the bar with the keys of the editor and the `named` ones.
pub(super) fn render_named<Action>(
    frame: &mut Frame<'_>,
    area: Rect,
    bindings: &[Binding<Action>],
    named: &[NamedKey],
    style: Bar,
    modifiers: KeyModifiers,
) {
    let mut labels = [""; 12];
    let mut disabled = [0; 12];
    let mut count = 0;
    for binding in bindings
        .iter()
        .filter(|binding| binding.modifiers == modifiers)
    {
        let slot = usize::from(binding.slot);
        labels[slot - 1] = binding.label;
        if binding.unavailable.is_some() {
            disabled[count] = slot;
            count += 1;
        }
    }
    for named in named
        .iter()
        .filter(|named| named.key.modifiers == modifiers)
    {
        if let KeyCode::F(slot @ 1..=12) = named.key.code {
            labels[usize::from(slot) - 1] = &named.label;
            if !named.available && count < disabled.len() {
                disabled[count] = slot.into();
                count += 1;
            }
        }
    }
    let disabled = &disabled[..count];
    #[cfg(test)]
    inventory::record(bindings, &style, modifiers);
    match style {
        Bar::Compact => render_function_slots(frame, area, &labels[..10], disabled),
        Bar::TwelveSlots => render_function_slots(frame, area, &labels, disabled),
        Bar::TwelveSlotsWithKey(slot, label) => {
            render_function_slots_with_key(frame, area, &labels, disabled, Some((slot, label)));
        }
        Bar::Wide => render_full_function_bar(frame, area, &labels, disabled),
    }
}

#[cfg(test)]
pub(super) mod inventory;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn help_fallback_resolves_only_explicit_help_bindings() {
        let fallback = KeyEvent::new(KeyCode::Char('g'), KeyModifiers::CONTROL);
        let plain_f1 = KeyEvent::new(KeyCode::F(1), KeyModifiers::NONE);
        let modified_f1 = KeyEvent::new(KeyCode::F(1), KeyModifiers::ALT);
        let mode = [Binding::new(1, "Text", 1)];
        let help = [
            Binding::help_key(2),
            Binding::new(1, "Roots", 3).modified(KeyModifiers::ALT),
        ];
        assert_eq!(action(&mode, plain_f1), Some(Ok(1)));
        assert_eq!(action(&mode, fallback), None);
        assert_eq!(action(&help, fallback), action(&help, plain_f1));
        assert_eq!(action(&help, modified_f1), Some(Ok(3)));
        assert_eq!(action(&help[..0], fallback), None);
    }

    #[test]
    fn plain_function_keys_resolve_only_the_active_table() {
        let table = [
            Binding::new(2, "Choice", 42),
            Binding::new(8, "Inactive", 99).disabled_if(true, "Requires a marked block"),
        ];
        for (slot, modifiers, expected) in [
            (2, KeyModifiers::NONE, Some(Ok(42))),
            (3, KeyModifiers::NONE, None),
            (8, KeyModifiers::NONE, Some(Err("Requires a marked block"))),
            (2, KeyModifiers::SHIFT, None),
        ] {
            assert_eq!(
                action(&table, KeyEvent::new(KeyCode::F(slot), modifiers)),
                expected
            );
        }
    }
}
