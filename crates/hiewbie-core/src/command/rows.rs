//! Movements that a recording repeats from another cursor position.

use std::num::NonZeroU8;

use super::{
    ByteSource, Command, Editor, Effect, Error, FileOffset, ViewMode, analysis_error,
    script::Recording,
};

/// A recording that is on hold, see [`Editor::pause_recording`].
#[must_use = "the recording ends when it is not resumed"]
pub struct PausedRecording(Option<Recording>);

impl<S: ByteSource> Editor<S> {
    /// Move by rows of `width` bytes and keep the column. The movement stops
    /// at the last row that has the column.
    pub(super) fn move_rows(&mut self, rows: i64, width: NonZeroU8) {
        let width = u64::from(width.get());
        let cursor = self.cursor.get();
        let target = if rows < 0 {
            cursor - rows.unsigned_abs().min(cursor / width) * width
        } else {
            let last = self.clamp(u64::MAX).get();
            let below = last.saturating_sub(cursor) / width;
            cursor + rows.unsigned_abs().min(below) * width
        };
        self.go_to_cell(target);
    }

    /// The first byte of the row at the cursor. `phase` is the first byte of
    /// a whole row in the file, for rows that do not start at a multiple of
    /// `width`.
    pub(super) fn row_start(&self, width: NonZeroU8, phase: u8) -> u64 {
        let cursor = self.cursor.get();
        match cursor.checked_sub(phase.into()) {
            Some(distance) => cursor - distance % u64::from(width.get()),
            None => 0,
        }
    }

    /// Select the last byte of the row at the cursor. With `eof`, an edit of
    /// a short last row selects the empty cell after the last byte.
    pub(super) fn go_to_row_end(&mut self, width: NonZeroU8, phase: u8, eof: bool) {
        let end = if self.cursor.get() < phase.into() {
            u64::from(phase) - 1
        } else {
            // A shifted last row can extend past the largest offset.
            self.row_start(width, phase)
                .saturating_add(u64::from(width.get()) - 1)
        };
        let length = self.document.len();
        if eof && end >= length && self.is_editing() && self.mode != ViewMode::Text {
            self.go_to_cell(length);
        } else {
            self.go_to_cell(self.clamp(end).get());
        }
    }

    pub(super) fn go_to_cell(&mut self, offset: u64) {
        self.analysis.symbol_mode = None;
        self.analysis.walk.clear();
        self.cursor = FileOffset::new(offset);
    }

    /// The rows of Text depend on the window and on the encoding, so the
    /// frontend finds the byte and gives it to [`Self::place_text_row`].
    pub(super) fn request_text_rows(&self, rows: i64) -> Result<Effect, Error> {
        if self.mode != ViewMode::Text {
            return Err(analysis_error("Text rows are available in Text mode"));
        }
        Ok(Effect::MoveTextRows(rows))
    }

    /// Complete [`Command::MoveTextRows`]. `offset` is the first byte of the
    /// new row, or the length of the file for the empty row after the text.
    pub fn place_text_row(&mut self, offset: FileOffset) {
        let offset = if self.is_editing() {
            self.clamp(offset.get()).get()
        } else {
            offset.get().min(self.document.len())
        };
        self.go_to_cell(offset);
    }

    /// Hold the recording while a key does more, or other, commands than the
    /// recording must repeat.
    pub fn pause_recording(&mut self) -> PausedRecording {
        PausedRecording(self.recording.take())
    }

    /// Continue the recording with the `steps` that stand for the key.
    pub fn resume_recording(&mut self, paused: PausedRecording, steps: &[Command]) {
        self.recording = paused.0;
        for &step in steps {
            self.record_completed(step);
        }
    }
}

#[cfg(test)]
mod tests {
    use crate::{Document, MemorySource};

    use super::*;

