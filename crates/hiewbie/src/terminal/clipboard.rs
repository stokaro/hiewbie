use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyEventKind, KeyModifiers};

type ClipboardText = Result<String, &'static str>;

pub(super) fn request(
    key: KeyEvent,
    limit: Option<usize>,
    read: impl FnOnce(usize) -> ClipboardText,
) -> Option<ClipboardText> {
    if key.kind == KeyEventKind::Press
        && matches!(
            (key.code, key.modifiers),
            (
                KeyCode::Char('v' | 'V'),
                KeyModifiers::CONTROL | KeyModifiers::ALT
            ) | (KeyCode::Insert, KeyModifiers::SHIFT)
        )
    {
        limit.map(read)
    } else {
        None
    }
}

#[cfg(windows)]
pub(super) fn read(limit: usize) -> ClipboardText {
    use hiewbie_windows_input::{ClipboardError, read_clipboard_text};

    read_clipboard_text(limit).map_err(|error| match error {
        ClipboardError::Unavailable => "Clipboard unavailable in this Windows session.",
        ClipboardError::NoText => "Clipboard has no Unicode text.",
        ClipboardError::InvalidText => "Clipboard text is malformed.",
        ClipboardError::TooLong => "Paste exceeds the field limit",
    })
}

#[cfg(not(windows))]
pub(super) fn read(_limit: usize) -> ClipboardText {
    Err("Clipboard unavailable. Use your terminal's bracketed paste.")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_an_explicit_press_in_an_active_field_reads_the_clipboard() {
        let read = |_| panic!("clipboard read outside an explicit paste action");
        for (key, limit) in [
            (
                KeyEvent::new(KeyCode::Char('v'), KeyModifiers::CONTROL),
                None,
            ),
            (KeyEvent::new(KeyCode::Insert, KeyModifiers::NONE), Some(40)),
            (
                KeyEvent::new(
                    KeyCode::Char('v'),
                    KeyModifiers::CONTROL | KeyModifiers::ALT,
                ),
                Some(40),
            ),
            (
                KeyEvent::new_with_kind(KeyCode::Insert, KeyModifiers::SHIFT, KeyEventKind::Repeat),
                Some(40),
            ),
            (
                KeyEvent::new_with_kind(
                    KeyCode::Char('v'),
                    KeyModifiers::CONTROL,
                    KeyEventKind::Release,
                ),
                Some(40),
            ),
        ] {
            assert!(request(key, limit, read).is_none());
        }

        for key in [
            KeyEvent::new(KeyCode::Char('v'), KeyModifiers::CONTROL),
            KeyEvent::new(KeyCode::Insert, KeyModifiers::SHIFT),
            KeyEvent::new(KeyCode::Char('v'), KeyModifiers::ALT),
        ] {
            let result = request(key, Some(40), |limit| {
                assert_eq!(limit, 40);
                Ok("literal text".into())
            });
            assert_eq!(result, Some(Ok("literal text".into())));
        }
    }
}
