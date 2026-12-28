//! Movements that a recording repeats from another cursor position.

use std::num::NonZeroU16;

use std::collections::VecDeque;

use super::{
    ByteSource, Command, DecodeMode, Editor, Effect, Error, FileOffset, MAX_CODE_ROWS,
    MAX_INSTRUCTION_BYTES, RowEnd, ViewMode, analysis_error, script::Recording,
};
use crate::instructions::ContributedName;

/// The rows of HIEW's smallest window. A search for the rows above the cursor
/// starts at least this many instructions earlier.
const SCREEN_ROWS: usize = 23;

/// Text rows of one [`Command::MoveTextRows`]. Each row is read from the file,
/// so the count bounds the work of a script step.
const MAX_TEXT_ROWS: usize = 4096;

/// A key whose movement depends on the rows of the window.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum RowKey {
    Up,
    Down,
    PageUp,
    PageDown,
    FirstRow,
    LastRow,
}

/// Where Page Up leads in Decode.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct CodePage {
    /// The first row of the page.
    pub top: FileOffset,
    /// The last row of the page, which gets the cursor.
    pub cursor: FileOffset,
}

/// A recording that is on hold, see [`Editor::pause_recording`].
#[must_use = "the recording ends when it is not resumed"]
pub struct PausedRecording(Option<Recording>);

fn check_code_rows(count: usize) -> Result<(), Error> {
    if count > MAX_CODE_ROWS {
        return Err(Error::LimitExceeded {
            resource: "code navigation steps",
            limit: MAX_CODE_ROWS,
        });
    }
    Ok(())
}

