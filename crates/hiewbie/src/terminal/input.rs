use std::{io, time::Duration};

use ratatui::crossterm::event::{self, Event};

#[cfg(unix)]
use ratatui::crossterm::{
    event::{
        DisableFocusChange, EnableFocusChange, KeyEventKind, KeyboardEnhancementFlags,
        ModifierKeyCode, PopKeyboardEnhancementFlags, PushKeyboardEnhancementFlags,
    },
    execute,
};

#[cfg(windows)]
use hiewbie_windows_input::ConsoleInput;
#[cfg(any(unix, windows))]
use ratatui::crossterm::event::KeyModifiers;

pub(super) enum InputEvent {
    Terminal(Event),
    #[cfg(windows)]
    Modifier {
        held: KeyModifiers,
        pressed: bool,
    },
}

#[derive(Default)]
pub(super) struct Input {
    #[cfg(windows)]
    console: Option<ConsoleInput>,
}

impl Input {
    pub(super) fn open() -> Self {
        Self {
            #[cfg(windows)]
            console: ConsoleInput::open().ok(),
        }
    }

    pub(super) fn next(&self, timeout: Duration) -> io::Result<Option<InputEvent>> {
        #[cfg(windows)]
        if let Some(console) = &self.console {
            let start = std::time::Instant::now();
            loop {
                if !console.wait(timeout.saturating_sub(start.elapsed()))? {
                    return Ok(None);
                }
                if let Some(transition) = console.take_modifier()? {
                    let mut held = KeyModifiers::empty();
                    held.set(KeyModifiers::SHIFT, transition.held.shift);
                    held.set(KeyModifiers::CONTROL, transition.held.control);
                    held.set(KeyModifiers::ALT, transition.held.alt);
                    return Ok(Some(InputEvent::Modifier {
                        held,
                        pressed: transition.pressed,
                    }));
                }

                // Crossterm 0.29 checks the timeout after one native record.
                // Only hand it the record we have already ruled out above.
                if let Some(event) = terminal_event(Duration::ZERO)? {
                    return Ok(Some(event));
                }
                if start.elapsed() >= timeout {
                    return Ok(None);
                }
            }
        }

        terminal_event(timeout)
    }
}

fn terminal_event(timeout: Duration) -> io::Result<Option<InputEvent>> {
    if event::poll(timeout)? {
        return event::read().map(InputEvent::Terminal).map(Some);
    }
    Ok(None)
}

#[cfg(unix)]
pub(super) fn enable_enhanced_keyboard() -> io::Result<()> {
    let flags = KeyboardEnhancementFlags::DISAMBIGUATE_ESCAPE_CODES
        | KeyboardEnhancementFlags::REPORT_EVENT_TYPES
        | KeyboardEnhancementFlags::REPORT_ALTERNATE_KEYS
        | KeyboardEnhancementFlags::REPORT_ALL_KEYS_AS_ESCAPE_CODES;
    execute!(
        io::stdout(),
        PushKeyboardEnhancementFlags(flags),
        EnableFocusChange
    )
}

#[cfg(unix)]
pub(super) fn restore_keyboard() {
    let _ = execute!(io::stdout(), DisableFocusChange);
    let _ = execute!(io::stdout(), PopKeyboardEnhancementFlags);
}

#[cfg(unix)]
pub(super) struct ModifierKeys {
    left: KeyModifiers,
    right: KeyModifiers,
}

#[cfg(unix)]
impl Default for ModifierKeys {
    fn default() -> Self {
        Self {
            left: KeyModifiers::empty(),
            right: KeyModifiers::empty(),
        }
    }
}

#[cfg(unix)]
impl ModifierKeys {
    pub(super) fn update(
        &mut self,
        key: ModifierKeyCode,
        kind: KeyEventKind,
    ) -> Option<KeyModifiers> {
        use ModifierKeyCode::*;
        let (side, modifier) = match key {
            LeftShift => (&mut self.left, KeyModifiers::SHIFT),
            RightShift => (&mut self.right, KeyModifiers::SHIFT),
            LeftControl => (&mut self.left, KeyModifiers::CONTROL),
            RightControl => (&mut self.right, KeyModifiers::CONTROL),
            LeftAlt => (&mut self.left, KeyModifiers::ALT),
            RightAlt => (&mut self.right, KeyModifiers::ALT),
            LeftSuper => (&mut self.left, KeyModifiers::SUPER),
            RightSuper => (&mut self.right, KeyModifiers::SUPER),
            _ => return None,
        };
        match kind {
            KeyEventKind::Press => side.insert(modifier),
            KeyEventKind::Release => side.remove(modifier),
            KeyEventKind::Repeat => return None,
        }
        Some(self.left | self.right)
    }

    pub(super) fn clear(&mut self) {
        *self = Self::default();
    }
}
