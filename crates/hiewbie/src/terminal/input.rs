use std::io;
#[cfg(windows)]
use std::time::Duration;

#[cfg(windows)]
use ratatui::crossterm::event;
use ratatui::crossterm::event::Event;

#[cfg(unix)]
use ratatui::crossterm::{
    event::{
        KeyEventKind, KeyboardEnhancementFlags, ModifierKeyCode, PopKeyboardEnhancementFlags,
        PushKeyboardEnhancementFlags,
    },
    execute,
};

#[cfg(windows)]
use hiewbie_windows_input::{ConsoleInput, DiagnosticKey};
#[cfg(any(unix, windows))]
use ratatui::crossterm::event::KeyModifiers;

pub(super) enum InputEvent {
    Terminal(Event),
    #[cfg(unix)]
    Resumed,
    #[cfg(windows)]
    Modifier {
        held: KeyModifiers,
        pressed: bool,
    },
}

pub(super) struct ReportedInput {
    pub(super) event: Option<InputEvent>,
    #[cfg(windows)]
    pub(super) key: Option<DiagnosticKey>,
}

impl From<InputEvent> for ReportedInput {
    fn from(event: InputEvent) -> Self {
        Self {
            event: Some(event),
            #[cfg(windows)]
            key: None,
        }
    }
}

#[cfg(windows)]
#[derive(Default)]
pub(super) struct Input {
    console: Option<ConsoleInput>,
}

#[cfg(windows)]
impl Input {
    pub(super) fn open() -> Self {
        Self {
            console: ConsoleInput::open().ok(),
        }
    }

    pub(super) fn is_windows_console(&self) -> bool {
        self.console.is_some()
    }

    pub(super) fn next(&self, timeout: Duration) -> io::Result<Option<InputEvent>> {
        Ok(self.poll(timeout, false)?.and_then(|input| input.event))
    }

    pub(super) fn poll(
        &self,
        timeout: Duration,
        report: bool,
    ) -> io::Result<Option<ReportedInput>> {
        if let Some(console) = &self.console {
            let start = std::time::Instant::now();
            loop {
                if !console.wait(timeout.saturating_sub(start.elapsed()))? {
                    return Ok(None);
                }
                let head = console.inspect_head(report)?;
                if let Some(transition) = head.modifier {
                    let mut held = KeyModifiers::empty();
                    held.set(KeyModifiers::SHIFT, transition.held.shift);
                    held.set(KeyModifiers::CONTROL, transition.held.control);
                    held.set(KeyModifiers::ALT, transition.held.alt);
                    return Ok(Some(ReportedInput {
                        event: Some(InputEvent::Modifier {
                            held,
                            pressed: transition.pressed,
                        }),
                        key: head.diagnostic,
                    }));
                }

                // Crossterm 0.29 checks the timeout after one native record.
                // Only hand it the record we have already ruled out above.
                let event = terminal_event(Duration::ZERO)?;
                if event.is_some() || head.diagnostic.is_some() {
                    return Ok(Some(ReportedInput {
                        event,
                        key: head.diagnostic,
                    }));
                }
                if start.elapsed() >= timeout {
                    return Ok(None);
                }
            }
        }

        Ok(terminal_event(timeout)?.map(ReportedInput::from))
    }
}

#[cfg(windows)]
fn terminal_event(timeout: Duration) -> io::Result<Option<InputEvent>> {
    if event::poll(timeout)? {
        return event::read().map(InputEvent::Terminal).map(Some);
    }
    Ok(None)
}

#[cfg(unix)]
pub(super) fn enhance_keyboard(enable: bool) -> io::Result<()> {
    if !enable {
        return execute!(io::stdout(), PopKeyboardEnhancementFlags);
    }
    let flags = KeyboardEnhancementFlags::DISAMBIGUATE_ESCAPE_CODES
        | KeyboardEnhancementFlags::REPORT_EVENT_TYPES
        | KeyboardEnhancementFlags::REPORT_ALTERNATE_KEYS
        | KeyboardEnhancementFlags::REPORT_ALL_KEYS_AS_ESCAPE_CODES;
    execute!(io::stdout(), PushKeyboardEnhancementFlags(flags))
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
