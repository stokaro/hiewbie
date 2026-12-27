use std::time::{Duration, Instant};

use hiewbie_windows_input::{DiagnosticKey, EncodedKey, Modifiers};
use ratatui::crossterm::event::{
    Event, KeyCode, KeyEvent, KeyEventKind, KeyModifiers, parse_windows_key_record,
    parse_windows_vt_event, reportable_key_wire, unsupported_vt_key,
};

use super::{InputEvent, ReportedInput};
use crate::terminal::field::COMMAND_ARGUMENT_LIMIT;

const ESCAPE_WAIT: Duration = Duration::from_millis(35);
const MAX_SEQUENCE_BYTES: usize = 64;
// The command index has the largest field limit at 32 KiB of UTF-8.
const MAX_PASTE_UNITS: usize = COMMAND_ARGUMENT_LIMIT;
const PASTE_BEGIN: &[u8] = b"\x1b[200~";
const PASTE_END: &[u8] = b"\x1b[201~";

pub(super) fn held_modifiers(modifiers: Modifiers) -> KeyModifiers {
    let mut held = KeyModifiers::empty();
    held.set(KeyModifiers::SHIFT, modifiers.shift);
    held.set(KeyModifiers::CONTROL, modifiers.control);
    held.set(KeyModifiers::ALT, modifiers.alt);
    held
}

/// Finds the release of a modifier that no record tells about. After Alt+Tab
/// the release goes to the other window, and the report about the focus can be
/// missing.
pub(super) struct LostRelease {
    /// The modifiers that the caller takes for held.
    reported: KeyModifiers,
    /// Those of them that were pressed on the keyboard of this computer. The
    /// keyboard of a user behind SSH is another one, so its keys are never here.
    seen: KeyModifiers,
}

impl Default for LostRelease {
    fn default() -> Self {
        Self {
            reported: KeyModifiers::NONE,
            seen: KeyModifiers::NONE,
        }
    }
}

impl LostRelease {
    /// Follow what the caller gets.
    pub(super) fn follow(&mut self, event: &InputEvent) {
        match event {
            InputEvent::Modifier { held, .. } => self.reported = *held,
            InputEvent::Terminal(Event::FocusLost | Event::FocusGained) => {
                self.reported = KeyModifiers::NONE;
            }
            InputEvent::Terminal(Event::Key(key)) => {
                let mut held = key.modifiers;
                if matches!(key.code, KeyCode::Char(_)) {
                    held |= KeyModifiers::SHIFT;
                }
                self.reported &= held;
            }
            _ => {}
        }
        self.seen &= self.reported;
    }

    /// The keyboard has these modifiers down, or had them down since the last call.
    pub(super) fn see(&mut self, used: KeyModifiers) {
        self.seen |= self.reported & used;
    }

    /// What is still held, when that is less than the caller knows. `records` has
    /// the modifiers of the last key record, and `down` those of the keyboard.
    pub(super) fn find(
        &mut self,
        records: KeyModifiers,
        down: KeyModifiers,
    ) -> Option<KeyModifiers> {
        let up = (self.seen - down) | (self.reported - records);
        if up.is_empty() {
            return None;
        }
        self.reported -= up;
        self.seen -= up;
        Some(self.reported)
    }
}

/// The input of a console with VT input.
///
/// The console sends characters and VT sequences. In win32-input-mode it
/// encodes each key record as one more sequence. Up to version 1.21 of Windows
/// Terminal, pasted text arrives as such records too.
#[derive(Default)]
pub(super) struct WindowsVt {
    stream: VtStream,
    /// The characters of the encoded records.
    typed: VtStream,
    ready: Option<ReportedInput>,
    /// Whether a key record goes to the caller as it is, to pass through a
    /// HEM module that hooked `ReadConsoleInputA`.
    pub(super) pass_keys: bool,
}

impl WindowsVt {
    pub(super) fn set_held_modifiers(&mut self, held: KeyModifiers) {
        self.stream.held_modifiers = held;
        self.typed.held_modifiers = held;
    }

    pub(super) fn held_modifiers(&self) -> KeyModifiers {
        self.stream.held_modifiers
    }

    pub(super) fn observe_console_key(&mut self, key: KeyEvent) {
        self.stream.observe_console_key(key);
        self.typed.observe_console_key(key);
    }

    pub(super) fn is_pasting(&self) -> bool {
        self.stream.is_pasting() || self.typed.is_pasting()
    }

    pub(super) fn interrupt_paste(&mut self) {
        self.stream.interrupt_paste();
        self.typed.interrupt_paste();
    }

    pub(super) fn wait_for(&self, now: Instant, timeout: Duration) -> Duration {
        self.typed.wait_for(now, self.stream.wait_for(now, timeout))
    }

