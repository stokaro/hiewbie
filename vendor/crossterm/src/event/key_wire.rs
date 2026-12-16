//! Local extension for opt-in keyboard diagnostics.

#[cfg(unix)]
use std::{cell::Cell, io};

#[cfg(unix)]
use super::{poll_internal, read_internal, Event, EventFilter, Filter, InternalEvent};
use super::{KeyCode, KeyEvent, KeyModifiers};

#[cfg(unix)]
thread_local! {
    static TRACKING: Cell<bool> = const { Cell::new(false) };
}

/// Track bounded shortcut sequences while running the synchronous input loop
/// on this thread. Regular typing and bracketed-paste data are excluded.
#[cfg(unix)]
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

/// Only mark rejected CSI or SS3 key sequences. Do not copy their payload
/// or treat private terminal status replies as shortcuts.
pub fn unsupported_vt_key(bytes: &[u8]) -> bool {
    matches!(
        bytes,
        [0x1b, b'[' | b'O', b'0'..=b'9' | b';' | b'@'..=b'~', ..]
    ) && matches!(bytes.last(), Some(b'@'..=b'~'))
}

#[cfg(unix)]
pub(super) fn rejected(bytes: &[u8]) -> bool {
    TRACKING.with(Cell::get) && unsupported_vt_key(bytes)
}

#[cfg(unix)]
struct ReportFilter;

#[cfg(unix)]
impl Filter for ReportFilter {
    fn eval(&self, event: &InternalEvent) -> bool {
        EventFilter.eval(event) || matches!(event, InternalEvent::UnknownKeySequence)
    }
}

/// Poll for the next diagnostic entry, including rejected key sequences.
#[cfg(unix)]
pub fn poll_with_key_wire(timeout: std::time::Duration) -> io::Result<bool> {
    poll_internal(Some(timeout), &ReportFilter)
}

/// Read the next diagnostic entry in input order. A rejected sequence has
/// neither an event nor bytes. Replies, ordinary text and paste have no capture.
#[cfg(unix)]
pub fn read_with_key_wire() -> io::Result<(Option<Event>, Option<Box<[u8]>>)> {
    match read_internal(&ReportFilter)? {
        InternalEvent::Event(event) => Ok((Some(event), None)),
        InternalEvent::KeyWithWire(key, bytes) => Ok((Some(Event::Key(key)), Some(bytes))),
        InternalEvent::UnknownKeySequence => Ok((None, None)),
        _ => unreachable!(),
    }
}

#[cfg(unix)]
pub(super) fn capture(event: InternalEvent, bytes: &[u8]) -> InternalEvent {
    if let InternalEvent::Event(Event::Key(key)) = &event {
        if TRACKING.with(Cell::get) && reportable_key_wire(key, bytes) {
            return InternalEvent::KeyWithWire(*key, bytes.into());
        }
    }
    event
}

/// Allow named keys and ASCII shortcut characters in diagnostics.
pub fn reportable_key(key: &KeyEvent) -> bool {
    let KeyCode::Char(ch) = key.code else {
        return true;
    };
    ch.is_ascii()
        && key.modifiers.intersects(
            KeyModifiers::CONTROL
                | KeyModifiers::ALT
                | KeyModifiers::SUPER
                | KeyModifiers::HYPER
                | KeyModifiers::META,
        )
}

/// Limit the data captured by a key report to recognized shortcuts.
pub fn reportable_key_wire(key: &KeyEvent, bytes: &[u8]) -> bool {
    if bytes.is_empty() || bytes.len() > 64 || !reportable_key(key) {
        return false;
    }
    // Kitty may send associated text as the third field even for shortcuts.
    if bytes.starts_with(b"\x1b[")
        && bytes.ends_with(b"u")
        && bytes.iter().filter(|&&byte| byte == b';').nth(1).is_some()
    {
        return false;
    }
    true
}