    fn editor(length: usize, cursor: u64) -> Editor<MemorySource> {
        let mut editor = Editor::new(Document::new(MemorySource::new(vec![0; length])), false);
        editor.dispatch(Command::SetMode(ViewMode::Hex)).unwrap();
        editor
            .dispatch(Command::Goto(FileOffset::new(cursor)))
            .unwrap();
        editor
    }

    fn after(length: usize, cursor: u64, editing: bool, command: Command) -> u64 {
        let mut editor = editor(length, cursor);
        if editing {
            editor.dispatch(Command::BeginEdit).unwrap();
        }
        editor.dispatch(command).unwrap();
        editor.cursor().get()
    }

    #[test]
    fn rows_keep_the_column_and_stop_at_the_last_row_that_has_it() {
        let width = NonZeroU8::new(16).unwrap();
        for (cursor, rows, expected) in [
            (3, 1, 19),
            (19, -1, 3),
            (3, -1, 3),
            (3, 2, 35),
            (3, 9, 35),
            (12, 9, 28),
            (39, 1, 39),
            (39, i64::MIN, 7),
            (7, i64::MAX, 39),
        ] {
            let command = Command::MoveRows { rows, width };
            assert_eq!(
                after(40, cursor, false, command),
                expected,
                "{cursor} {rows}"
            );
        }
        let command = Command::MoveRows { rows: 1, width };
        assert_eq!(after(0, 0, false, command), 0);
    }

    #[test]
    fn row_edges_follow_the_width_and_the_shift_of_the_rows() {
        let width = NonZeroU8::new(16).unwrap();
        for (cursor, phase, start, end) in [
            (0, 0, 0, 15),
            (15, 0, 0, 15),
            (16, 0, 16, 31),
            (16, 3, 3, 18),
            (19, 3, 19, 34),
            (2, 3, 0, 2),
            (38, 0, 32, 39),
        ] {
            let command = Command::GotoRowStart { width, phase };
            assert_eq!(after(40, cursor, false, command), start, "{cursor} {phase}");
            let command = Command::GotoRowEnd {
                width,
                phase,
                eof: false,
            };
            assert_eq!(after(40, cursor, true, command), end, "{cursor} {phase}");
        }
        let command = Command::GotoRowEnd {
            width,
            phase: 0,
            eof: true,
        };
        assert_eq!(after(40, 38, true, command), 40);
        assert_eq!(after(40, 38, false, command), 39);
        assert_eq!(after(40, 20, true, command), 31);
    }

    #[test]
    fn text_rows_ask_the_frontend_and_are_recorded_once() {
        let mut editor = editor(40, 0);
        assert!(editor.dispatch(Command::MoveTextRows(1)).is_err());
        editor.dispatch(Command::SetMode(ViewMode::Text)).unwrap();
        editor.begin_recording().unwrap();
        assert_eq!(
            editor.dispatch(Command::MoveTextRows(1)).unwrap(),
            Effect::MoveTextRows(1)
        );
        editor.place_text_row(FileOffset::new(8));
        assert_eq!(editor.cursor(), FileOffset::new(8));
        editor.place_text_row(FileOffset::new(41));
        assert_eq!(editor.cursor(), FileOffset::new(40));
        let steps = editor.finish_recording().unwrap().prepare().unwrap();
        assert_eq!(steps, [Command::MoveTextRows(1)]);
    }

    #[test]
    fn a_held_recording_keeps_only_the_steps_of_the_key() {
        let mut editor = editor(40, 0);
        editor.begin_recording().unwrap();
        editor.dispatch(Command::Move(1)).unwrap();
        let paused = editor.pause_recording();
        editor.dispatch(Command::Goto(FileOffset::new(9))).unwrap();
        editor.resume_recording(paused, &[Command::MoveCode(2)]);
        editor.dispatch(Command::Move(1)).unwrap();
        let steps = editor.finish_recording().unwrap().prepare().unwrap();
        assert_eq!(
            steps,
            [Command::Move(1), Command::MoveCode(2), Command::Move(1)]
        );
    }
}