    pub(super) fn expire(&mut self, now: Instant, report: bool) -> Option<ReportedInput> {
        self.stream
            .expire(now, report)
            .or_else(|| self.typed.expire(now, report))
    }

    pub(super) fn finish_escape(&mut self, report: bool) -> Option<ReportedInput> {
        self.stream
            .finish_escape(report)
            .or_else(|| self.typed.finish_escape(report))
    }

    /// The input that followed an Esc in the same record.
    pub(super) fn take_ready(&mut self) -> Option<ReportedInput> {
        self.ready.take()
    }

    /// The bytes of a sequence that the console stream began to give, which
    /// the reader forgets. The next reader gets the release of a modifier that
    /// is held now.
    pub(super) fn take_started(&mut self) -> Vec<u8> {
        self.set_held_modifiers(KeyModifiers::NONE);
        self.stream.pending_escape = None;
        std::mem::take(&mut self.stream.sequence)
    }

    pub(super) fn push(&mut self, unit: u16, now: Instant, report: bool) -> Option<ReportedInput> {
        match self.stream.push(unit, now, report)? {
            Decoded::Input(input) => {
                if matches!(
                    input.event,
                    Some(InputEvent::Terminal(Event::FocusLost | Event::FocusGained))
                ) {
                    self.set_held_modifiers(KeyModifiers::NONE);
                }
                Some(input)
            }
            // Pasted text stays text: a terminal that frames a paste in key
            // records sends the frame through the typed stream.
            Decoded::Key(key)
                if self.pass_keys && !report && !self.typed.is_busy() && !self.is_pasting() =>
            {
                Some(InputEvent::Record(key).into())
            }
            Decoded::Key(key) => self.push_key(&key, now, report),
        }
    }

    fn push_key(&mut self, key: &EncodedKey, now: Instant, report: bool) -> Option<ReportedInput> {
        // Every record has the modifiers held with it. After Alt+Tab the
        // release of Alt goes to the other window, so the last transition
        // read here can be out of date.
        self.set_held_modifiers(held_modifiers(key.held()));
        let escape = if ends_escape(key) {
            self.typed.finish_escape(report)
        } else {
            None
        };
        let input = self.decode_key(key, now, report);
        if escape.is_some() {
            self.ready = input;
            return escape;
        }
        input
    }

    fn decode_key(
        &mut self,
        key: &EncodedKey,
        now: Instant,
        report: bool,
    ) -> Option<ReportedInput> {
        if let Some(unit) = key.text()
            && (key.is_plain() || self.typed.is_busy())
        {
            return match self.typed.push(unit, now, report)? {
                Decoded::Input(input) if input.event.is_none() => Some(input),
                Decoded::Input(input) => Some(ReportedInput {
                    wire: None,
                    key: key.diagnostic().filter(|_| report),
                    ..input
                }),
                Decoded::Key(_) => None,
            };
        }
        let event = if let Some(transition) = key.modifier() {
            if self.is_pasting() {
                return None;
            }
            Some(InputEvent::Modifier {
                held: held_modifiers(transition.held),
                pressed: transition.pressed,
            })
        } else {
            parse_windows_key_record(
                key.virtual_key(),
                key.scan_code(),
                key.unit(),
                key.pressed(),
                key.control_flags(),
            )
            .map(InputEvent::Terminal)
        };
        if self.is_pasting() {
            if key.pressed() {
                self.interrupt_paste();
            }
            return None;
        }
        let input = ReportedInput {
            event,
            key: key.diagnostic().filter(|_| report),
            wire: None,
        };
        if input.event.is_none() && input.key.is_none() {
            return None;
        }
        Some(input)
    }
}

/// Whether this key tells that an Esc typed before it did not start a
/// sequence. Alt with a key arrives as one record, so only the frame of a
/// paste continues an Esc.
fn ends_escape(key: &EncodedKey) -> bool {
    match key.text() {
        Some(unit) => unit != u16::from(b'[') || !key.is_plain(),
        None => key.pressed() && key.modifier().is_none(),
    }
}

enum Decoded {
    Input(ReportedInput),
    Key(EncodedKey),
}

struct VtStream {
    sequence: Vec<u8>,
    high_surrogate: Option<u16>,
    pending_escape: Option<(Instant, KeyModifiers)>,
    paste: Option<PasteFrame>,
    held_modifiers: KeyModifiers,
}

impl Default for VtStream {
    fn default() -> Self {
        Self {
            sequence: Vec::new(),
            high_surrogate: None,
            pending_escape: None,
            paste: None,
            held_modifiers: KeyModifiers::NONE,
        }
    }
}

