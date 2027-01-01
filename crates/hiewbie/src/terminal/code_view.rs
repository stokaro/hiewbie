use std::num::NonZeroU16;
use std::ops::Range;

use hiewbie_core::listing::{
    CodeRows, OpcodeColumn, RowSettings, TextKind, TextPart, append_cpu_note, display_address,
    incoming_label, read_names, shorten_name, wide_display_address,
};
use hiewbie_core::{
    ByteSource, CodePage, CodeRow, Command, DecodeContext, FileOffset, MAX_NAVIGATION_HISTORY,
    RowKey,
};
use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::style::{Color, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::Paragraph;

use super::hex_view::BYTE_BODY;
use super::render::{MARK, SEARCH_HIT, dos_style, set_body_caret};
use super::symbol_info::SymbolInfo;
use super::{Dialog, EntryColumn, Ui, UiAction};
use crate::hiew_ini::CodeColors;

const SELECTED_BYTE: Style = Style::new().fg(Color::Blue).bg(Color::Gray);
const MODIFIED_BYTE: Style = BYTE_BODY.fg(Color::LightYellow);
const BRANCH: Style = BYTE_BODY.fg(Color::Yellow);

#[derive(Default)]
pub(super) struct CodeViewport {
    /// The first and the last row on the screen, for Home and End.
    pub ends: Option<(FileOffset, FileOffset)>,
    pub rows: usize,
    /// How far the cursor is inside its instruction.
    pub inside: u64,
    pub next_top: Option<FileOffset>,
    pub end: u64,
    pub selected_line: usize,
    pub opcode_column: OpcodeColumn,
}

/// Only instruction boundaries, never the bytes or the formatted listing.
/// Keep a bounded prefix as rows scroll off the top. Decoding x86 again from
/// an arbitrary earlier byte need not recover the same instruction starts.
#[derive(Default)]
pub(super) struct EditRows {
    source: Option<(u64, DecodeContext)>,
    starts: Vec<FileOffset>,
    first: usize,
    end: u64,
}

impl EditRows {
    fn update(&mut self, source: (u64, DecodeContext), rows: &[CodeRow], end: u64) {
        let keep = rows
            .first()
            .filter(|_| self.source == Some(source))
            .and_then(|row| {
                if row.offset.get() == self.end {
                    // Page Down starts immediately after the previous window.
                    Some(self.starts.len())
                } else {
                    self.starts.binary_search(&row.offset).ok()
                }
            })
            .unwrap_or(0);
        self.starts.truncate(keep);
        self.starts
            .drain(..keep.saturating_sub(MAX_NAVIGATION_HISTORY));
        self.first = self.starts.len();
        self.starts.extend(rows.iter().map(|row| row.offset));
        self.source = Some(source);
        self.end = end;
    }

    fn covers(&self, source: (u64, DecodeContext), top: u64, cursor: FileOffset) -> bool {
        self.source == Some(source)
            && self.starts.get(self.first) == Some(&FileOffset::new(top))
            && (top..self.end).contains(&cursor.get())
    }

    fn before_top(&self, source: (u64, DecodeContext), top: FileOffset) -> Option<FileOffset> {
        if self.first == 0 || !self.covers(source, top.get(), top) {
            return None;
        }
        Some(self.starts[self.first - 1])
    }
}

/// The pieces of a row in the colors of the user.
pub(super) fn colored(parts: Vec<TextPart>, colors: CodeColors) -> Vec<Span<'static>> {
    let comment = colors.comment.map(dos_style);
    let white = BYTE_BODY.fg(Color::White);
    let spans = parts.into_iter().map(|part| {
        let style = match part.kind {
            TextKind::Plain => Style::default(),
            TextKind::Return => BYTE_BODY.fg(Color::Cyan),
            TextKind::Register => BYTE_BODY.fg(Color::Reset),
            TextKind::Number => dos_style(colors.number),
            TextKind::Memory => dos_style(colors.memory),
            TextKind::Name => dos_style(colors.name),
            TextKind::Comment => comment.unwrap_or(white),
            TextKind::CommentSign => comment.map_or(white, |_| Style::default()),
            TextKind::Note => comment.unwrap_or_default(),
            TextKind::Key => BRANCH,
            TextKind::Unknown => MODIFIED_BYTE,
        };
        Span::styled(part.text, style)
    });
    spans.collect()
}

