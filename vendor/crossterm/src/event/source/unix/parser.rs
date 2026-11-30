use std::{
    collections::VecDeque,
    time::{Duration, Instant},
};

use crate::event::{key_wire, sys::unix::parse::parse_event, InternalEvent};

// A legacy Alt chord and a VT sequence both begin with a bare Escape.
// Give a split prefix a short window without postponing unrelated input.
const ESCAPE_WAIT: Duration = Duration::from_millis(35);

pub(super) struct Parser {
    buffer: Vec<u8>,
    events: VecDeque<InternalEvent>,
    escape_deadline: Option<Instant>,
}

impl Default for Parser {
    fn default() -> Self {
        Self {
            buffer: Vec::with_capacity(256),
            events: VecDeque::with_capacity(128),
            escape_deadline: None,
        }
    }
}

impl Parser {
    pub(super) fn advance(&mut self, bytes: &[u8]) {
        self.advance_at(bytes, Instant::now());
    }

    fn advance_at(&mut self, bytes: &[u8], now: Instant) {
        self.flush_escape(now);
        for &byte in bytes {
            if self.buffer == [0x1b] && byte == 0x1b {
                // An Escape can immediately precede another Escape or an F-key.
                // Preserve the second byte as the start of the next event.
                self.decode(false);
            }
            self.buffer.push(byte);
            self.decode(true);
        }
        self.escape_deadline = (self.buffer == [0x1b]).then(|| now + ESCAPE_WAIT);
    }

    fn decode(&mut self, more: bool) {
        match parse_event(&self.buffer, more) {
            Ok(Some(event)) => {
                self.events
                    .push_back(key_wire::capture(event, &self.buffer));
                self.buffer.clear();
            }
            Ok(None) => {}
            Err(_) => self.buffer.clear(),
        }
    }

    fn flush_escape(&mut self, now: Instant) {
        if matches!(self.escape_deadline, Some(deadline) if deadline <= now) {
            self.escape_deadline = None;
            self.decode(false);
        }
    }

    pub(super) fn next(&mut self) -> Option<InternalEvent> {
        self.flush_escape(Instant::now());
        self.events.pop_front()
    }

    pub(super) fn poll_timeout(&self, timeout: Option<Duration>) -> Option<Duration> {
        match self.escape_deadline {
            Some(deadline) => {
                let remaining = deadline.saturating_duration_since(Instant::now());
                Some(timeout.map_or(remaining, |timeout| timeout.min(remaining)))
            }
            None => timeout,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::event::{Event, KeyCode, KeyEvent, KeyModifiers};

    #[test]
    fn a_split_escape_prefix_has_one_bounded_disambiguation_window() {
        let first = Instant::now();
        let escape = InternalEvent::Event(Event::Key(KeyCode::Esc.into()));
        for (suffix, delay, expected) in [
            (
                &b"a"[..],
                ESCAPE_WAIT / 2,
                vec![InternalEvent::Event(Event::Key(KeyEvent::new(
                    KeyCode::Char('a'),
                    KeyModifiers::ALT,
                )))],
            ),
            (
                &b"OP"[..],
                ESCAPE_WAIT / 2,
                vec![InternalEvent::Event(Event::Key(KeyCode::F(1).into()))],
            ),
            (
                &b"a"[..],
                ESCAPE_WAIT,
                vec![
                    escape.clone(),
                    InternalEvent::Event(Event::Key(KeyCode::Char('a').into())),
                ],
            ),
            (
                &b"\x1bOP"[..],
                ESCAPE_WAIT / 2,
                vec![
                    escape.clone(),
                    InternalEvent::Event(Event::Key(KeyCode::F(1).into())),
                ],
            ),
            (&b""[..], ESCAPE_WAIT, vec![escape]),
        ] {
            let mut parser = Parser::default();
            parser.advance_at(b"\x1b", first);
            assert!(parser.events.is_empty());
            if suffix.is_empty() {
                parser.flush_escape(first + delay);
            } else {
                parser.advance_at(suffix, first + delay);
            }
            assert_eq!(parser.events.into_iter().collect::<Vec<_>>(), expected);
        }
    }
}
