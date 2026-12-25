use hiewbie_core::listing::{
    CodeRows, OpcodeColumn, RowSettings, TextKind, TextPart, append_cpu_note, display_address,
    incoming_label, read_names, wide_display_address,
};
use hiewbie_core::{ByteSource, CodeRow, Command, FileOffset};
use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::style::{Color, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::Paragraph;

use super::hex_view::BYTE_BODY;
use super::render::{MARK, SEARCH_HIT, dos_style, set_body_caret};
use super::{EntryColumn, Ui, UiAction};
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
    /// between zero and all bytes, as in HIEW 8.63.
    pub(super) fn step_opcode_column(&mut self, wider: bool) {
        let column = &mut self.code_viewport.opcode_column;
        column.shown = match (column.shown, wider) {
            (0, false) => column.whole,
            (width, true) if width >= column.whole => 0,
            (width, true) => width + 1,
            (width, false) => width - 1,
        };
        self.code_opcode_bytes = Some(column.shown).filter(|&width| width != column.fixed);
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

    pub(super) fn move_code_edit_row(&mut self, forward: bool) -> UiAction {
        let cursor = self.editor.cursor();
        let low = self.hex_caret_on_low_digit();
        if let Err(error) = self.commit_pending_overwrite() {
            self.notice(error.to_string());
            return UiAction::Continue;
        }
        self.pointed_low_nibble = low;
        let (rows, _) = match self.decode_code_viewport(cursor) {
            Ok(window) => window,
            Err(error) => {
                self.notice(error.to_string());
                return UiAction::Continue;
            }
        };
        let Some(index) = rows.iter().position(|row| row.contains(cursor)) else {
            return UiAction::Continue;
        };
        let target = if forward {
            let row = &rows[index];
            let next = row.offset.get() + row.instruction.length as u64;
            (next < self.editor.document().len()).then_some(FileOffset::new(next))
        } else {
            index.checked_sub(1).map(|previous| rows[previous].offset)
        };
        if let Some(target) = target {
            // The edit can have moved the cursor inside its instruction.
            let inside = cursor.get() - rows[index].offset.get();
            self.go_to_code_row(target, inside, if forward { 1 } else { -1 });
            self.pointed_low_nibble = low;
        }
        UiAction::Continue
    }

    /// Select an instruction on the screen, and record the way to it: back by
    /// `inside` bytes to the start of the current one, then by `rows`.
    pub(super) fn go_to_code_row(
        &mut self,
        target: FileOffset,
        inside: u64,
        rows: i32,
    ) -> UiAction {
        // A half-typed byte belongs to the recording.
        if let Err(error) = self.commit_pending_overwrite() {
            self.notice(error.to_string());
            return UiAction::Continue;
        }
        let recording = self.editor.pause_recording();
        let action = self.goto_on_screen(target);
        let steps = [Command::Move(-(inside as i64)), Command::MoveCode(rows)];
        let first = usize::from(inside == 0);
        let last = steps.len() - usize::from(rows == 0);
        self.editor
            .resume_recording(recording, steps.get(first..last).unwrap_or_default());
        action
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
        if cursor.get() < self.top {
            self.top = cursor.get();
        }
        let (rows, end) = match self.decode_code_viewport(cursor) {
            Ok(result) => result,
            Err(error) => {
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
        let names = read_names(&mut self.editor, self.symbolic_operands, &rows);
        let settings = RowSettings {
            symbolic: self.symbolic_operands,
            ordinals: &self.ne_ordinals,
        };
        let view = CodeRows::new(&self.editor, settings, names);
        let (editing, base) = (view.editing, view.base);
        let screen = usize::from(body.width);
        let columns = view.columns(&rows, screen, self.code_opcode_bytes);
        let block = self
            .editor
            .block_selection()
            .map(|selection| selection.range);
        let search_match = self.view_search_match();
        let mut lines = Vec::with_capacity(rows.len());
        let mut caret = None;
        for (row_index, row) in rows.iter().enumerate() {
            self.mouse_map.add_instruction(row.offset);
            let mut instruction = view.instruction(row, columns.layout);
            // Keep operand labels, immediate comments and navigation ahead of
            // the optional note about the processor.
            append_cpu_note(row, &mut instruction, columns.layout.text_width);
            let width = instruction.iter().map(TextPart::width).sum::<usize>();
            let offset = row.offset.get();
            let start = view.start(row, &columns, cursor);
            let (window, covers_bytes) = (start.bytes, start.covers_bytes);
            let mut spans = colored(start.parts, self.code_colors);
            if window.cut_start {
                spans.push(Span::raw(" …"));
            }
            let first_byte = columns.opcode + 2 * usize::from(window.cut_start);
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
            let incoming = incoming_label(&rows, row).filter(|_| !editing);
            spans.push(incoming.map_or_else(
                || Span::raw(" "),
                |label| Span::styled(label.to_string(), BRANCH),
            ));
            let end = columns.mnemonic + width;
            self.mouse_map
                .add(row_index, columns.mnemonic..end, row.offset, None);
            spans.extend(colored(instruction, self.code_colors));
            lines.push(Line::from(spans));
        }
        if eof {
            let address = display_address(base.apply(length), ' ', columns.wide_row);
            lines.push(Line::from(format!(" {address}: ")));
            if self.editing_caret_visible() {
                caret = Some((
                    columns.opcode + usize::from(self.hex_caret_on_low_digit()),
                    rows.len(),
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
        frame.render_widget(Paragraph::new(lines).style(BYTE_BODY), body);
        // Like Hex and Text, Decode fills the bar from the top through the
        // last byte of a 16-byte window after the displayed rows.
        self.draw_position(frame, body, end.saturating_add(15), length);
    }

    fn decode_code_viewport(
        &mut self,
        cursor: FileOffset,
    ) -> Result<(Vec<CodeRow>, u64), hiewbie_core::Error> {
        self.editor.set_immediate_keys(self.symbolic_operands);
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
            // The whole bundle of the instruction is on the screen.
            let top = self.editor.bundle_start(cursor);
            self.top = top.get();
            rows = self.editor.code_viewport(top, self.visible_rows)?;
            end = code_window_end(&rows);
        }
        Ok((rows, end))
    }
}

fn code_window_end(rows: &[CodeRow]) -> u64 {
    rows.last()
        .map_or(0, |row| row.offset.get() + row.instruction.length as u64)
}