impl<S: ByteSource> Ui<S> {
    /// Ctrl+Left and Ctrl+Right step from the width on the screen and wrap
    /// between zero and all bytes, as in HIEW 8.63. A narrow screen wraps at
    /// the widest column that it has room for.
    pub(super) fn step_opcode_column(&mut self, wider: bool) {
        let column = &mut self.code_viewport.opcode_column;
        column.shown = match (column.shown, wider) {
            (0, false) => column.whole,
            (width, true) if width >= column.widest => 0,
            (width, true) => width + 1,
            (width, false) => width - 1,
        };
        self.code_opcode_bytes = Some(column.shown).filter(|&width| width != column.fixed);
    }

    /// Show the complete text of the current row, which a narrow screen cuts.
    pub(super) fn open_code_row(&mut self) {
        let cursor = self.editor.cursor();
        let rows = match self.decode_code_viewport(cursor) {
            Ok((rows, _)) => rows,
            Err(error) => {
                self.notice(error.to_string());
                return;
            }
        };
        let names = read_names(
            &mut self.editor,
            self.symbolic_operands,
            self.profile_layout.wide,
            &rows,
        );
        let settings = RowSettings {
            symbolic: self.symbolic_operands,
            readable_names: false,
            ordinals: &self.ne_ordinals,
        };
        let view = CodeRows::new(&self.editor, settings, names);
        let Some(row) = rows.iter().find(|row| row.contains(cursor)) else {
            return;
        };
        let window = SymbolInfo::new(" Row ", view.details(row));
        self.dialog = Some(Dialog::CodeRow(Box::new(window)));
    }

    pub(super) fn place_code_context(&mut self, preceding: usize) {
        self.mode_viewports.reference_cursor = None;
        if let Ok(Some(origin)) = self
            .editor
            .code_context_origin(preceding, self.visible_rows)
        {
            self.top = origin.get();
        } else if self.editor.has_fixed_rows() {
            self.top = self.editor.bundle_start(self.editor.cursor()).get();
        }
    }

    /// Show the last page of Code with the cursor on the last byte.
    pub(super) fn place_code_end(&mut self) {
        self.mode_viewports.reference_cursor = None;
        match self.editor.code_end_origin(self.visible_rows) {
            Ok(Some(origin)) => self.top = origin.get(),
            _ => self.place_code_context(self.visible_rows - 1),
        }
    }

    pub(super) fn move_code_row(&mut self, forward: bool) -> Result<(), hiewbie_core::Error> {
        let (key, rows) = if forward {
            (RowKey::Down, 1)
        } else {
            (RowKey::Up, -1)
        };
        let step = Command::MoveOnScreen {
            key,
            rows,
            width: None,
            inside: self.code_viewport.inside,
        };
        self.record_as(step, Command::MoveCode(rows))
    }

    /// Dispatch `command`, and record `step` in its place.
    fn record_as(&mut self, step: Command, command: Command) -> Result<(), hiewbie_core::Error> {
        let recording = self.editor.pause_recording();
        let moved = self.dispatch_checked(command);
        let steps = if moved.is_ok() { &[step][..] } else { &[] };
        self.editor.resume_recording(recording, steps);
        moved.map(drop)
    }

    /// Page Up shows the rows before the first one on the screen, with the
    /// cursor on the last of them, like HIEW 8.63.
    pub(super) fn page_code_up(&mut self) -> Result<(), hiewbie_core::Error> {
        let selected = self.code_viewport.selected_line.min(self.visible_rows - 1) as i32;
        self.page_code_up_from(selected, self.code_viewport.inside)
    }

