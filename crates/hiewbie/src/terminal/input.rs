use std::io;
#[cfg(windows)]
use std::time::{Duration, Instant};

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

#[cfg(windows)]
mod windows_vt;

pub(super) enum InputEvent {
    Terminal(Event),
    #[cfg(windows)]
    PasteRejected(&'static str),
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
    pub(super) wire: Option<Box<[u8]>>,
    #[cfg(windows)]
    pub(super) key: Option<DiagnosticKey>,
}

impl From<InputEvent> for ReportedInput {
    fn from(event: InputEvent) -> Self {
        Self {
            event: Some(event),
            wire: None,
            #[cfg(windows)]
            key: None,
        }
    }
}

#[cfg(windows)]
#[derive(Default)]
pub(super) struct Input {
    console: Option<ConsoleInput>,
    pub(super) vt_enabled: bool,
    vt: windows_vt::WindowsVt,
    deferred: Option<ReportedInput>,
}

#[cfg(windows)]
impl Input {
    pub(super) fn open() -> Self {
        Self {
            console: ConsoleInput::open().ok(),
            ..Self::default()
        }
    }

    pub(super) fn is_windows_console(&self) -> bool {
        self.console.is_some()
    }

    pub(super) fn has_waiting_records(&self) -> io::Result<bool> {
        self.console
            .as_ref()
            .map_or(Ok(false), |console| console.wait(Duration::ZERO))
    }

    pub(super) fn poll(
        &mut self,
        timeout: Duration,
        report: bool,
    ) -> io::Result<Option<ReportedInput>> {
        if let Some(input) = self.deferred.take() {
            return Ok(Some(input));
        }
        if let Some(console) = &self.console {
            let start = Instant::now();
            loop {
                let now = Instant::now();
                let remaining = timeout.saturating_sub(now.duration_since(start));
                if !console.wait(self.vt.wait_for(now, remaining))? {
                    return Ok(self.vt.expire(Instant::now(), report));
                }
                let head = console.inspect_head(report, self.vt_enabled)?;
                if let Some(unit) = head.vt_unit {
                    if let Some(input) = self.vt.push(unit, Instant::now(), report) {
                        return Ok(Some(input));
                    }
                } else if let Some(transition) = head.modifier {
                    self.vt
                        .set_control_held(transition.held.control && !transition.held.alt);
                    if !self.vt.is_pasting() {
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
                            wire: None,
                        }));
                    }
                } else {
                    // Crossterm handles native console records one at a time.
                    let event = terminal_event(Duration::ZERO)?;
                    match &event {
                        Some(InputEvent::Terminal(Event::FocusLost | Event::FocusGained)) => {
                            self.vt.set_control_held(false);
                        }
                        Some(InputEvent::Terminal(Event::Key(key)))
                            if key.kind != event::KeyEventKind::Release
                                && !key.modifiers.contains(KeyModifiers::CONTROL) =>
                        {
                            self.vt.set_control_held(false);
                        }
                        _ => {}
                    }
                    if self.vt.is_pasting() {
                        match &event {
                            Some(InputEvent::Terminal(
                                Event::Resize(..) | Event::FocusLost | Event::FocusGained,
                            )) => {
                                return Ok(event.map(ReportedInput::from));
                            }
                            Some(InputEvent::Terminal(Event::Key(key)))
                                if key.kind != event::KeyEventKind::Release =>
                            {
                                self.vt.interrupt_paste();
                            }
                            _ => {}
                        }
                    } else if event.is_some() || head.diagnostic.is_some() {
                        let input = ReportedInput {
                            event,
                            key: head.diagnostic,
                            wire: None,
                        };
                        if matches!(&input.event, Some(InputEvent::Terminal(Event::Key(key)))
                            if key.kind != event::KeyEventKind::Release)
                            && let Some(escape) = self.vt.finish_escape(report)
                        {
                            self.deferred = Some(input);
                            return Ok(Some(escape));
                        }
                        return Ok(Some(input));
                    }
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
