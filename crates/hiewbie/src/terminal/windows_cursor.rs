use winconsole::console::{get_cursor_size, set_cursor_size};

/// The cursor height of the console, which is set back at the end.
pub(super) struct ConsoleCursor {
    original_size: Option<u8>,
}

impl ConsoleCursor {
    pub(super) fn capture() -> Self {
        Self {
            original_size: get_cursor_size().ok(),
        }
    }

    /// A console that refuses the height keeps the cursor style.
    pub(super) fn resize(&self, percent: u8) {
        if self.original_size.is_some() {
            let _ = set_cursor_size(percent);
        }
    }
}

impl Drop for ConsoleCursor {
    fn drop(&mut self) {
        if let Some(size) = self.original_size {
            let _ = set_cursor_size(size);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::settings::cursor::{CaretMode, Cursor, CursorShape};
    use crate::terminal::lifecycle::TerminalGuard;

    #[test]
    #[ignore = "requires an attached Windows console"]
    fn restores_the_previous_console_cursor_height() {
        let original = get_cursor_size().expect("read the primary console cursor height");
        let mut terminal = TerminalGuard::enter(false).expect("attach to the Windows console");
        let alternate_original = get_cursor_size().expect("read the alternate cursor height");
        for (mode, height) in [
            (Some(CaretMode::Overwrite), 12),
            (Some(CaretMode::Insert), 90),
            (Some(CaretMode::Edit), 12),
            (None, alternate_original),
        ] {
            terminal.set_input_caret(mode).unwrap();
            assert_eq!(get_cursor_size().unwrap(), height, "{mode:?}");
        }
        // A named shape has no height.
        terminal.set_cursor(Cursor {
            insert: CursorShape::Bar,
            ..Cursor::default()
        });
        terminal
            .set_input_caret(Some(CaretMode::Overwrite))
            .unwrap();
        terminal.set_input_caret(Some(CaretMode::Insert)).unwrap();
        assert_eq!(get_cursor_size().unwrap(), alternate_original);
        terminal
            .set_input_caret(Some(CaretMode::Overwrite))
            .unwrap();
        assert_eq!(get_cursor_size().unwrap(), 12);
        drop(terminal);
        assert_eq!(get_cursor_size().unwrap(), original);
    }
}