impl VtStream {
    fn is_busy(&self) -> bool {
        self.paste.is_some() || !self.sequence.is_empty()
    }

    fn observe_console_key(&mut self, key: KeyEvent) {
        if key.kind == KeyEventKind::Release {
            // ConPTY can send the press as an ESC byte and the release as a
            // native record. Preserve modifiers delivered with that release.
            if key.code == KeyCode::Esc
                && let Some((_, modifiers)) = &mut self.pending_escape
            {
                *modifiers |= key.modifiers;
            }
        }
        // The release of a modifier can go to another window, so a key without
        // it shows the release. A character can have consumed its Shift.
        let mut reported = key.modifiers;
        if matches!(key.code, KeyCode::Char(_)) {
            reported |= KeyModifiers::SHIFT;
        }
        self.held_modifiers &= reported;
    }

    fn is_pasting(&self) -> bool {
        self.paste.is_some()
    }

    fn interrupt_paste(&mut self) {
        if let Some(paste) = &mut self.paste {
            paste.error = Some("Paste was interrupted by console input");
        }
    }

    fn wait_for(&self, now: Instant, timeout: Duration) -> Duration {
        self.pending_escape.map_or(timeout, |(end, _)| {
            timeout.min(end.saturating_duration_since(now))
        })
    }

    fn expire(&mut self, now: Instant, report: bool) -> Option<ReportedInput> {
        if self.pending_escape.is_some_and(|(end, _)| now >= end) {
            return self.finish_escape(report);
        }
        None
    }

    fn finish_escape(&mut self, report: bool) -> Option<ReportedInput> {
        let (_, modifiers) = self.pending_escape.take()?;
        self.sequence.clear();
        let key = KeyEvent::new(KeyCode::Esc, modifiers);
        Some(vt_event(Event::Key(key), b"\x1b", report))
    }

    fn push(&mut self, unit: u16, now: Instant, report: bool) -> Option<Decoded> {
        if let Some(paste) = &mut self.paste {
            if !paste.push(unit) {
                return None;
            }
            let frame = self.paste.take()?;
            return Some(Decoded::Input(frame.finish().into()));
        }

        let scalar = self.decode_unit(unit)?;
        if scalar == '\x1b' {
            let previous = self.finish_escape(report);
            self.sequence.clear();
            self.sequence.push(0x1b);
            self.pending_escape = Some((now + ESCAPE_WAIT, self.held_modifiers));
            return previous.map(Decoded::Input);
        }
        self.pending_escape = None;
        self.sequence
            .extend_from_slice(scalar.encode_utf8(&mut [0; 4]).as_bytes());
        if self.sequence == PASTE_BEGIN {
            self.sequence.clear();
            self.paste = Some(PasteFrame::default());
            return None;
        }
        if scalar == '_'
            && let Some(key) = EncodedKey::parse(&self.sequence)
        {
            self.sequence.clear();
            return Some(Decoded::Key(key));
        }

        let event = match parse_windows_vt_event(&self.sequence) {
            Ok(None) if self.sequence.len() < MAX_SEQUENCE_BYTES => return None,
            Ok(event) => event,
            Err(_) if report && unsupported_vt_key(&self.sequence) => {
                self.sequence.clear();
                return Some(Decoded::Input(ReportedInput {
                    event: None,
                    wire: None,
                    key: None,
                }));
            }
            Err(_) => None,
        };
        let input = event.map(|mut event| {
            // Win32 can emit the same VT character for Multiply and
            // Ctrl+Multiply. An explicit console modifier supplies the distinction.
            if self.held_modifiers.contains(KeyModifiers::CONTROL)
                && !self.held_modifiers.contains(KeyModifiers::ALT)
                && self.sequence.as_slice() == b"*"
                && let Event::Key(key) = &mut event
            {
                key.modifiers.insert(KeyModifiers::CONTROL);
            }
            vt_event(event, &self.sequence, report)
        });
        self.sequence.clear();
        input.map(Decoded::Input)
    }

    fn decode_unit(&mut self, unit: u16) -> Option<char> {
        let high = self.high_surrogate.take();
        match unit {
            0xd800..=0xdbff => {
                self.high_surrogate = Some(unit);
                None
            }
            0xdc00..=0xdfff => char::decode_utf16([high?, unit]).next()?.ok(),
            _ => char::from_u32(u32::from(unit)),
        }
    }
}