    fn page_code_up_from(&mut self, selected: i32, inside: u64) -> Result<(), hiewbie_core::Error> {
        let old = self.editor.cursor();
        let old_top = FileOffset::new(self.top);
        let page = self.visible_rows;
        let Some(CodePage { top, cursor }) = self.editor.code_page_before(old_top, page)? else {
            // The first page is on the screen.
            return self.go_to_code_row(RowKey::PageUp, old_top, inside, -selected);
        };
        let rows = if !self.editor.is_recording() || (cursor < old_top && top.get() > 0) {
            // Only a recording needs the exact distance on a short first page.
            -selected - 1
        } else {
            // The blank edit cell follows the last row of the listing.
            let last = FileOffset::new(self.editor.document().len().saturating_sub(1));
            self.editor.code_row_distance(top, old.min(last), cursor)? - i32::from(old > last)
        };
        self.go_to_code_row(RowKey::PageUp, cursor, inside, rows)?;
        self.top = top.get();
        Ok(())
    }

    pub(super) fn page_code_down(&mut self) -> Result<(), hiewbie_core::Error> {
        let selected = self.code_viewport.selected_line.min(self.visible_rows - 1) as i32;
        let old = self.editor.cursor();
        self.dispatch_checked(Command::MoveOnScreen {
            key: RowKey::PageDown,
            rows: (if self.code_viewport.end < self.editor.document().len() {
                self.code_viewport.rows.min(self.visible_rows)
            } else {
                self.visible_rows
            }) as i32
                - selected,
            width: None,
            inside: self.code_viewport.inside,
        })?;
        if self.editor.cursor() != old && self.code_viewport.end < self.editor.document().len() {
            self.top = self.editor.cursor().get();
        }
        Ok(())
    }

    /// Select the first or the last row on the screen.
    pub(super) fn go_to_code_edge(&mut self, last: bool) -> Result<(), hiewbie_core::Error> {
        let Some((first_row, last_row)) = self.code_viewport.ends else {
            return Ok(());
        };
        let selected = self.code_viewport.selected_line as i32;
        let inside = self.code_viewport.inside;
        if last {
            let last_line = self.code_viewport.rows.saturating_sub(1) as i32;
            self.go_to_code_row(RowKey::LastRow, last_row, inside, last_line - selected)
        } else {
            self.go_to_code_row(RowKey::FirstRow, first_row, inside, -selected)
        }
    }

    fn edit_row_source(&self) -> (u64, DecodeContext) {
        (
            self.editor.document().generation(),
            self.editor.decode_context(),
        )
    }

    pub(super) fn move_code_edit_row(&mut self, key: RowKey) -> Result<(), hiewbie_core::Error> {
        let cursor = self.editor.cursor();
        let length = self.editor.document().len();
        if (key == RowKey::PageDown && cursor.get() == length)
            || (key == RowKey::PageUp && cursor.get() == 0)
        {
            self.record_row_key(key, 0, None);
            return Ok(());
        }
        let low = self.hex_digit_navigation() && self.hex_caret_on_low_digit();
        // Even a single digit can change the instruction at the page break.
        self.commit_pending_overwrite()?;
        self.pointed_low_nibble = low;
        if !self
            .edit_rows
            .covers(self.edit_row_source(), self.top, cursor)
        {
            self.decode_code_viewport(cursor)?;
        }
        let moved = self.select_code_edit_row(key, cursor, length);
        self.pointed_low_nibble = low;
        moved
    }

    fn select_code_edit_row(
        &mut self,
        key: RowKey,
        cursor: FileOffset,
        length: u64,
    ) -> Result<(), hiewbie_core::Error> {
        let rows = &self.edit_rows;
        let Some(index) = rows
            .starts
            .partition_point(|&start| start <= cursor)
            .checked_sub(1)
        else {
            if key == RowKey::PageUp {
                return self.page_code_up_from(0, 0);
            }
            return Ok(());
        };
        let start = rows.starts[index];
        // The edit can have moved the cursor inside its instruction.
        let eof = cursor.get() == length;
        let inside = if eof { 0 } else { cursor.get() - start.get() };
        if key == RowKey::PageUp {
            let selected = (index + usize::from(eof) - rows.first) as i32;
            if rows.first < self.visible_rows {
                return self.page_code_up_from(selected, inside);
            }
            let top = rows.starts[rows.first - self.visible_rows];
            let target = rows.starts[rows.first - 1];
            self.go_to_code_row(key, target, inside, -selected - 1)?;
            self.top = top.get();
            return Ok(());
        }
        if key == RowKey::PageDown {
            let next_page = rows.end < length;
            let last = rows.starts.len() - 1;
            let target = if next_page {
                FileOffset::new(rows.end)
            } else {
                rows.starts[last]
            };
            let distance = last + usize::from(next_page) - index;
            self.go_to_code_row(key, target, inside, distance as i32)?;
            if next_page {
                self.top = target.get();
            }
            return Ok(());
        }
        let forward = key == RowKey::Down;
        let target = if forward {
            rows.starts
                .get(index + 1)
                .copied()
                .or_else(|| (rows.end < length).then_some(FileOffset::new(rows.end)))
        } else if cursor.get() == length {
            Some(start)
        } else if index > 0 {
            Some(rows.starts[index - 1])
        } else {
            self.editor
                .code_page_before(start, 1)?
                .map(|page| page.cursor)
        };
        let Some(target) = target else {
            self.record_row_key(key, 0, None);
            return Ok(());
        };
        let next_top = (target.get() == rows.end)
            .then(|| rows.starts.get(rows.first + 1).copied().unwrap_or(target));
        self.go_to_code_row(key, target, inside, if forward { 1 } else { -1 })?;
        self.top = next_top.map_or(self.top.min(target.get()), |top| top.get());
        Ok(())
    }

