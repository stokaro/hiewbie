//! The nine macro slots of HIEW 8.63's Ctrl+Minus list. Each slot holds a
//! portable recording and the playback columns that the list shows.

use hiewbie_core::{CommandScript, PlaybackOptions};

pub(super) const SLOTS: usize = 9;
/// HIEW starts slot 0 with a 400 ms delay and FailSr on; the others start
/// with neither.
const FIRST_DELAY_MS: u32 = 400;

#[derive(Clone, Debug, Default)]
pub(super) struct Slot {
    pub(super) script: Option<CommandScript>,
    /// The Name column: the file of the last Store or Load, or a new name.
    pub(super) name: String,
    pub(super) options: PlaybackOptions,
    /// The `*` column: the slot differs from the file it came from.
    pub(super) changed: bool,
}

impl Slot {
    fn empty(index: usize) -> Self {
        let options = if index == 0 {
            PlaybackOptions {
                delay_ms: FIRST_DELAY_MS,
                repeat: false,
                stop_on_search_miss: true,
            }
        } else {
            PlaybackOptions::default()
        };
        Self {
            options,
            ..Self::default()
        }
    }

    pub(super) fn commands(&self) -> usize {
        self.script
            .as_ref()
            .map_or(0, |script| script.commands.len())
    }

    pub(super) fn is_loaded(&self) -> bool {
        self.script.is_some()
    }

    /// The recording as Store writes it, with the slot's columns.
    pub(super) fn stored(&self) -> Option<CommandScript> {
        let mut script = self.script.clone()?;
        script.playback = Some(self.options);
        Some(script)
    }
}

/// Which commands of the list apply to the selected slot.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub(super) struct Availability {
    pub(super) from_first: bool,
    pub(super) delay: bool,
    pub(super) unload: bool,
    pub(super) store: bool,
    pub(super) up: bool,
    pub(super) down: bool,
    pub(super) flags: bool,
}

#[derive(Debug)]
pub(super) struct MacroSlots {
    slots: [Slot; SLOTS],
}

impl Default for MacroSlots {
    fn default() -> Self {
        Self {
            slots: std::array::from_fn(Slot::empty),
        }
    }
}

impl MacroSlots {
    pub(super) fn get(&self, index: usize) -> &Slot {
        &self.slots[index]
    }

    pub(super) fn iter(&self) -> impl Iterator<Item = &Slot> {
        self.slots.iter()
    }

    /// The measured footer availability of HIEW's list.
    pub(super) fn availability(&self, index: usize) -> Availability {
        let loaded = |index: usize| self.slots.get(index).is_some_and(Slot::is_loaded);
        Availability {
            from_first: index != 0 && loaded(0),
            delay: index == 0 || loaded(index),
            unload: loaded(index),
            store: loaded(index),
            // Slot 0 receives recordings and never trades places.
            up: index >= 2 && (loaded(index) || loaded(index - 1)),
            down: (1..SLOTS - 1).contains(&index) && (loaded(index) || loaded(index + 1)),
            // HIEW 8.63 switches Loop and FailSr on slot 0 also while it is
            // empty, as it sets its delay.
            flags: index == 0 || loaded(index),
        }
    }

    /// A finished recording replaces the commands of slot 0. Its name and
    /// columns stay, as in HIEW.
    pub(super) fn record(&mut self, mut script: CommandScript) {
        let slot = &mut self.slots[0];
        // The Name column also names the portable recording when it fits.
        let _ = script.rename(&slot.name);
        slot.script = Some(script);
        slot.changed = true;
    }

    /// F2 copies the recording and columns of slot 0.
    pub(super) fn copy_first(&mut self, index: usize) -> bool {
        if !self.availability(index).from_first {
            return false;
        }
        let first = &self.slots[0];
        let (script, options) = (first.script.clone(), first.options);
        let slot = &mut self.slots[index];
        slot.script = script;
        slot.options = options;
        slot.changed = true;
        true
    }

    pub(super) fn set_delay(&mut self, index: usize, delay_ms: u32) {
        let slot = &mut self.slots[index];
        if slot.options.delay_ms != delay_ms {
            slot.options.delay_ms = delay_ms;
            slot.changed |= slot.is_loaded();
        }
    }

    /// F5 sets the Name column and the name that Store writes.
    pub(super) fn rename(&mut self, index: usize, name: &str) {
        let slot = &mut self.slots[index];
        if let Some(script) = &mut slot.script {
            let _ = script.rename(name);
        }
        if slot.name != name {
            name.clone_into(&mut slot.name);
            slot.changed = true;
        }
    }

    pub(super) fn unload(&mut self, index: usize) {
        self.slots[index] = Slot::empty(index);
    }

    /// Alt+F1 switches Loop; Alt+F2 switches FailSr.
    pub(super) fn toggle(&mut self, index: usize, repeat: bool) -> bool {
        if !self.availability(index).flags {
            return false;
        }
        let slot = &mut self.slots[index];
        let flag = if repeat {
            &mut slot.options.repeat
        } else {
            &mut slot.options.stop_on_search_miss
        };
        *flag = !*flag;
        // An empty slot has nothing to store, so leaving does not ask.
        slot.changed |= slot.is_loaded();
        true
    }

    /// F11 and F12 trade places with the neighbor. The new index follows.
    pub(super) fn shift(&mut self, index: usize, up: bool) -> Option<usize> {
        let availability = self.availability(index);
        let target = if up {
            availability.up.then(|| index - 1)?
        } else {
            availability.down.then(|| index + 1)?
        };
        self.slots.swap(index, target);
        Some(target)
    }

