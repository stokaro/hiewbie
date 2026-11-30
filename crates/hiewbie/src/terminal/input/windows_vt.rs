use std::time::{Duration, Instant};

use ratatui::crossterm::event::{Event, KeyCode, parse_windows_vt_event};

use super::InputEvent;

const ESCAPE_WAIT: Duration = Duration::from_millis(35);
const MAX_SEQUENCE_BYTES: usize = 64;
// The command index has the largest field limit at 32 KiB of UTF-8.
const MAX_PASTE_UNITS: usize = 32 * 1024;
const PASTE_BEGIN: &[u8] = b"\x1b[200~";
const PASTE_END: &[u8] = b"\x1b[201~";

#[derive(Default)]
pub(super) struct WindowsVt {
    sequence: Vec<u8>,
    high_surrogate: Option<u16>,
    escape_deadline: Option<Instant>,
    paste: Option<PasteFrame>,
}

impl WindowsVt {
    pub(super) fn is_pasting(&self) -> bool {
        self.paste.is_some()
    }

    pub(super) fn interrupt_paste(&mut self) {
        if let Some(paste) = &mut self.paste {
            paste.error = Some("Paste was interrupted by console input");
        }
    }

    pub(super) fn wait_for(&self, now: Instant, timeout: Duration) -> Duration {
        self.escape_deadline.map_or(timeout, |end| {
            timeout.min(end.saturating_duration_since(now))
        })
    }

    pub(super) fn expire(&mut self, now: Instant) -> Option<InputEvent> {
        if self.escape_deadline.is_some_and(|end| now >= end) {
            return self.finish_escape();
        }
        None
    }

    pub(super) fn finish_escape(&mut self) -> Option<InputEvent> {
        self.escape_deadline.take()?;
        self.sequence.clear();
        Some(InputEvent::Terminal(Event::Key(KeyCode::Esc.into())))
    }

    pub(super) fn push(&mut self, unit: u16, now: Instant) -> Option<InputEvent> {
        if let Some(paste) = &mut self.paste {
            if !paste.push(unit) {
                return None;
            }
            return self.paste.take().map(PasteFrame::finish);
        }

        let scalar = self.decode_unit(unit)?;
        if scalar == '\x1b' {
            let previous = self.finish_escape();
            self.sequence.clear();
            self.sequence.push(0x1b);
            self.escape_deadline = Some(now + ESCAPE_WAIT);
            return previous;
        }
        self.escape_deadline = None;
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
        self.sequence.clear();
        event.map(InputEvent::Terminal)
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
            .filter_map(|unit| vt.push(unit, now))
            .collect()
    }

    #[test]
    fn paste_frames_hold_command_bytes_and_preserve_unicode() {
        let mut vt = WindowsVt::default();
        let now = Instant::now();
        assert!(feed(&mut vt, "\x1b[200", now).is_empty());
        assert!(vt.expire(now + ESCAPE_WAIT).is_none());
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
            assert!(vt.push(u16::from(b'x'), now).is_none());
        }
        assert!(feed(&mut vt, "\r\x1b[21~", now).is_empty());
        assert!(matches!(
            feed(&mut vt, "\x1b[201~", now).as_slice(),
            [InputEvent::PasteRejected("Paste exceeds the field limit")]
        ));

        assert!(feed(&mut vt, "\x1b[200~", now).is_empty());
        assert!(vt.push(0xd800, now).is_none());
        assert!(matches!(
            feed(&mut vt, "\x1b[201~", now).as_slice(),
            [InputEvent::PasteRejected("Paste contains invalid UTF-16")]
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
    fn a_lone_escape_and_the_following_paste_are_independent() {
        let mut vt = WindowsVt::default();
        let now = Instant::now();
        assert!(feed(&mut vt, "\x1b", now).is_empty());
        assert!(matches!(vt.expire(now + ESCAPE_WAIT),
            Some(InputEvent::Terminal(Event::Key(key))) if key.code == KeyCode::Esc));
        let events = feed(&mut vt, "\x1b\x1b[200~abc\x1b[201~", now);
        assert!(matches!(events.as_slice(), [
            InputEvent::Terminal(Event::Key(key)),
            InputEvent::Terminal(Event::Paste(text))
        ] if key.code == KeyCode::Esc && text == "abc"));
    }
}