    /// Select an instruction on the screen, and record the key with the way
    /// to it: back by `inside` bytes to the start of the current one, then by
    /// `rows`.
    pub(super) fn go_to_code_row(
        &mut self,
        key: RowKey,
        target: FileOffset,
        inside: u64,
        rows: i32,
    ) -> Result<(), hiewbie_core::Error> {
        // A half-typed byte belongs to the recording.
        self.commit_pending_overwrite()?;
        let mode = self.editor.listing_mode();
        let step = Command::MoveOnScreen {
            key,
            rows,
            width: None,
            inside,
        };
        let moved = self.record_as(step, Command::Goto(target));
        self.editor.keep_listing_mode(mode);
        moved
    }

    /// Record a key that has nowhere to go on this screen. At another place
    /// it can move the cursor.
    pub(super) fn record_row_key(&mut self, key: RowKey, rows: i32, width: Option<NonZeroU16>) {
        let recording = self.editor.pause_recording();
        let step = Command::MoveOnScreen {
            key,
            rows,
            width,
            inside: 0,
        };
        self.editor.resume_recording(recording, &[step]);
    }

    /// Move the cursor to a byte that is on the screen. The rows stay, so the
    /// instruction set that a symbol or a branch chose for them stays too.
    pub(super) fn goto_on_screen(&mut self, target: FileOffset) -> UiAction {
        let mode = self.editor.listing_mode();
        let action = self.dispatch(Command::Goto(target));
        self.editor.keep_listing_mode(mode);
        action
    }