fn vt_event(event: Event, bytes: &[u8], report: bool) -> ReportedInput {
    let mut wire = None;
    let mut diagnostic = None;
    if let Event::Key(key) = &event
        && report
    {
        // VT character packets do not carry the AltGr/composition flags from
        // Win32. Only explicit ASCII shortcut characters are reportable.
        let ctrl_alt_character = matches!(key.code, KeyCode::Char(_))
            && key
                .modifiers
                .contains(KeyModifiers::CONTROL | KeyModifiers::ALT);
        if !ctrl_alt_character && reportable_key_wire(key, bytes) {
            wire = Some(bytes.into());
        } else if matches!(key.code, KeyCode::Char(_)) {
            diagnostic = Some(DiagnosticKey::Text);
        }
    }
    ReportedInput {
        event: Some(InputEvent::Terminal(event)),
        wire,
        key: diagnostic,
    }
}

#[derive(Default)]
struct PasteFrame {
    content: Vec<u16>,
    end_prefix: usize,
    error: Option<&'static str>,
}

impl PasteFrame {
    /// Consume everything up to the closing delimiter, including after rejection.
    fn push(&mut self, unit: u16) -> bool {
        if unit == u16::from(PASTE_END[self.end_prefix]) {
            self.end_prefix += 1;
            return self.end_prefix == PASTE_END.len();
        }
        for &byte in &PASTE_END[..self.end_prefix] {
            self.append(u16::from(byte));
        }
        self.end_prefix = usize::from(unit == u16::from(PASTE_END[0]));
        if self.end_prefix == 0 {
            self.append(unit);
        }
        false
    }

    fn append(&mut self, unit: u16) {
        if self.error.is_some() {
            return;
        }
        if self.content.len() == MAX_PASTE_UNITS {
            self.error = Some("Paste exceeds the field limit");
        } else {
            self.content.push(unit);
        }
    }