impl<S: ByteSource> Editor<S> {
    /// Move by rows of `width` bytes and keep the column. The movement stops
    /// at the last row that has the column.
    pub(super) fn move_rows(&mut self, rows: i64, width: NonZeroU16) {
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
    pub(super) fn row_start(&self, width: NonZeroU16, phase: u8) -> u64 {
        let cursor = self.cursor.get();
        match cursor.checked_sub(phase.into()) {
            Some(distance) => cursor - distance % u64::from(width.get()),
            None => 0,
        }
    }

    /// Select the last byte of the row at the cursor. With `eof`, an edit of
    /// a short last row selects the empty cell after the last byte.
    pub(super) fn go_to_row_end(&mut self, width: NonZeroU16, phase: u8, eof: bool) {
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

    /// Perform [`Command::MoveOnScreen`] without its window.
    pub(super) fn move_on_screen(
        &mut self,
        rows: i32,
        width: Option<NonZeroU16>,
        inside: u64,
    ) -> Result<(), Error> {
        if let Some(width) = width {
            self.move_rows(rows.into(), width);
            return Ok(());
        }
        if self.mode != ViewMode::Code {
            return Err(analysis_error("Rows of instructions need Decode mode"));
        }
        let cursor = self.cursor;
        self.cursor = FileOffset::new(cursor.get().saturating_sub(inside));
        let count = rows.unsigned_abs() as usize;
        let moved = if rows < 0 {
            self.move_code_back(count)
        } else {
            self.move_code_down(count)
        };
        if moved.is_err() {
            self.cursor = cursor;
        }
        moved
    }

    /// Go down by rows of the listing, or to its last row.
    fn move_code_down(&mut self, count: usize) -> Result<(), Error> {
        check_code_rows(count)?;
        self.refresh_analysis();
        let mut left = count;
        while left > 0 {
            // The first row of the listing is the one at the cursor.
            let rows = self.code_listing(self.cursor, left.min(MAX_CODE_ROWS - 1) + 1)?;
            let below = rows.get(1..).unwrap_or_default();
            if below.is_empty() {
                break;
            }
            for row in below {
                self.analysis.remember_step(self.cursor, row.offset);
                self.cursor = row.offset;
            }
            left -= below.len();
        }
        Ok(())
    }

    fn move_code_back(&mut self, count: usize) -> Result<(), Error> {
        let rows = self.code_rows_above(self.cursor, count)?;
        if let Some(&first) = rows.front() {
            while self
                .analysis
                .walk
                .pop_back_if(|&mut (from, _)| from >= first)
                .is_some()
            {}
            self.cursor = first;
        }
        Ok(())
    }

    /// The page of Decode before the row `top`, as HIEW 8.63 shows it: the
    /// `rows` rows that end at `top`, or the first page of the file when there
    /// are fewer. The cursor goes to the last row.
    pub fn code_page_before(
        &mut self,
        top: FileOffset,
        rows: usize,
    ) -> Result<Option<CodePage>, Error> {
        let above = self.code_rows_above(top, rows)?;
        let (Some(&first), Some(&last)) = (above.front(), above.back()) else {
            return Ok(None);
        };
        if above.len() == rows {
            return Ok(Some(CodePage {
                top: first,
                cursor: last,
            }));
        }
        let top = FileOffset::new(0);
        let page = self.code_listing(top, rows)?;
        Ok(page.last().map(|row| CodePage {
            top,
            cursor: row.offset,
        }))
    }

    /// How many rows of the listing that starts at `top` lead from one byte to
    /// another, negative toward the start of the file.
    pub fn code_row_distance(
        &mut self,
        top: FileOffset,
        from: FileOffset,
        to: FileOffset,
    ) -> Result<i32, Error> {
        let mut rows = Vec::new();
        let mut next = top;
        // Both rows are at most two screens below the first one.
        for _ in 0..3 {
            rows.extend(self.code_listing(next, MAX_CODE_ROWS)?);
            let index = |offset| rows.iter().position(|row| row.contains(offset));
            if let Some((from, to)) = index(from).zip(index(to)) {
                return Ok(to as i32 - from as i32);
            }
            let Some(last) = rows.last() else {
                break;
            };
            next = FileOffset::new(last.offset.get() + last.instruction.length as u64);
        }
        Err(analysis_error("The row is not in this listing"))
    }

    fn code_listing(&mut self, top: FileOffset, rows: usize) -> Result<Vec<super::CodeRow>, Error> {
        let file_view = !self.is_editing();
        self.analysis
            .rows(&mut self.document, top, rows, true, file_view, None)
    }

    /// The starts of at most `count` rows that end at `origin`, the nearest one
    /// last. Rows that the cursor passed on its way down come first. The others
    /// are found like the row that Up shows above the first one of the screen.
    fn code_rows_above(
        &mut self,
        origin: FileOffset,
        count: usize,
    ) -> Result<VecDeque<FileOffset>, Error> {
        check_code_rows(count)?;
        self.refresh_analysis();
        let mut known = VecDeque::with_capacity(count);
        let mut at = origin;
        for &(from, to) in self.analysis.walk.iter().rev() {
            if known.len() == count || to != at {
                break;
            }
            known.push_front(from);
            at = from;
        }
        let missing = count - known.len();
        if missing == 0 || at.get() == 0 {
            return Ok(known);
        }
        let mut rows = self.decoded_rows_above(at, missing)?;
        rows.append(&mut known);
        Ok(rows)
    }

    fn decoded_rows_above(
        &mut self,
        origin: FileOffset,
        count: usize,
    ) -> Result<VecDeque<FileOffset>, Error> {
        let mode = self
            .decode_context()
            .mode
            .ok_or_else(|| analysis_error("select an instruction architecture"))?;
        let screen = count.max(SCREEN_ROWS) as u64;
        if mode.is_x86() {
            if count == 1 || self.is_editing() {
                return self.previous_x86_rows(origin, count.max(SCREEN_ROWS), count);
            }
            let start = origin
                .get()
                .saturating_sub(screen * MAX_INSTRUCTION_BYTES as u64);
            return Ok(self.rows_before(start, RowEnd::at(origin), count)?.0);
        }
        if matches!(mode, DecodeMode::Arm | DecodeMode::Thumb) {
            // Whole words keep A32 rows on the origin. A Thumb run that ends in
            // the middle of an instruction gives no rows.
            let start = origin.get() - (screen * 4).min(origin.get()) / 4 * 4;
            let (rows, end) = self.rows_before(start, RowEnd::at(origin), count)?;
            if end == origin.get() {
                return Ok(rows);
            }
        }
        let mut rows = VecDeque::with_capacity(count);
        let mut at = origin;
        while rows.len() < count && at.get() > 0 {
            let before = FileOffset::new(at.get() - 1);
            let previous = if let Some(start) = self.analysis.header_row_start(before) {
                start
            } else if let DecodeMode::Contributed(name) = mode {
                self.previous_contributed_row(at, name)?
            } else {
                let step = self.analysis.step_alignment(mode) as u64;
                FileOffset::new(at.get().saturating_sub(step))
            };
            if previous == at {
                break;
            }
            rows.push_front(previous);
            at = previous;
        }
        Ok(rows)
    }

    /// The first row of the last page, with the cursor on the last byte of the
    /// file. `None` leaves the byte at the top, for a decoder whose rows before
    /// it are not known.
    pub fn code_end_origin(&mut self, viewport_rows: usize) -> Result<Option<FileOffset>, Error> {
        check_code_rows(viewport_rows)?;
        self.refresh_analysis();
        let preceding = viewport_rows.saturating_sub(1);
        match self.aligned_rows_to(self.cursor, preceding)? {
            Some((rows, _)) => Ok(Some(rows.front().copied().unwrap_or(self.cursor))),
            None => self.code_context_origin(preceding, viewport_rows),
        }
    }

    /// Where the row with `offset` starts, for a page that begins there. The last
    /// byte of the file belongs to the last instruction. In the code of a plugin
    /// a byte at which no instruction can start belongs to the row before it.
    pub fn code_row_start(&mut self, offset: FileOffset) -> Result<FileOffset, Error> {
        self.refresh_analysis();
        if let Some(start) = self.analysis.header_row_start(offset) {
            return Ok(start);
        }
        let mode = self.decode_context().mode;
        let last = offset.get() + 1 == self.document.len();
        let found = if last && mode.is_some_and(DecodeMode::is_x86) {
            let room = (SCREEN_ROWS * MAX_INSTRUCTION_BYTES) as u64;
            let start = offset.get().saturating_sub(room);
            Some(self.rows_before(start, RowEnd::at(offset), 1)?)
        } else {
            let contributed = matches!(mode, Some(DecodeMode::Contributed(_)));
            let inside = self.row_alignment().is_some_and(|(alignment, _)| {
                last || contributed && self.aligned_start(offset, alignment) != offset
            });
            if inside {
                self.aligned_rows_to(offset, 1)?
            } else {
                None
            }
        };
        if let Some((rows, end)) = found
            && end > offset.get()
            && let Some(row) = rows.back()
        {
            return Ok(*row);
        }
        Ok(self.bundle_start(offset))
    }

    /// The number of bytes, more than one, at whose multiples the instructions
    /// of the decoder start, and the length of the longest one. `None` with
    /// bundles, records or addresses of several bytes, which have rules of
    /// their own.
    pub(super) fn row_alignment(&self) -> Option<(u64, u64)> {
        let mode = self.decode_context().mode?;
        let alignment = self.analysis.step_alignment(mode) as u64;
        let own_rules = self.has_fixed_rows() || self.analysis.address_unit() > 1;
        let longest = match mode {
            DecodeMode::Contributed(name) => self.longest_contributed(name, alignment),
            _ => mode.max_instruction_len() as u64,
        };
        (alignment > 1 && !own_rules).then_some((alignment, longest))
    }

    /// The last place at or before `offset` where an instruction can start.
    pub(super) fn aligned_start(&self, offset: FileOffset, alignment: u64) -> FileOffset {
        let Ok((address, _)) = self.analysis.address_at(offset) else {
            return offset;
        };
        let past = (address.get() - self.analysis.code_origin(address)) % alignment;
        FileOffset::new(offset.get().saturating_sub(past))
    }

    /// The bytes of the longest instruction of a plugin, or one step for a
    /// decoder that does not give it.
    pub(super) fn longest_contributed(&self, name: ContributedName, alignment: u64) -> u64 {
        self.analysis
            .contributed
            .architecture(name)
            .filter(|architecture| architecture.version >= 2 && architecture.config.is_none())
            .map_or(alignment, |architecture| u64::from(architecture.longest))
    }

    /// The last `count` rows of code with aligned instructions that start
    /// before `target`, and the end of the last one. The rows of a few more
    /// instructions before them lead to the ones that a walk from the start of
    /// the code shows.
    fn aligned_rows_to(
        &mut self,
        target: FileOffset,
        count: usize,
    ) -> Result<Option<(VecDeque<FileOffset>, u64)>, Error> {
        let Some((alignment, longest)) = self.row_alignment() else {
            return Ok(None);
        };
        let row = self.aligned_start(target, alignment).get();
        let screen = count.max(SCREEN_ROWS) as u64;
        let room = row.min(screen * longest);
        let start = row - room / alignment * alignment;
        self.rows_before(start, RowEnd::at(target), count).map(Some)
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
        if rows.unsigned_abs() > MAX_TEXT_ROWS as u64 {
            return Err(Error::LimitExceeded {
                resource: "Text navigation rows",
                limit: MAX_TEXT_ROWS,
            });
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
        let width = NonZeroU16::new(16).unwrap();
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
        let width = NonZeroU16::new(16).unwrap();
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
    fn text_rows_have_a_limit() {
        let mut editor = editor(40, 0);
        editor.dispatch(Command::SetMode(ViewMode::Text)).unwrap();
        let limit = MAX_TEXT_ROWS as i64;
        for rows in [limit, -limit] {
            let effect = editor.dispatch(Command::MoveTextRows(rows)).unwrap();
            assert_eq!(effect, Effect::MoveTextRows(rows));
        }
        for rows in [limit + 1, -limit - 1, i64::MAX, i64::MIN] {
            let error = editor.dispatch(Command::MoveTextRows(rows)).unwrap_err();
            assert_eq!(
                error.to_string(),
                "Text navigation rows exceeds the configured limit of 4096"
            );
        }
    }

    #[test]
    fn a_row_of_256_bytes_has_both_edges() {
        let width = NonZeroU16::new(256).unwrap();
        for (cursor, phase, start, end) in [(5, 0, 0, 255), (300, 0, 256, 511), (300, 7, 263, 518)]
        {
            let command = Command::GotoRowStart { width, phase };
            assert_eq!(after(600, cursor, true, command), start, "{cursor} {phase}");
            let command = Command::GotoRowEnd {
                width,
                phase,
                eof: false,
            };
            assert_eq!(after(600, cursor, true, command), end, "{cursor} {phase}");
        }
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

    /// Ten bytes with four instructions, and random bytes.
    fn listings() -> [(&'static str, Vec<u8>); 2] {
        [
            (
                "code",
                [0x55, 0x8b, 0xec, 0xb8, 1, 2, 3, 4, 0x5d, 0xc3].repeat(400),
            ),
            (
                "random",
                include_bytes!("../../../../tests/fixtures/decode_pages/random.bin").to_vec(),
            ),
        ]
    }

    fn listing(source: Vec<u8>, cursor: u64) -> Editor<MemorySource> {
        let mut editor =
            Editor::new(Document::new(MemorySource::new(source)), false).with_hiew_x86_decode();
        for command in [
            Command::SetMode(ViewMode::Code),
            Command::SetDecodeMode(Some(DecodeMode::X86_16)),
            Command::Goto(FileOffset::new(cursor)),
        ] {
            editor.dispatch(command).unwrap();
        }
        editor
    }

    /// Observed in registered HIEW 8.63 at 80x25 with an instruction set of
    /// 16 bits.
    struct Pages {
        /// The first row before the first Page Up.
        start: u64,
        /// The first row and the row with the cursor after each Page Up.
        above: [(u64, u64); 3],
        /// A first row with less than a page above it, and the row with the
        /// cursor on the first page of the file.
        near: (u64, u64),
    }

    const PAGES_OF_HIEW: [Pages; 2] = [
        Pages {
            start: 0x4f7,
            above: [(0x4d1, 0x4f6), (0x4ac, 0x4cf), (0x486, 0x4a9)],
            near: (0x1d, 0x26),
        },
        Pages {
            start: 0x4ef,
            above: [(0x4b8, 0x4ec), (0x480, 0x4b4), (0x450, 0x47e)],
            near: (0x16, 0x38),
        },
    ];

    #[test]
    fn a_page_of_decode_ends_before_the_window_like_hiew() {
        for ((name, source), pages) in listings().into_iter().zip(PAGES_OF_HIEW) {
            let mut editor = listing(source, pages.start);
            let mut top = FileOffset::new(pages.start);
            for (first, cursor) in pages.above {
                let page = editor.code_page_before(top, SCREEN_ROWS).unwrap().unwrap();
                assert_eq!(
                    (page.top.get(), page.cursor.get()),
                    (first, cursor),
                    "{name} above {top:?}"
                );
                top = page.top;
            }
            // Less than a page above the window gives the first page.
            let page = editor
                .code_page_before(FileOffset::new(pages.near.0), SCREEN_ROWS)
                .unwrap()
                .unwrap();
            assert_eq!(
                (page.top.get(), page.cursor.get()),
                (0, pages.near.1),
                "{name}"
            );
            let none = editor.code_page_before(FileOffset::new(0), SCREEN_ROWS);
            assert_eq!(none.unwrap(), None, "{name}");
        }
    }

    #[test]
    fn a_page_without_a_window_is_the_same_number_of_rows() {
        let step = |key, rows, inside| Command::MoveOnScreen {
            key,
            rows,
            width: None,
            inside,
        };
        for ((name, source), Pages { start, above, .. }) in
            listings().into_iter().zip(PAGES_OF_HIEW)
        {
            let mut editor = listing(source, start);
            let rows = SCREEN_ROWS as i32;
            editor.dispatch(step(RowKey::PageUp, -rows, 0)).unwrap();
            assert_eq!(editor.cursor().get(), above[0].0, "{name}");
            editor.dispatch(step(RowKey::PageDown, rows, 0)).unwrap();
            assert_eq!(editor.cursor().get(), start, "{name}");
            // Up after Down leads back over the same rows.
            editor.dispatch(step(RowKey::PageUp, -rows, 0)).unwrap();
            assert_eq!(editor.cursor().get(), above[0].0, "{name}");
        }

        // The start of the instruction counts, wherever the cursor is in it:
        // B8 01 02 is at 4F9h.
        let (_, source) = listings().into_iter().next().unwrap();
        let mut editor = listing(source, 0x4fb);
        editor.dispatch(step(RowKey::Down, 1, 2)).unwrap();
        assert_eq!(editor.cursor().get(), 0x4fc);
        editor.dispatch(Command::Goto(FileOffset::new(5))).unwrap();
        editor.dispatch(step(RowKey::Up, -9, 2)).unwrap();
        assert_eq!(editor.cursor().get(), 0);
        editor.dispatch(step(RowKey::LastRow, 3, 0)).unwrap();
        assert_eq!(editor.cursor().get(), 6);
        assert!(
            editor
                .dispatch(step(RowKey::Down, i32::MAX, 0))
                .unwrap_err()
                .to_string()
                .contains("code navigation steps")
        );
        assert_eq!(editor.cursor().get(), 6);
        // Rows of instructions need their view, rows of bytes a width.
        editor.dispatch(Command::SetMode(ViewMode::Hex)).unwrap();
        assert!(editor.dispatch(step(RowKey::Down, 1, 0)).is_err());
        editor
            .dispatch(Command::MoveOnScreen {
                key: RowKey::PageDown,
                rows: 23,
                width: NonZeroU16::new(16),
                inside: 0,
            })
            .unwrap();
        assert_eq!(editor.cursor().get(), 6 + 0x170);
    }

    #[test]
    fn a_discarded_edit_returns_to_the_byte_where_it_began() {
        for mode in [ViewMode::Hex, ViewMode::Code] {
            let mut editor = editor(0x100, 0x20);
            editor.dispatch(Command::SetMode(mode)).unwrap();
            for _ in 0..2 {
                editor.dispatch(Command::BeginEdit).unwrap();
                editor
                    .dispatch(Command::Goto(FileOffset::new(0x80)))
                    .unwrap();
                editor.dispatch(Command::WriteByte(1)).unwrap();
                editor.dispatch(Command::DiscardEdit).unwrap();
                assert_eq!(editor.cursor().get(), 0x20, "{mode:?}");
            }
        }
    }
}