    /// A file read by Load or `--macro`. It keeps the columns it was stored
    /// with; a file without them plays once without a delay.
    pub(super) fn load(&mut self, index: usize, script: CommandScript, name: String) {
        self.slots[index] = Slot {
            options: script.playback.unwrap_or_default(),
            script: Some(script),
            name,
            changed: false,
        };
    }

    pub(super) fn stored_as(&mut self, index: usize, name: String) {
        let slot = &mut self.slots[index];
        slot.name = name;
        slot.changed = false;
    }

    /// Discard the changes without storing them, as N does when HIEW asks.
    pub(super) fn keep_unsaved(&mut self, index: usize) {
        self.slots[index].changed = false;
    }

    pub(super) fn first_unsaved(&self) -> Option<usize> {
        self.slots
            .iter()
            .position(|slot| slot.changed && slot.is_loaded())
    }

    pub(super) fn script_mut(&mut self, index: usize) -> Option<&mut CommandScript> {
        let slot = &mut self.slots[index];
        slot.changed |= slot.script.is_some();
        slot.script.as_mut()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn script(commands: usize) -> CommandScript {
        let steps = vec![
            serde_json::json!({"id": "view.set-mode", "arguments": {"mode": "hex"}});
            commands
        ];
        CommandScript::decode(
            serde_json::json!({"schema_version": 1, "commands": steps})
                .to_string()
                .as_bytes(),
        )
        .unwrap()
    }

    #[test]
    fn fresh_slots_match_hiew_columns_and_availability() {
        let slots = MacroSlots::default();
        let first = slots.get(0);
        assert_eq!(
            (
                first.commands(),
                first.options.delay_ms,
                first.options.stop_on_search_miss
            ),
            (0, 400, true)
        );
        assert_eq!(slots.get(1).options, PlaybackOptions::default());
        // An empty slot 0 offers Delay, Loop, FailSr, Rename and Load only.
        assert_eq!(
            slots.availability(0),
            Availability {
                delay: true,
                flags: true,
                ..Availability::default()
            }
        );
        assert_eq!(slots.availability(4), Availability::default());
        assert_eq!(slots.first_unsaved(), None);
    }

    #[test]
    fn recording_copy_rename_delay_and_flags_mark_the_slot() {
        let mut slots = MacroSlots::default();
        slots.rename(0, "kept");
        slots.record(script(2));
        assert_eq!(slots.get(0).name, "kept");
        assert!(slots.get(0).changed);
        assert!(slots.availability(1).from_first);
        assert!(!slots.availability(1).delay);
        assert!(slots.copy_first(1));
        assert_eq!(slots.get(1).commands(), 2);
        assert_eq!(slots.get(1).options.delay_ms, 400);
        assert!(slots.get(1).name.is_empty());
        assert!(!slots.copy_first(0));
        slots.set_delay(1, 25);
        assert!(slots.toggle(1, true));
        assert!(slots.toggle(1, false));
        assert_eq!(
            slots.get(1).options,
            PlaybackOptions {
                delay_ms: 25,
                repeat: true,
                stop_on_search_miss: false,
            }
        );
        assert!(!slots.toggle(2, true));
        // HIEW switches the flags of an empty slot 0; there is nothing to store.
        let mut empty = MacroSlots::default();
        assert!(empty.toggle(0, true));
        assert!(empty.get(0).options.repeat);
        assert!(!empty.get(0).changed);
        // Renaming an empty slot marks it as HIEW does; it has nothing to store.
        slots.rename(3, "draft");
        assert!(slots.get(3).changed);
        assert_eq!(slots.first_unsaved(), Some(0));
        slots.keep_unsaved(0);
        assert_eq!(slots.first_unsaved(), Some(1));
        slots.unload(1);
        assert_eq!(slots.get(1).options, PlaybackOptions::default());
        assert!(!slots.get(1).changed);
    }

    #[test]
    fn slots_trade_places_but_slot_zero_stays() {
        let mut slots = MacroSlots::default();
        slots.record(script(1));
        slots.copy_first(1);
        assert_eq!(slots.shift(1, true), None);
        assert_eq!(slots.shift(0, false), None);
        assert_eq!(slots.shift(1, false), Some(2));
        assert!(!slots.get(1).is_loaded());
        assert!(slots.get(2).is_loaded());
        // An empty slot below a recording can pull it down.
        assert!(slots.availability(3).up);
        assert!(!slots.availability(3).down);
        assert_eq!(slots.shift(3, true), Some(2));
        assert!(slots.get(3).is_loaded());
        assert_eq!(slots.shift(8, false), None);
    }

    #[test]
    fn stored_scripts_carry_the_columns_and_loaded_ones_restore_them() {
        let mut slots = MacroSlots::default();
        slots.record(script(1));
        slots.rename(0, "patch.json");
        let stored = slots.get(0).stored().unwrap();
        assert_eq!(stored.name(), Some("patch.json"));
        let json = serde_json::to_value(&stored).unwrap();
        assert_eq!(
            json["playback"],
            serde_json::json!({"delay_ms": 400, "stop_on_search_miss": true})
        );
        let read = CommandScript::decode(json.to_string().as_bytes()).unwrap();
        slots.load(5, read, "patch-file.json".into());
        assert_eq!(slots.get(5).name, "patch-file.json");
        assert_eq!(slots.get(5).stored().unwrap().name(), Some("patch.json"));
        let loaded = slots.get(5);
        assert_eq!(loaded.options, slots.get(0).options);
        assert!(!loaded.changed);
        // A recording saved before the list plays once without a delay.
        slots.load(6, script(1), "old.json".into());
        assert_eq!(slots.get(6).options, PlaybackOptions::default());
        // A new recording keeps the name of the slot.
        slots.record(script(2));
        assert_eq!(slots.get(0).stored().unwrap().name(), Some("patch.json"));
    }
}
