use std::{
    collections::VecDeque,
    time::{Duration, Instant},
};

use crate::event::{key_wire, sys::unix::parse::parse_event, InternalEvent};

// A legacy Alt chord and a VT sequence both begin with a bare Escape.
// Give a split prefix a short window without postponing unrelated input.
const ESCAPE_WAIT: Duration = Duration::from_millis(35);
const STATUS_HEADERS: [&[u8]; 2] = [b"\x1bP0$r", b"\x1bP1$r"];
const MAX_STATUS_REPLY: usize = 24;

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
            if self.ambiguous_status_prefix()
                && !STATUS_HEADERS.iter().any(|header| {
                    header.starts_with(&self.buffer) && header.get(self.buffer.len()) == Some(&byte)
                })
            {
                self.flush_alt_p();
            }
            self.buffer.push(byte);
            self.decode(true);
        }
        self.escape_deadline =
            (self.buffer == [0x1b] || self.ambiguous_status_prefix()).then(|| now + ESCAPE_WAIT);
    }

    fn decode(&mut self, more: bool) {
        if more && self.ambiguous_status_prefix() {
            return;
        }
        if STATUS_HEADERS
            .iter()
            .any(|header| self.buffer.starts_with(header))
        {
            if self.buffer.ends_with(b"\x1b\\") {
                let style = match self.buffer.as_slice() {
                    [0x1b, b'P', b'1', b'$', b'r', digit @ b'0'..=b'6', b' ', b'q', 0x1b, b'\\'] => {
                        Some(digit - b'0')
                    }
                    _ => None,
                };
                self.events.push_back(InternalEvent::CursorStyle(style));
                self.buffer.clear();
            } else if self.buffer.len() >= MAX_STATUS_REPLY {
                self.buffer.clear();
            }
            return;
        }
        match parse_event(&self.buffer, more) {
            Ok(Some(event)) => {
                self.events
                    .push_back(key_wire::capture(event, &self.buffer));
                self.buffer.clear();
            }
            Ok(None) => {}
            Err(_) => {
                if key_wire::rejected(&self.buffer) {
                    self.events.push_back(InternalEvent::UnknownKeySequence);
                }
                self.buffer.clear();
            }
        }
    }

    fn flush_escape(&mut self, now: Instant) {
        if matches!(self.escape_deadline, Some(deadline) if deadline <= now) {
            self.escape_deadline = None;
            if self.ambiguous_status_prefix() {
                self.flush_alt_p();
            } else {
                self.decode(false);
            }
        }
    }

    fn ambiguous_status_prefix(&self) -> bool {
        (2..STATUS_HEADERS[0].len()).contains(&self.buffer.len())
            && STATUS_HEADERS
                .iter()
                .any(|header| header.starts_with(&self.buffer))
    }

    fn flush_alt_p(&mut self) {
        let suffix = self.buffer.split_off(2);
        self.decode(false);
        for byte in suffix {
            self.buffer.push(byte);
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
    fn cursor_status_keeps_split_replies_out_of_key_events() {
        let first = Instant::now();
        let mut parser = Parser::default();
        parser.advance_at(b"\x1bP1$", first);
        assert!(parser.events.is_empty());
        parser.advance_at(b"r6 q\x1b\\\x1b[?25;2$y\x1b[?10", first + ESCAPE_WAIT / 2);
        parser.advance_at(
            b"49;1$y\x1b[?2004;3$y\x1b[?1004;0$y\x1bOP",
            first + ESCAPE_WAIT / 2,
        );
        assert_eq!(
            parser.events.into_iter().collect::<Vec<_>>(),
            [
                InternalEvent::CursorStyle(Some(6)),
                InternalEvent::PrivateModeStatus(25, Some(false)),
                InternalEvent::PrivateModeStatus(1049, Some(true)),
                InternalEvent::PrivateModeStatus(2004, Some(true)),
                InternalEvent::PrivateModeStatus(1004, None),
                InternalEvent::Event(Event::Key(KeyCode::F(1).into())),
            ]
        );
    }

    #[test]
    fn cursor_status_prefix_keeps_alt_p_and_following_input() {
        let first = Instant::now();
        let mut parser = Parser::default();
        parser.advance_at(b"\x1bP1", first);
        assert!(parser.events.is_empty());
        parser.advance_at(b"z", first + ESCAPE_WAIT);
        parser.advance_at(b"\x1bP0$r\x1b\\", first + ESCAPE_WAIT);
        assert_eq!(
            parser.events.into_iter().collect::<Vec<_>>(),
            [
                InternalEvent::Event(Event::Key(KeyEvent::new(
                    KeyCode::Char('P'),
                    KeyModifiers::ALT | KeyModifiers::SHIFT,
                ))),
                InternalEvent::Event(Event::Key(KeyCode::Char('1').into())),
                InternalEvent::Event(Event::Key(KeyCode::Char('z').into())),
                InternalEvent::CursorStyle(None),
            ]
        );
    }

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
