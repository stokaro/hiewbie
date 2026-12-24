//! Keys that were typed before the user could see the result of the last one.
//!
//! They are dropped after a new frame is ready and before the terminal gets
//! it. A key that arrives later answers the frame that the user sees.

use std::collections::VecDeque;
use std::io;

use ratatui::crossterm::event::{Event, KeyCode, KeyEventKind};

use super::input::InputEvent;

/// The most records that one look at the queue takes.
const LOOK: usize = 128;

/// The next record of the terminal's queue.
pub(super) enum Waiting {
    Event(InputEvent),
    /// A record without an event, with others behind it.
    #[cfg_attr(
        not(windows),
        expect(dead_code, reason = "only a Windows console has them")
    )]
    Silent,
    Empty,
}

#[derive(Default)]
pub(super) struct Typeahead {
    /// The policy of the profile: every key makes the ones behind it stale.
    flush: bool,
    /// Ordinary keys that wait now are stale.
    due: bool,
    /// The other events that waited between them, in order.
    kept: VecDeque<InputEvent>,
}

impl Typeahead {
    pub(super) fn set_flush(&mut self, enabled: bool) {
        self.flush = enabled;
    }

    /// Drop the waiting keys once, whatever the profile says.
    pub(super) fn require_fresh_key(&mut self) {
        self.due = true;
    }

    /// Drop the ordinary keys that wait, if they are stale. Escape, Ctrl+C and
    /// everything that is not a key press stay for [`Self::take_kept`].
    pub(super) fn drop_waiting(
        &mut self,
        mut next: impl FnMut() -> io::Result<Waiting>,
    ) -> io::Result<()> {
        if !self.due || !self.kept.is_empty() {
            return Ok(());
        }
        for _ in 0..LOOK {
            match next()? {
                Waiting::Event(event) if is_ordinary_press(&event) => {}
                Waiting::Event(event) => self.kept.push_back(event),
                Waiting::Silent => {}
                Waiting::Empty => {
                    self.due = false;
                    break;
                }
            }
        }
        Ok(())
    }

    /// Whether more stale keys can wait than one look took.
    pub(super) fn is_due(&self) -> bool {
        self.due
    }

    pub(super) fn take_kept(&mut self) -> Option<InputEvent> {
        self.kept.pop_front()
    }

    /// The editor gets this event now.
    pub(super) fn deliver(&mut self, event: &InputEvent) {
        self.due = self.flush && is_ordinary_press(event);
    }
}

fn is_ordinary_press(event: &InputEvent) -> bool {
    matches!(event, InputEvent::Terminal(Event::Key(key)) if key.kind != KeyEventKind::Release
        && !matches!(key.code, KeyCode::Esc | KeyCode::Modifier(_))
        && !super::is_control_char(*key, 'c'))
}

#[cfg(test)]
mod tests {
    use ratatui::crossterm::event::KeyModifiers;

    use super::*;

    fn key(code: KeyCode) -> InputEvent {
        InputEvent::Terminal(Event::Key(ratatui::crossterm::event::KeyEvent::new(
            code,
            KeyModifiers::NONE,
        )))
    }

    fn name(event: InputEvent) -> String {
        match event {
            InputEvent::Terminal(Event::Key(key)) => key.code.to_string(),
            InputEvent::Terminal(Event::Paste(text)) => format!("paste {text}"),
            InputEvent::Terminal(Event::Resize(width, height)) => format!("{width}x{height}"),
            _ => "another event".into(),
        }
    }

    /// The queue of a terminal, and what the editor does with it.
    #[derive(Default)]
    struct Session {
        queue: VecDeque<InputEvent>,
        typeahead: Typeahead,
    }

    impl Session {
        fn draw(&mut self) {
            let queue = &mut self.queue;
            self.typeahead
                .drop_waiting(|| Ok(queue.pop_front().map_or(Waiting::Empty, Waiting::Event)))
                .unwrap();
        }

        /// What [`super::super::lifecycle::TerminalGuard::poll_input`] does.
        fn poll(&mut self) -> Option<String> {
            self.draw();
            let event = match self.typeahead.take_kept() {
                Some(event) => event,
                None if self.typeahead.is_due() => return None,
                None => self.queue.pop_front()?,
            };
            self.typeahead.deliver(&event);
            Some(name(event))
        }
    }

    #[test]
    fn a_key_after_the_frame_is_used_and_the_ones_before_it_are_dropped() {
        for required in [false, true] {
            let mut session = Session::default();
            session.typeahead.set_flush(!required);
            session
                .queue
                .extend([key(KeyCode::Right), key(KeyCode::Enter)]);
            assert_eq!(session.poll().as_deref(), Some("Right"));
            if required {
                session.typeahead.require_fresh_key();
            }
            session.draw();
            session.queue.push_back(key(KeyCode::Tab));
            assert_eq!(
                session.poll().as_deref(),
                Some("Tab"),
                "required: {required}"
            );
            assert_eq!(session.poll(), None);
        }
    }

    #[test]
    fn events_that_are_not_ordinary_keys_stay_in_order() {
        let mut session = Session::default();
        session.typeahead.set_flush(true);
        session.queue.extend([
            key(KeyCode::Down),
            key(KeyCode::Down),
            InputEvent::Terminal(Event::Resize(100, 35)),
            key(KeyCode::Down),
            InputEvent::Terminal(Event::Paste("41".into())),
            key(KeyCode::Esc),
        ]);
        assert_eq!(session.poll().as_deref(), Some("Down"));
        session.draw();
        session.queue.push_back(key(KeyCode::End));
        let rest: Vec<_> = std::iter::from_fn(|| session.poll()).collect();
        assert_eq!(rest, ["100x35", "paste 41", "Esc", "End"]);
    }

    #[test]
    fn typeahead_stays_without_the_policy() {
        let mut session = Session::default();
        session.queue.extend([key(KeyCode::Down), key(KeyCode::Up)]);
        assert_eq!(session.poll().as_deref(), Some("Down"));
        session.draw();
        assert_eq!(session.poll().as_deref(), Some("Up"));
    }

    #[test]
    fn a_long_queue_takes_several_looks_and_gives_no_stale_key() {
        let mut session = Session::default();
        session
            .queue
            .extend((0..=2 * LOOK).map(|_| key(KeyCode::Down)));
        session.typeahead.require_fresh_key();
        session.draw();
        assert!(session.typeahead.is_due());
        assert_eq!(session.poll(), None);
        assert_eq!(session.poll(), None);
        assert!(session.queue.is_empty());
        session.queue.push_back(key(KeyCode::Up));
        assert_eq!(session.poll().as_deref(), Some("Up"));
    }
}