    pub(super) fn render_code(&mut self, frame: &mut Frame<'_>, body: Rect) {
        self.mouse_map.begin(body);
        let length = self.editor.document().len();
        let eof = self.editor.is_editing() && self.editor.cursor().get() == length;
        if self.reopen_required || (length == 0 && !eof) {
            let text = if self.reopen_required {
                "<file was replaced; exit and reopen before analysis>".into()
            } else {
                let (address, mapped) = self.editor.presentation_address(self.editor.cursor());
                let marker = if mapped { '.' } else { ' ' };
                format!(
                    "{}:",
                    display_address(address, marker, wide_display_address(address))
                )
            };
            frame.render_widget(
                Paragraph::new(text).style(BYTE_BODY),
                Rect::new(body.x + 1, body.y, body.width - 1, 1),
            );
            self.draw_position(frame, body, 0, length);
            return;
        }
        let cursor = self.editor.cursor();
        let (mut rows, mut end) = match self.decode_code_viewport(cursor) {
            Ok(result) => result,
            Err(error) => {
                // Home and End have no instruction to select here.
                self.code_viewport.ends = None;
                self.edit_rows.source = None;
                self.notice_view_error(format!("Code unavailable; raw bytes: {error}"));
                if cursor.get() - self.top >= self.visible_rows as u64 {
                    self.top = cursor.get();
                }
                self.render_bytes(frame, frame.area());
                return;
            }
        };
        if self.message.starts_with("Code unavailable; raw bytes:") {
            self.hint("Code analysis available");
        }
        if let Err(error) = self.load_ne_ordinals() {
            self.notice_view_error(error);
        }
        let names = read_names(
            &mut self.editor,
            self.symbolic_operands,
            self.profile_layout.wide,
            &rows,
        );
        let settings = RowSettings {
            symbolic: self.symbolic_operands,
            readable_names: self.profile_layout.wide,
            ordinals: &self.ne_ordinals,
        };
        let screen = usize::from(body.width);
        let height = usize::from(body.height).saturating_sub(usize::from(eof));
        let view = CodeRows::new(&self.editor, settings, names);
        let columns = view.columns(screen, self.code_opcode_bytes);
        let layout_labels = self.profile_layout.wide && height > 1 && screen > columns.opcode + 1;
        if layout_labels {
            let selected = if eof {
                rows.len().checked_sub(1)
            } else {
                rows.iter().position(|row| row.contains(cursor))
            };
            let window = label_window(
                rows.iter()
                    .map(|row| long_row_name(&view, row, columns.opcode).is_some()),
                selected,
                height,
            );
            let names = view.into_names();
            if window.len() < rows.len()
                && let Some(start) = rows.get(window.start).map(|row| row.offset)
                && let Ok(fitted) = self.editor.code_viewport(start, window.len())
            {
                self.top = start.get();
                rows = fitted;
                end = code_window_end(&rows);
                if self.editor.is_editing() {
                    self.edit_rows.update(self.edit_row_source(), &rows, end);
                }
            }
            return self.draw_code_rows(frame, body, &rows, end, eof, names);
        }
        self.draw_code_rows(frame, body, &rows, end, eof, view.into_names());
    }

