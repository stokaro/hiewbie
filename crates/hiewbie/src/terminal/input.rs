use std::{io, time::Duration};

use ratatui::crossterm::event::{self, Event};

#[cfg(windows)]
use hiewbie_windows_input::ConsoleInput;
#[cfg(windows)]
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
