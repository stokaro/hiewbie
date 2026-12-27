use std::io;
#[cfg(windows)]
use std::time::{Duration, Instant};

#[cfg(windows)]
use ratatui::crossterm::event;
use ratatui::crossterm::event::Event;

#[cfg(unix)]
use ratatui::crossterm::{
    event::{
        KeyCode, KeyEvent, KeyEventKind, KeyboardEnhancementFlags, ModifierKeyCode,
        PopKeyboardEnhancementFlags, PushKeyboardEnhancementFlags,
    },
    execute,
};

#[cfg(windows)]
use hiewbie_windows_input::{ConsoleInput, DiagnosticKey, EncodedKey, KeyboardModifiers};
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
    /// A key record to pass through a HEM module that hooked
    /// `ReadConsoleInputA` before the editor decodes it.
    #[cfg(windows)]
    Record(EncodedKey),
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
    /// Whether win32-input-mode is wanted whatever the console does with a
    /// modifier pressed alone.
    pub(super) encode_keys: bool,
    vt: windows_vt::WindowsVt,
    lost_release: windows_vt::LostRelease,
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

    /// Whether only win32-input-mode brings a modifier that is pressed alone.
    pub(super) fn needs_encoded_keys(&self) -> bool {
        self.vt_enabled
            && (self.encode_keys
                || self
                    .console
                    .as_ref()
                    .is_some_and(|console| console.drops_modifiers().unwrap_or(false)))
    }

    /// Whether key records go to the caller as they are, to pass through a
    /// HEM module, instead of as decoded events.
    pub(super) fn pass_keys(&mut self, pass: bool) {
        self.vt.pass_keys = pass;
    }

    /// The event of a key record that passed through a HEM module, as the
    /// editor decodes a record it reads.
    pub(super) fn decode_record(&mut self, key: EncodedKey) -> Option<InputEvent> {
        let event = self.decode_key(key)?;
        self.lost_release.follow(&event);
        Some(event)
    }

    fn decode_key(&mut self, key: EncodedKey) -> Option<InputEvent> {
        if let Some(transition) = key.modifier() {
            let held = windows_vt::held_modifiers(transition.held);
            self.vt.set_held_modifiers(held);
            return Some(InputEvent::Modifier {
                held,
                pressed: transition.pressed,
            });
        }
        let event = event::parse_windows_key_record(
            key.virtual_key(),
            key.scan_code(),
            key.unit(),
            key.pressed(),
            key.control_flags(),
        )?;
        if let Event::Key(decoded) = &event {
            self.vt.observe_console_key(*decoded);
        }
        Some(InputEvent::Terminal(event))
    }

    /// After switching input modes, pass any queued win32-input-mode
    /// sequences to the next reader as native records. Drop the release
    /// of a key whose press the editor read.
    pub(super) fn hand_back_encoded_keys(&mut self) -> io::Result<()> {
        let started = self.vt.take_started();
        match &self.console {
            Some(console) if self.vt_enabled => console.hand_back_encoded_keys(&started),
            _ => Ok(()),
        }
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
        let input = self.read(timeout, report)?;
        if let Some(event) = input.as_ref().and_then(|input| input.event.as_ref()) {
            self.lost_release.follow(event);
        }
        if report || self.console.is_none() {
            return Ok(input);
        }
        let keyboard = KeyboardModifiers::look();
        self.lost_release
            .see(windows_vt::held_modifiers(keyboard.used));
        if input.is_some() || self.vt.is_pasting() {
            return Ok(input);
        }
        let down = windows_vt::held_modifiers(keyboard.down);
        let held = self.lost_release.find(self.vt.held_modifiers(), down);
        Ok(held.map(|held| {
            self.vt.set_held_modifiers(held);
            let pressed = false;
            InputEvent::Modifier { held, pressed }.into()
        }))
    }

    fn read(&mut self, timeout: Duration, report: bool) -> io::Result<Option<ReportedInput>> {
        if let Some(input) = self.deferred.take().or_else(|| self.vt.take_ready()) {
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
                if self.vt.pass_keys
                    && !report
                    && !self.vt.is_pasting()
                    && let Some(key) = console.take_key()?
                {
                    return Ok(Some(InputEvent::Record(key).into()));
                }
                let head = console.inspect_head(report, self.vt_enabled)?;
                if let Some(unit) = head.vt_unit {
                    if let Some(input) = self.vt.push(unit, Instant::now(), report) {
                        // A console with VT input sends the press of a key
                        // that types a character as that character alone.
                        if self.vt.pass_keys
                            && !report
                            && !self.vt.is_pasting()
                            && let Some(key) = typed_key(&input)
                        {
                            return Ok(Some(InputEvent::Record(key).into()));
                        }
                        return Ok(Some(input));
                    }
                } else if let Some(transition) = head.modifier {
                    let held = windows_vt::held_modifiers(transition.held);
                    self.vt.set_held_modifiers(held);
                    if !self.vt.is_pasting() {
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
                            self.vt.set_held_modifiers(KeyModifiers::NONE);
                        }
                        Some(InputEvent::Terminal(Event::Key(key))) => {
                            self.vt.observe_console_key(*key);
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

/// The key record of a character typed alone, rebuilt to pass through a HEM
/// module as HIEW's console would give it.
#[cfg(windows)]
fn typed_key(input: &ReportedInput) -> Option<EncodedKey> {
    let Some(InputEvent::Terminal(Event::Key(key))) = &input.event else {
        return None;
    };
    let event::KeyCode::Char(character) = key.code else {
        return None;
    };
    if key.kind != event::KeyEventKind::Press
        || key
            .modifiers
            .intersects(KeyModifiers::CONTROL | KeyModifiers::ALT)
    {
        return None;
    }
    u16::try_from(u32::from(character))
        .ok()
        .map(EncodedKey::typed)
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

/// Terminal.app sends Shift+F5 to Shift+F12 as F13 to F20 without the modifier.
/// No key of its own has these codes by default.
#[cfg(unix)]
pub(super) fn restore_terminal_app_shift(event: Event) -> Event {
    match event {
        Event::Key(key) if key.modifiers.is_empty() => match key.code {
            KeyCode::F(slot @ 13..=20) => Event::Key(KeyEvent {
                code: KeyCode::F(slot - 8),
                modifiers: KeyModifiers::SHIFT,
                ..key
            }),
            _ => event,
        },
        _ => event,
    }
}

#[cfg(unix)]
#[derive(Clone, Copy)]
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

/// A movement key as HIEW 8.63 reads it: Shift and Alt change nothing, and
/// Ctrl with Shift is Ctrl (#1182).
pub(super) fn movement_key(
    mut key: ratatui::crossterm::event::KeyEvent,
) -> ratatui::crossterm::event::KeyEvent {
    use ratatui::crossterm::event::{KeyCode as Code, KeyModifiers as Modifiers};
    let idle = Modifiers::SHIFT | Modifiers::ALT;
    if matches!(
        key.code,
        Code::Left
            | Code::Right
            | Code::Up
            | Code::Down
            | Code::Home
            | Code::End
            | Code::PageUp
            | Code::PageDown
    ) && (idle.contains(key.modifiers) || key.modifiers == Modifiers::CONTROL | Modifiers::SHIFT)
    {
        key.modifiers -= idle;
    }
    key
}

/// The modifiers held alone in a list that reads its own keys, such as Files
/// or History, which shows the layer of the held modifier as HIEW does.
#[derive(Clone, Copy)]
pub(super) struct HeldModifiers {
    held: ratatui::crossterm::event::KeyModifiers,
    #[cfg(unix)]
    keys: ModifierKeys,
}

impl Default for HeldModifiers {
    fn default() -> Self {
        Self {
            held: ratatui::crossterm::event::KeyModifiers::NONE,
            #[cfg(unix)]
            keys: ModifierKeys::default(),
        }
    }
}

impl HeldModifiers {
    #[cfg(unix)]
    pub(super) fn new(held: ratatui::crossterm::event::KeyModifiers, keys: ModifierKeys) -> Self {
        Self { held, keys }
    }

    #[cfg(windows)]
    pub(super) fn new(held: ratatui::crossterm::event::KeyModifiers) -> Self {
        Self { held }
    }

    pub(super) fn get(&self) -> ratatui::crossterm::event::KeyModifiers {
        self.held
    }

    /// The layer that the bar shows and the function keys use. HIEW 8.63
    /// treats held Ctrl+Shift as Ctrl and Alt+Shift as Alt, in these lists
    /// as in the view.
    pub(super) fn layer(&self) -> ratatui::crossterm::event::KeyModifiers {
        use ratatui::crossterm::event::KeyModifiers as Modifiers;
        let held = self.held & (Modifiers::SHIFT | Modifiers::CONTROL | Modifiers::ALT);
        if held == Modifiers::CONTROL | Modifiers::SHIFT {
            Modifiers::CONTROL
        } else if held == Modifiers::ALT | Modifiers::SHIFT {
            Modifiers::ALT
        } else {
            held
        }
    }

    #[cfg(unix)]
    pub(super) fn keys(&self) -> ModifierKeys {
        self.keys
    }

    #[cfg(test)]
    pub(super) fn hold(&mut self, held: ratatui::crossterm::event::KeyModifiers) {
        self.held = held;
    }

    /// Follow a modifier pressed or released alone. Returns whether the event
    /// was such a transition or a loss of focus, which releases every
    /// modifier; the list redraws its bar and reads nothing else from it.
    pub(super) fn track(&mut self, event: &InputEvent) -> bool {
        use ratatui::crossterm::event::Event as TerminalEvent;
        #[cfg(unix)]
        use ratatui::crossterm::event::KeyCode as Code;
        match event {
            #[cfg(windows)]
            InputEvent::Modifier { held, .. } => {
                self.held = *held;
                true
            }
            #[cfg(unix)]
            InputEvent::Terminal(TerminalEvent::Key(key)) => {
                let Code::Modifier(modifier) = key.code else {
                    return false;
                };
                if let Some(held) = self.keys.update(modifier, key.kind) {
                    self.held = held;
                }
                true
            }
            InputEvent::Terminal(TerminalEvent::FocusLost) => {
                *self = Self::default();
                true
            }
            _ => false,
        }
    }

    /// The key as the list dispatches it. A terminal can report Shift apart
    /// from a function key, or send F13 to F24 for Shift+F1 to Shift+F12.
    pub(super) fn key(
        &mut self,
        mut key: ratatui::crossterm::event::KeyEvent,
    ) -> ratatui::crossterm::event::KeyEvent {
        use ratatui::crossterm::event::{KeyCode as Code, KeyModifiers as Modifiers};
        // A function key pressed while a held pair shows its layer runs that
        // layer's command, as in HIEW 8.63.
        if matches!(key.code, Code::F(1..=12))
            && key.modifiers == self.held
            && self.layer() != self.held
        {
            key.modifiers = self.layer();
        }
        let explicit_shift = key.modifiers == Modifiers::SHIFT;
        let held_shift = key.modifiers.is_empty() && self.held == Modifiers::SHIFT;
        if let Code::F(slot @ 1..=24) = key.code
            && (explicit_shift || held_shift)
        {
            if slot > 12 {
                key.code = Code::F(slot - 12);
            }
            key.modifiers.insert(Modifiers::SHIFT);
        }
        // A console record carries the modifiers held with its key, and a
        // console can consume Shift when it produces a character.
        #[cfg(windows)]
        {
            let reported = if matches!(key.code, Code::Char(_)) {
                key.modifiers | Modifiers::SHIFT
            } else {
                key.modifiers
            };
            self.held &= reported;
        }
        movement_key(key)
    }
}
