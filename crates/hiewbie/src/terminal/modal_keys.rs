use ratatui::Frame;
use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use ratatui::layout::Rect;

use super::render::{render_full_function_bar, render_function_slots, render_wide_function_bar};

#[derive(Clone, Copy)]
pub(super) struct Binding<Action> {
    slot: u8,
    label: &'static str,
    action: Action,
    unavailable: Option<&'static str>,
}

impl<Action> Binding<Action> {
    pub(super) const fn new(slot: u8, label: &'static str, action: Action) -> Self {
        Self {
            slot,
            label,
            action,
            unavailable: None,
        }
    }

    pub(super) const fn disabled_if(mut self, unavailable: bool, reason: &'static str) -> Self {
        self.unavailable = if unavailable { Some(reason) } else { None };
        self
    }
}

pub(super) fn action<Action: Copy>(
    bindings: &[Binding<Action>],
    key: KeyEvent,
) -> Option<Result<Action, &'static str>> {
    let (KeyCode::F(slot), KeyModifiers::NONE) = (key.code, key.modifiers) else {
        return None;
    };
    let binding = bindings.iter().find(|binding| binding.slot == slot)?;
    Some(binding.unavailable.map_or(Ok(binding.action), Err))
}

pub(super) enum Bar {
    Compact,
    Wide,
    Encoding,
}

pub(super) fn render<Action>(
    frame: &mut Frame<'_>,
    area: Rect,
    bindings: &[Binding<Action>],
    style: Bar,
) {
    let mut labels = [""; 12];
    let mut disabled = [0; 12];
    let mut count = 0;
    for binding in bindings {
        let slot = usize::from(binding.slot);
        labels[slot - 1] = binding.label;
        if binding.unavailable.is_some() {
            disabled[count] = slot;
            count += 1;
        }
    }
    let disabled = &disabled[..count];
    match style {
        Bar::Compact => render_function_slots(frame, area, &labels[..10], disabled),
        Bar::Wide => render_full_function_bar(frame, area, &labels, disabled),
        Bar::Encoding => render_wide_function_bar(frame, area, &labels, disabled, true),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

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