    fn draw_code_rows(
        &mut self,
        frame: &mut Frame<'_>,
        body: Rect,
        rows: &[CodeRow],
        end: u64,
        eof: bool,
        names: hiewbie_core::CodeNames,
    ) {
        let cursor = self.editor.cursor();
        let length = self.editor.document().len();
        let settings = RowSettings {
            symbolic: self.symbolic_operands,
            readable_names: self.profile_layout.wide,
            ordinals: &self.ne_ordinals,
        };
        let view = CodeRows::new(&self.editor, settings, names);
        let (editing, base) = (view.editing, view.base);
        let screen = usize::from(body.width);
        let height = usize::from(body.height).saturating_sub(usize::from(eof));
        let columns = view.columns(screen, self.code_opcode_bytes);
        let show_label_rows = self.profile_layout.wide && height > 1 && screen > columns.opcode + 1;
        let block = self
            .editor
            .block_selection()
            .map(|selection| selection.range);
        let search_match = self.view_search_match();
        let mut lines = Vec::with_capacity(rows.len());
        let mut caret = None;
        for (instruction_index, row) in rows.iter().enumerate() {
            let columns = view.row_columns(row, columns);
            self.mouse_map.add_instruction(row.offset);
            let mut instruction = view.instruction(row, columns.layout);
            // Keep operand labels, immediate comments and navigation ahead of
            // the optional note about the processor.
            append_cpu_note(row, &mut instruction, columns.layout.text_width);
            let width = instruction.iter().map(TextPart::width).sum::<usize>();
            let offset = row.offset.get();
            let remaining = rows.len() - instruction_index;
            let label = if show_label_rows && lines.len().saturating_add(remaining) < height {
                long_row_name(&view, row, columns.opcode)
            } else {
                None
            };
            let start = if let Some(label) = label {
                let start = view.start_at_address(row, &columns, cursor);
                let prefix_width = start.parts.iter().map(TextPart::width).sum::<usize>();
                let mut spans = colored(start.parts.clone(), self.code_colors);
                let shown = shorten_name(&label, screen - columns.opcode - 1);
                spans.push(Span::raw(
                    " ".repeat(columns.opcode.saturating_sub(prefix_width)),
                ));
                spans.push(Span::styled(
                    format!("{shown}:"),
                    dos_style(self.code_colors.name),
                ));
                let label_line = Line::from(spans);
                self.mouse_map
                    .add(lines.len(), 1..label_line.width(), row.offset, None);
                lines.push(label_line);
                start
            } else {
                view.start(row, &columns, cursor)
            };
            let row_index = lines.len();
            let (window, covers_bytes) = (start.bytes, start.covers_bytes);
            let mut spans = colored(start.parts, self.code_colors);
            if self.profile_layout.wide
                && body.width > 100
                && row.contains(cursor)
                && let [address] = spans.as_mut_slice()
            {
                address.style = super::hex_view::CURRENT_OFFSET;
            }
            if window.cut_start {
                spans.push(Span::raw(" …"));
            }
            let first_byte = columns.opcode + 2 * usize::from(window.cut_start);
            let relocated = self
                .editor
                .relocation_marks(hiewbie_core::formats::FileRange {
                    offset: row.offset,
                    len: row.instruction.length as u64,
                });
            let shown_bytes = &row.instruction.bytes()[window.start..window.end];
            for (column_index, byte) in shown_bytes.iter().copied().enumerate() {
                let byte_index = window.start + column_index;
                let position = FileOffset::new(offset + byte_index as u64);
                let current = cursor == position;
                let pending = self.pending_nibble.filter(|_| current);
                let shown = pending.map_or(byte, |digit| (digit << 4) | (byte & 15));
                let style =
                    if !editing && search_match.is_some_and(|range| range.contains(position)) {
                        SEARCH_HIT
                    } else if current && !editing {
                        SELECTED_BYTE
                    } else if block.is_some_and(|range| range.contains(position)) {
                        MARK
                    } else if editing
                        && (shown != byte || self.editor.document().is_byte_modified(position))
                    {
                        MODIFIED_BYTE
                    } else {
                        BYTE_BODY
                    };
                let style = if style == BYTE_BODY {
                    super::annotations::byte_mark_style(&self.editor, style, position)
                } else {
                    style
                };
                let style =
                    super::hex_view::relocation_style(style, relocated[byte_index], self.theme);
                spans.push(Span::styled(format!("{shown:02X}"), style));
                let column = first_byte + 2 * column_index;
                self.mouse_map.add(
                    row_index,
                    column..column + 2,
                    position,
                    Some(EntryColumn::Hex),
                );
                if current && self.editing_caret_visible() {
                    let nibble = usize::from(
                        self.entry_column == EntryColumn::Hex && self.hex_caret_on_low_digit(),
                    );
                    caret = Some((column + nibble, row_index));
                }
            }
            if covers_bytes {
                self.mouse_map.add(
                    row_index,
                    columns.opcode..columns.mnemonic,
                    row.offset,
                    None,
                );
            } else {
                if window.cut_end {
                    spans.push(Span::raw("… "));
                }
                spans.push(Span::raw(
                    " ".repeat(2 * (columns.opcode_bytes - window.cells())),
                ));
            }
            let incoming = incoming_label(rows, row).filter(|_| !editing);
            spans.push(incoming.map_or_else(
                || Span::raw(" "),
                |label| Span::styled(label.to_string(), BRANCH),
            ));
            let end = columns.mnemonic + width;
            self.mouse_map
                .add(row_index, columns.mnemonic..end, row.offset, None);
            spans.extend(super::highlight::mark(
                colored(instruction, self.code_colors),
                &self.code_highlight,
            ));
            lines.push(Line::from(spans));
        }
        if eof {
            let address = display_address(base.apply(length), ' ', columns.wide_row);
            lines.push(Line::from(format!(" {address}: ")));
            if self.editing_caret_visible() {
                caret = Some((
                    columns.opcode + usize::from(self.hex_caret_on_low_digit()),
                    lines.len() - 1,
                ));
            }
        }
        if let Some((x, y)) = caret {
            set_body_caret(frame, body, x, y);
        }
        self.code_viewport = CodeViewport {
            ends: rows
                .first()
                .zip(rows.last())
                .map(|(first, last)| (first.offset, last.offset)),
            rows: rows.len(),
            inside: rows
                .iter()
                .find(|row| row.contains(cursor))
                .map_or(0, |row| cursor.get() - row.offset.get()),
            next_top: rows.get(1).map(|row| row.offset),
            end,
            opcode_column: columns.width,
            selected_line: rows
                .iter()
                .position(|row| row.contains(cursor))
                .unwrap_or(if eof { rows.len() } else { 0 }),
        };
        let space = self
            .inspector_visible()
            .then(|| {
                hiewbie_core::InspectorSpace::code(
                    body.width.into(),
                    body.height.into(),
                    lines.iter().map(Line::width).max().unwrap_or_default(),
                )
            })
            .flatten();
        frame.render_widget(Paragraph::new(lines).style(BYTE_BODY), body);
        if let Some(space) = space {
            let row = rows.iter().find(|r| r.contains(cursor));
            let panel = self.editor.inspect_code_with_descriptions(
                space,
                row,
                self.pending_nibble.is_some(),
                self.profile_layout.instruction_descriptions,
            );
            super::render::render_inspector(frame, body, panel);
        }
        // Like Hex and Text, Decode fills the bar from the top through the
        // last byte of a 16-byte window after the displayed rows.
        self.draw_position(frame, body, end.saturating_add(15), length);
    }