    fn finish(self) -> InputEvent {
        match self.error {
            Some(error) => InputEvent::PasteRejected(error),
            None => match String::from_utf16(&self.content) {
                Ok(text) => InputEvent::Terminal(Event::Paste(text)),
                Err(_) => InputEvent::PasteRejected("Paste contains invalid UTF-16"),
            },
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn feed(vt: &mut WindowsVt, text: &str, now: Instant) -> Vec<InputEvent> {
        text.encode_utf16()
            .filter_map(|unit| vt.push(unit, now, false)?.event)
            .collect()
    }

    fn hold(held: KeyModifiers) -> InputEvent {
        InputEvent::Modifier {
            held,
            pressed: true,
        }
    }

    #[test]
    fn a_release_in_another_window_is_found_from_the_keyboard() {
        let (none, alt) = (KeyModifiers::NONE, KeyModifiers::ALT);
        let mut lost = LostRelease::default();
        lost.follow(&hold(alt));
        lost.see(alt);
        assert_eq!(lost.find(alt, alt), None, "Alt is still down");
        assert_eq!(lost.find(alt, none), Some(none));
        assert_eq!(lost.find(alt, none), None, "one report is enough");
    }

    #[test]
    fn only_the_modifier_that_went_up_is_released() {
        let (none, control, alt) = (KeyModifiers::NONE, KeyModifiers::CONTROL, KeyModifiers::ALT);
        let both = control | alt;
        let mut lost = LostRelease::default();
        lost.follow(&hold(both));
        lost.see(both);
        assert_eq!(lost.find(both, both), None);
        assert_eq!(lost.find(both, control), Some(control));
        assert_eq!(lost.find(control, none), Some(none));
    }

    #[test]
    fn a_modifier_from_another_keyboard_stays_held() {
        // Over SSH the keyboard of this computer never has the key down.
        let (none, alt) = (KeyModifiers::NONE, KeyModifiers::ALT);
        let mut lost = LostRelease::default();
        lost.see(alt);
        lost.follow(&hold(alt));
        for _ in 0..3 {
            lost.see(none);
            assert_eq!(lost.find(alt, none), None);
        }
    }

    #[test]
    fn a_release_that_only_a_later_record_shows_is_found() {
        let (none, shift) = (KeyModifiers::NONE, KeyModifiers::SHIFT);
        let mut lost = LostRelease::default();
        lost.follow(&hold(shift));
        assert_eq!(lost.find(shift, none), None);
        // A character can have used its Shift, so its event does not tell.
        let letter = KeyEvent::new(KeyCode::Char('a'), none);
        lost.follow(&InputEvent::Terminal(Event::Key(letter)));
        assert_eq!(lost.find(none, none), Some(none));
    }

    #[test]
    fn a_reported_release_leaves_nothing_to_find() {
        let (none, alt) = (KeyModifiers::NONE, KeyModifiers::ALT);
        for released in [hold(none), InputEvent::Terminal(Event::FocusLost)] {
            let mut lost = LostRelease::default();
            lost.follow(&hold(alt));
            lost.see(alt);
            lost.follow(&released);
            assert_eq!(lost.find(none, none), None);
        }
    }

    #[test]
    fn unknown_vt_keys_are_report_only_and_never_include_bytes() {
        let now = Instant::now();
        let mut vt = WindowsVt::default();
        for report in [false, true] {
            let entries: Vec<_> = "\x1b[99~\x1b[200~\x1b[99~\x1b[201~\x1bOP"
                .encode_utf16()
                .filter_map(|unit| vt.push(unit, now, report))
                .collect();
            assert_eq!(entries.len(), 2 + usize::from(report));
            if report {
                assert!(
                    entries[0].event.is_none()
                        && entries[0].key.is_none()
                        && entries[0].wire.is_none()
                );
            }
            let rest = &entries[usize::from(report)..];
            assert!(
                matches!(&rest[0].event, Some(InputEvent::Terminal(Event::Paste(text))) if text == "\x1b[99~")
            );
            assert!(
                matches!(&rest[1].event, Some(InputEvent::Terminal(Event::Key(key))) if key.code == KeyCode::F(1))
            );
        }
    }

    #[test]
    fn paste_frames_hold_command_bytes_and_preserve_unicode() {
        let mut vt = WindowsVt::default();
        let now = Instant::now();
        assert!(feed(&mut vt, "\x1b[200", now).is_empty());
        assert!(
            vt.expire(now + ESCAPE_WAIT, false)
                .and_then(|input| input.event)
                .is_none()
        );
        assert!(feed(&mut vt, "~🦀\r\x1b[21~\x1b[201", now).is_empty());
        let events = feed(&mut vt, "~\x1bOP", now);
        assert!(matches!(events.as_slice(), [
            InputEvent::Terminal(Event::Paste(text)),
            InputEvent::Terminal(Event::Key(key))
        ] if text == "🦀\r\x1b[21~" && key.code == KeyCode::F(1)));
    }

    #[test]
    fn rejected_frames_still_consume_their_control_bytes() {
        let mut vt = WindowsVt::default();
        let now = Instant::now();
        assert!(feed(&mut vt, "\x1b[200~", now).is_empty());
        for _ in 0..=MAX_PASTE_UNITS {
            assert!(vt.push(u16::from(b'x'), now, false).is_none());
        }
        assert!(feed(&mut vt, "\r\x1b[21~", now).is_empty());
        assert!(matches!(
            feed(&mut vt, "\x1b[201~", now).as_slice(),
            [InputEvent::PasteRejected("Paste exceeds the field limit")]
        ));

        assert!(feed(&mut vt, "\x1b[200~", now).is_empty());
        assert!(vt.push(0xd800, now, false).is_none());
        assert!(matches!(
            feed(&mut vt, "\x1b[201~", now).as_slice(),
            [InputEvent::PasteRejected("Paste contains invalid UTF-16")]
        ));
    }

    #[test]
    fn conpty_multiply_uses_explicit_control_without_reinterpreting_paste() {
        let mut vt = WindowsVt::default();
        let now = Instant::now();
        for modifiers in [
            KeyModifiers::NONE,
            KeyModifiers::CONTROL,
            KeyModifiers::NONE,
        ] {
            vt.set_held_modifiers(modifiers);
            assert!(matches!(
                feed(&mut vt, "*", now).as_slice(),
                [InputEvent::Terminal(Event::Key(key))]
                    if key.code == KeyCode::Char('*') && key.modifiers == modifiers
            ));
        }
        vt.set_held_modifiers(KeyModifiers::CONTROL);
        assert!(matches!(
            feed(&mut vt, "\x1b[200~*\x1b[201~", now).as_slice(),
            [InputEvent::Terminal(Event::Paste(text))] if text == "*"
        ));
    }

    /// The record of a key press as win32-input-mode encodes it.
    fn record(key: u16, unit: char, flags: u32) -> String {
        format!("\x1b[{key};0;{};1;{flags};1_", u32::from(unit))
    }

    #[test]
    fn encoded_records_bring_modifiers_chords_and_text() {
        let mut vt = WindowsVt::default();
        let now = Instant::now();
        let events = feed(&mut vt, "\x1b[17;29;0;1;8;1_\x1b[17;29;0;0;0;1_", now);
        assert!(matches!(
            events.as_slice(),
            [
                InputEvent::Modifier {
                    held: KeyModifiers::CONTROL,
                    pressed: true
                },
                InputEvent::Modifier {
                    held: KeyModifiers::NONE,
                    pressed: false
                }
            ]
        ));
        for (input, code, modifiers) in [
            (record(0x72, '\0', 2), KeyCode::F(3), KeyModifiers::ALT),
            (record(0x76, '\0', 0x10), KeyCode::F(7), KeyModifiers::SHIFT),
            (
                record(0x6a, '*', 8),
                KeyCode::Char('*'),
                KeyModifiers::CONTROL,
            ),
            (
                record(0x50, '\x10', 8),
                KeyCode::Char('p'),
                KeyModifiers::CONTROL,
            ),
            (record(0x50, 'p', 2), KeyCode::Char('p'), KeyModifiers::ALT),
            (record(0x41, 'a', 0), KeyCode::Char('a'), KeyModifiers::NONE),
            // AltGr types a character and is no chord.
            (record(0x51, '@', 9), KeyCode::Char('@'), KeyModifiers::NONE),
            (record(0x0d, '\r', 0), KeyCode::Enter, KeyModifiers::NONE),
        ] {
            let events = feed(&mut vt, &input, now);
            assert!(
                matches!(events.as_slice(), [InputEvent::Terminal(Event::Key(key))]
                    if key.code == code && key.modifiers == modifiers
                        && key.kind == KeyEventKind::Press),
                "{input:?}"
            );
        }
        // Both halves of a character outside the first plane.
        let crab = "🦀"
            .encode_utf16()
            .map(|unit| format!("\x1b[0;0;{unit};1;0;1_"))
            .collect::<String>();
        assert!(matches!(feed(&mut vt, &crab, now).as_slice(),
            [InputEvent::Terminal(Event::Key(key))] if key.code == KeyCode::Char('🦀')));
    }

    #[test]
    fn an_encoded_paste_does_not_run_commands() {
        let mut vt = WindowsVt::default();
        let now = Instant::now();
        let encoded = |text: &str| {
            text.chars()
                .map(|character| match character {
                    '\x1b' => record(0x1b, character, 0) + "\x1b[27;1;27;0;0;1_",
                    '\r' => record(0x0d, character, 0),
                    _ => record(0x30, character, 0),
                })
                .collect::<String>()
        };
        let events = feed(&mut vt, &encoded("\x1b[200~q\r\x1b[21~\x1b[201~"), now);
        let pasted = events
            .iter()
            .filter(|event| !matches!(event, InputEvent::Terminal(Event::Key(key)) if key.kind == KeyEventKind::Release))
            .collect::<Vec<_>>();
        assert!(matches!(pasted.as_slice(),
            [InputEvent::Terminal(Event::Paste(text))] if text == "q\r\x1b[21~"));
        assert!(!vt.is_pasting());

        // The paste of a newer console is not encoded.
        let events = feed(&mut vt, "\x1b[200~q\x1b[201~", now);
        assert!(matches!(events.as_slice(),
            [InputEvent::Terminal(Event::Paste(text))] if text == "q"));
    }

    #[test]
    fn an_encoded_escape_comes_before_the_key_that_follows_it() {
        let mut vt = WindowsVt::default();
        let now = Instant::now();
        assert!(feed(&mut vt, &record(0x1b, '\x1b', 0), now).is_empty());
        let events = feed(&mut vt, &record(0x79, '\0', 0), now);
        assert!(matches!(events.as_slice(),
            [InputEvent::Terminal(Event::Key(key))] if key.code == KeyCode::Esc));
        assert!(matches!(vt.take_ready().and_then(|input| input.event),
            Some(InputEvent::Terminal(Event::Key(key))) if key.code == KeyCode::F(10)));

        assert!(feed(&mut vt, &record(0x1b, '\x1b', 0), now).is_empty());
        assert_eq!(vt.wait_for(now, Duration::from_secs(1)), ESCAPE_WAIT);
        let escape = vt
            .expire(now + ESCAPE_WAIT, false)
            .and_then(|input| input.event);
        assert!(matches!(escape,
            Some(InputEvent::Terminal(Event::Key(key))) if key.code == KeyCode::Esc));
    }

    fn is_key(event: Option<&InputEvent>, code: KeyCode, modifiers: KeyModifiers) -> bool {
        matches!(event, Some(InputEvent::Terminal(Event::Key(key)))
            if key.code == code && key.modifiers == modifiers)
    }

    #[test]
    fn escape_is_plain_after_alt_was_released_in_another_window() {
        const ALT_PRESS: &str = "\x1b[18;56;0;1;2;1_";
        let now = Instant::now();
        let expired = |vt: &mut WindowsVt| {
            vt.expire(now + ESCAPE_WAIT, false)
                .and_then(|input| input.event)
        };

        let mut vt = WindowsVt::default();
        assert_eq!(feed(&mut vt, ALT_PRESS, now).len(), 1);
        assert!(feed(&mut vt, &record(0x1b, '\x1b', 0), now).is_empty());
        // An Alt pressed after Esc does not belong to it either.
        let release = feed(&mut vt, "\x1b[27;1;27;0;2;1_", now);
        assert_eq!(release.len(), 1);
        assert!(is_key(
            expired(&mut vt).as_ref(),
            KeyCode::Esc,
            KeyModifiers::NONE
        ));

        // A console that sends Esc as a character. The key read before it, or
        // the report of the focus, tells that Alt is up.
        for before in ["\x1b[O", "\x1b[I"] {
            let mut vt = WindowsVt::default();
            vt.set_held_modifiers(KeyModifiers::ALT);
            assert_eq!(feed(&mut vt, before, now).len(), 1);
            assert!(feed(&mut vt, "\x1b", now).is_empty());
            assert!(is_key(
                expired(&mut vt).as_ref(),
                KeyCode::Esc,
                KeyModifiers::NONE
            ));
        }
        for kind in [KeyEventKind::Press, KeyEventKind::Release] {
            let mut vt = WindowsVt::default();
            vt.set_held_modifiers(KeyModifiers::ALT);
            vt.observe_console_key(KeyEvent::new_with_kind(
                KeyCode::F(7),
                KeyModifiers::NONE,
                kind,
            ));
            assert!(feed(&mut vt, "\x1b", now).is_empty());
            assert!(is_key(
                expired(&mut vt).as_ref(),
                KeyCode::Esc,
                KeyModifiers::NONE
            ));
        }

        let mut vt = WindowsVt::default();
        vt.set_held_modifiers(KeyModifiers::ALT);
        assert!(vt.take_started().is_empty());
        assert!(feed(&mut vt, "\x1b", now).is_empty());
        assert!(is_key(
            expired(&mut vt).as_ref(),
            KeyCode::Esc,
            KeyModifiers::NONE
        ));
    }

    #[test]
    fn a_key_typed_right_after_an_encoded_escape_is_no_alt_chord() {
        let now = Instant::now();
        for (input, code, modifiers) in [
            (record(0x41, 'a', 0), KeyCode::Char('a'), KeyModifiers::NONE),
            (record(0x0d, '\r', 0), KeyCode::Enter, KeyModifiers::NONE),
            (record(0x50, 'p', 2), KeyCode::Char('p'), KeyModifiers::ALT),
            (
                record(0x50, '\x10', 8),
                KeyCode::Char('p'),
                KeyModifiers::CONTROL,
            ),
        ] {
            let mut vt = WindowsVt::default();
            let mut events = feed(&mut vt, &record(0x1b, '\x1b', 0), now);
            events.extend(feed(&mut vt, &input, now));
            assert_eq!(events.len(), 1, "{input:?}");
            assert!(is_key(events.first(), KeyCode::Esc, KeyModifiers::NONE));
            let key = vt.take_ready().and_then(|input| input.event);
            assert!(is_key(key.as_ref(), code, modifiers), "{input:?}");
            assert!(!vt.typed.is_busy());
        }

        let mut vt = WindowsVt::default();
        assert!(feed(&mut vt, &record(0x1b, '\x1b', 0), now).is_empty());
        let events = feed(&mut vt, &record(0x1b, '\x1b', 0), now);
        assert_eq!(events.len(), 1);
        assert!(is_key(events.first(), KeyCode::Esc, KeyModifiers::NONE));
        assert!(vt.take_ready().is_none());
        assert_eq!(vt.wait_for(now, Duration::from_secs(1)), ESCAPE_WAIT);
    }

    #[test]
    fn the_report_shows_the_record_of_an_encoded_key() {
        let mut vt = WindowsVt::default();
        let now = Instant::now();
        let mut report = |text: &str| {
            text.encode_utf16()
                .find_map(|unit| vt.push(unit, now, true))
                .unwrap()
        };
        let chord = report(&record(0x72, '\0', 2));
        assert!(chord.wire.is_none());
        assert!(matches!(
            chord.key,
            Some(DiagnosticKey::Physical {
                virtual_key: 0x72,
                control_flags: 2,
                ..
            })
        ));
        let typed = report(&record(0x41, 'a', 0));
        assert!(typed.wire.is_none() && typed.key == Some(DiagnosticKey::Text));
    }

    #[test]
    fn conpty_alt_f3_is_a_key_press() {
        use ratatui::crossterm::event::{KeyEventKind, KeyModifiers};

        let events = feed(&mut WindowsVt::default(), "\x1b[1;3R", Instant::now());
        assert!(
            matches!(events.as_slice(), [InputEvent::Terminal(Event::Key(key))]
            if key.code == KeyCode::F(3)
                && key.modifiers == KeyModifiers::ALT
                && key.kind == KeyEventKind::Press)
        );
    }

    #[test]
    fn report_pairs_split_shortcuts_and_escapes_with_their_bytes() {
        let mut vt = WindowsVt::default();
        let now = Instant::now();
        for unit in "\x1b[1;3".encode_utf16() {
            assert!(vt.push(unit, now, true).is_none());
        }
        let shortcut = vt.push(u16::from(b'R'), now, true).unwrap();
        assert!(
            matches!(shortcut.event, Some(InputEvent::Terminal(Event::Key(key)))
            if key.code == KeyCode::F(3) && key.modifiers == KeyModifiers::ALT)
        );
        assert_eq!(shortcut.wire.as_deref(), Some(b"\x1b[1;3R".as_slice()));

        assert!(vt.push(0x1b, now, true).is_none());
        let escape = vt.expire(now + ESCAPE_WAIT, true).unwrap();
        assert_eq!(escape.wire.as_deref(), Some(b"\x1b".as_slice()));

        let chord = "\x1bp"
            .encode_utf16()
            .find_map(|unit| vt.push(unit, now, true))
            .unwrap();
        assert_eq!(chord.wire.as_deref(), Some(b"\x1bp".as_slice()));
        for unit in "\x1b[1;3".encode_utf16() {
            assert!(vt.push(unit, now, false).is_none());
        }
        assert!(vt.push(u16::from(b'R'), now, false).unwrap().wire.is_none());
    }

    #[test]
    fn report_omits_typing_paste_and_composed_or_associated_text() {
        let mut vt = WindowsVt::default();
        let now = Instant::now();
        for text in ["a", "é", "\x1bé", "\x1b[64;7u", "\x1b[97;3;987u"] {
            let input = text
                .encode_utf16()
                .find_map(|unit| vt.push(unit, now, true))
                .unwrap();
            assert_eq!(input.key, Some(DiagnosticKey::Text), "{text:?}");
            assert!(input.wire.is_none(), "{text:?}");
        }
        let paste = "\x1b[200~private\r\x1b[1;3R\x1b[201~";
        let input = paste
            .encode_utf16()
            .find_map(|unit| vt.push(unit, now, true))
            .unwrap();
        assert!(matches!(
            input.event,
            Some(InputEvent::Terminal(Event::Paste(_)))
        ));
        assert!(input.wire.is_none());
    }

    #[test]
    fn a_lone_escape_and_the_following_paste_are_independent() {
        let mut vt = WindowsVt::default();
        let now = Instant::now();
        assert!(feed(&mut vt, "\x1b", now).is_empty());
        assert!(
            matches!(vt.expire(now + ESCAPE_WAIT, false).and_then(|input| input.event),
            Some(InputEvent::Terminal(Event::Key(key))) if key.code == KeyCode::Esc)
        );
        let events = feed(&mut vt, "\x1b\x1b[200~abc\x1b[201~", now);
        assert!(matches!(events.as_slice(), [
            InputEvent::Terminal(Event::Key(key)),
            InputEvent::Terminal(Event::Paste(text))
        ] if key.code == KeyCode::Esc && text == "abc"));
    }

    #[test]
    fn conpty_keeps_escape_modifiers_and_consecutive_plain_escapes() {
        let mut vt = WindowsVt::default();
        let now = Instant::now();

        vt.set_held_modifiers(KeyModifiers::ALT);
        assert!(feed(&mut vt, "\x1b", now).is_empty());
        vt.set_held_modifiers(KeyModifiers::NONE);
        assert!(matches!(
            vt.expire(now + ESCAPE_WAIT, false).and_then(|input| input.event),
            Some(InputEvent::Terminal(Event::Key(key)))
                if key == KeyEvent::new(KeyCode::Esc, KeyModifiers::ALT)
        ));

        assert!(feed(&mut vt, "\x1b", now).is_empty());
        vt.observe_console_key(KeyEvent::new_with_kind(
            KeyCode::Esc,
            KeyModifiers::SHIFT,
            KeyEventKind::Release,
        ));
        assert!(matches!(
            vt.expire(now + ESCAPE_WAIT, false).and_then(|input| input.event),
            Some(InputEvent::Terminal(Event::Key(key)))
                if key == KeyEvent::new(KeyCode::Esc, KeyModifiers::SHIFT)
        ));

        assert!(matches!(
            feed(&mut vt, "\x1b\x1b", now).as_slice(),
            [InputEvent::Terminal(Event::Key(key))] if *key == KeyCode::Esc.into()
        ));
        assert!(matches!(
            vt.expire(now + ESCAPE_WAIT, false).and_then(|input| input.event),
            Some(InputEvent::Terminal(Event::Key(key))) if key == KeyCode::Esc.into()
        ));
    }
}
