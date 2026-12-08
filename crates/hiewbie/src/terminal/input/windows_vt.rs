use std::time::{Duration, Instant};

use hiewbie_windows_input::DiagnosticKey;
use ratatui::crossterm::event::{
    Event, KeyCode, KeyEvent, KeyEventKind, KeyModifiers, parse_windows_vt_event,
    reportable_key_wire,
};

use super::{InputEvent, ReportedInput};
use crate::terminal::field::COMMAND_ARGUMENT_LIMIT;

const ESCAPE_WAIT: Duration = Duration::from_millis(35);
const MAX_SEQUENCE_BYTES: usize = 64;
// The command index has the largest field limit at 32 KiB of UTF-8.
const MAX_PASTE_UNITS: usize = COMMAND_ARGUMENT_LIMIT;
const PASTE_BEGIN: &[u8] = b"\x1b[200~";
const PASTE_END: &[u8] = b"\x1b[201~";

pub(super) struct WindowsVt {
    sequence: Vec<u8>,
    high_surrogate: Option<u16>,
    pending_escape: Option<(Instant, KeyModifiers)>,
    paste: Option<PasteFrame>,
    held_modifiers: KeyModifiers,
}

impl Default for WindowsVt {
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

impl WindowsVt {
    pub(super) fn set_held_modifiers(&mut self, held: KeyModifiers) {
        self.held_modifiers = held;
    }

    pub(super) fn observe_console_key(&mut self, key: KeyEvent) {
        if key.kind == KeyEventKind::Release {
            // ConPTY can send the press as an ESC byte and the release as a
            // native record. Preserve modifiers delivered with that release.
            if key.code == KeyCode::Esc
                && let Some((_, modifiers)) = &mut self.pending_escape
            {
                *modifiers |= key.modifiers;
            }
        } else if !key.modifiers.contains(KeyModifiers::CONTROL) {
            self.held_modifiers.remove(KeyModifiers::CONTROL);
        }
    }

    pub(super) fn is_pasting(&self) -> bool {
        self.paste.is_some()
    }

    pub(super) fn interrupt_paste(&mut self) {
        if let Some(paste) = &mut self.paste {
            paste.error = Some("Paste was interrupted by console input");
        }
    }

    pub(super) fn wait_for(&self, now: Instant, timeout: Duration) -> Duration {
        self.pending_escape.map_or(timeout, |(end, _)| {
            timeout.min(end.saturating_duration_since(now))
        })
    }

    pub(super) fn expire(&mut self, now: Instant, report: bool) -> Option<ReportedInput> {
        if self.pending_escape.is_some_and(|(end, _)| now >= end) {
            return self.finish_escape(report);
        }
        None
    }

    pub(super) fn finish_escape(&mut self, report: bool) -> Option<ReportedInput> {
        let (_, modifiers) = self.pending_escape.take()?;
        self.sequence.clear();
        let key = KeyEvent::new(KeyCode::Esc, modifiers);
        Some(vt_event(Event::Key(key), b"\x1b", report))
    }

    pub(super) fn push(&mut self, unit: u16, now: Instant, report: bool) -> Option<ReportedInput> {
        if let Some(paste) = &mut self.paste {
            if !paste.push(unit) {
                return None;
            }
            return self.paste.take().map(|frame| frame.finish().into());
        }

        let scalar = self.decode_unit(unit)?;
        if scalar == '\x1b' {
            let previous = self.finish_escape(report);
            self.sequence.clear();
            self.sequence.push(0x1b);
            self.pending_escape = Some((now + ESCAPE_WAIT, self.held_modifiers));
            return previous;
        }
        self.pending_escape = None;
        self.sequence
            .extend_from_slice(scalar.encode_utf8(&mut [0; 4]).as_bytes());
        if self.sequence == PASTE_BEGIN {
            self.sequence.clear();
            self.paste = Some(PasteFrame::default());
            return None;
        }

        let event = match parse_windows_vt_event(&self.sequence) {
            Ok(None) if self.sequence.len() < MAX_SEQUENCE_BYTES => return None,
            Ok(event) => event,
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
        input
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