    fn decode_code_viewport(
        &mut self,
        cursor: FileOffset,
    ) -> Result<(Vec<CodeRow>, u64), hiewbie_core::Error> {
        self.editor.set_immediate_keys(self.symbolic_operands);
        if cursor.get() < self.top {
            // Left enters the last byte of the preceding instruction. Keep
            // that instruction whole even if it is more than one byte long.
            let old = FileOffset::new(self.top);
            self.top = cursor.get();
            if self.editor.is_editing() && cursor.get() + 1 == old.get() {
                if let Some(previous) = self.edit_rows.before_top(self.edit_row_source(), old) {
                    self.top = previous.get();
                } else if let Some(page) = self.editor.code_page_before(old, 1)? {
                    self.top = page.cursor.get();
                }
            }
        }
        // Code can open at any byte of Hex, and only a bundle can be decoded.
        let top = FileOffset::new(self.top);
        self.top = self.editor.bundle_row_start(top).get();
        let mut rows = self
            .editor
            .code_viewport(FileOffset::new(self.top), self.visible_rows)?;
        let mut end = code_window_end(&rows);
        let eof = self.editor.is_editing() && cursor.get() == self.editor.document().len();
        if eof && end == cursor.get() {
            if rows.len() == self.visible_rows && !rows.is_empty() {
                rows.remove(0);
                self.top = rows.first().map_or(end, |row| row.offset.get());
            }
        } else if self.top != cursor.get() && cursor.get() >= end {
            // Advancing a digit or completing an overwrite can also cross
            // the bottom edge. Keep the other rows in place for one step.
            let top = if self.editor.is_editing() && cursor.get() == end && rows.len() > 1 {
                rows[1].offset
            } else {
                self.editor.bundle_start(cursor)
            };
            self.top = top.get();
            rows = self.editor.code_viewport(top, self.visible_rows)?;
            end = code_window_end(&rows);
        }
        if self.editor.is_editing() {
            self.edit_rows.update(self.edit_row_source(), &rows, end);
        } else {
            self.edit_rows.source = None;
        }
        Ok((rows, end))
    }
}

fn long_row_name<S: ByteSource>(
    view: &CodeRows<'_, S>,
    row: &CodeRow,
    opcode: usize,
) -> Option<String> {
    let name = view.name(row);
    if let Some(section) = view.section_label(row) {
        return Some(match name {
            Some(name) => format!("{section}  {name}"),
            None => section,
        });
    }
    name.filter(|name| Line::raw(name.as_str()).width() >= opcode - 2)
}

/// Fit names and instructions together, always keeping the current instruction.
fn label_window(
    labels: impl Iterator<Item = bool>,
    selected: Option<usize>,
    height: usize,
) -> Range<usize> {
    let costs: Vec<_> = labels.map(|label| 1 + usize::from(label)).collect();
    let mut first = 0;
    if let Some(selected) = selected {
        let mut used: usize = costs[..=selected].iter().sum();
        while used > height {
            used -= costs[first];
            first += 1;
        }
    }
    let mut end = first;
    let mut remaining = height;
    while let Some(&cost) = costs.get(end).filter(|&&cost| cost <= remaining) {
        remaining -= cost;
        end += 1;
    }
    first..end
}

fn code_window_end(rows: &[CodeRow]) -> u64 {
    rows.last()
        .map_or(0, |row| row.offset.get() + row.instruction.length as u64)
}
