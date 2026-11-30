//! Local extension for opt-in keyboard diagnostics.

use std::{cell::Cell, io};

use super::{read_internal, Event, EventFilter, InternalEvent, KeyCode, KeyModifiers};

thread_local! {
    static TRACKING: Cell<bool> = const { Cell::new(false) };
}

/// Track bounded shortcut sequences while running the synchronous input loop
/// on this thread. Regular typing and bracketed-paste data are excluded.
pub fn track_key_wire<T>(read: impl FnOnce() -> T) -> T {
    struct Restore(bool);
    impl Drop for Restore {
        fn drop(&mut self) {
            TRACKING.with(|tracking| tracking.set(self.0));
        }
    }

    let _restore = Restore(TRACKING.with(|tracking| tracking.replace(true)));
    read()
}

/// Read one event and the sequence captured by the same decoder when tracking
/// was active. Unsupported sequences, replies, and text do not have a capture.
pub fn read_with_key_wire() -> io::Result<(Event, Option<Box<[u8]>>)> {
    match read_internal(&EventFilter)? {
        InternalEvent::Event(event) => Ok((event, None)),
        InternalEvent::KeyWithWire(key, bytes) => Ok((Event::Key(key), Some(bytes))),
        _ => unreachable!(),
    }
}

pub(super) fn capture(event: InternalEvent, bytes: &[u8]) -> InternalEvent {
    if !TRACKING.with(Cell::get) || bytes.len() > 64 {
        return event;
    }
    let key = match &event {
        InternalEvent::Event(Event::Key(key)) => key,
        _ => return event,
    };
    let shortcut = key.modifiers.intersects(
        KeyModifiers::CONTROL
            | KeyModifiers::ALT
            | KeyModifiers::SUPER
            | KeyModifiers::HYPER
            | KeyModifiers::META,
    );
    if matches!(key.code, KeyCode::Char(_)) && !shortcut {
        return event;
    }
    // Kitty may send associated text as the third field even for shortcuts.
    if bytes.starts_with(b"\x1b[")
        && bytes.ends_with(b"u")
        && bytes.iter().filter(|&&byte| byte == b';').nth(1).is_some()
    {
        return event;
    }
    InternalEvent::KeyWithWire(*key, bytes.into())
}
