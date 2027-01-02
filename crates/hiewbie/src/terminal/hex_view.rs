use std::num::NonZeroU16;

use hiewbie_core::formats::{BinaryFormat, FileRange};
use hiewbie_core::instructions::DecodeMode;
use hiewbie_core::listing::{display_address, shorten_name, wide_display_address};
use hiewbie_core::{
    BookmarkMark, ByteSource, Command, Editor, Error, FileOffset, MAX_READ_BYTES, RowKey,
    ViewControl, ViewMode, hex_row_bytes, hex_row_fits,
};
use ratatui::Frame;
use ratatui::crossterm::event::KeyCode;
use ratatui::layout::Rect;
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::Paragraph;

use super::mouse::PercentBarAction;
use super::text_encoding::{HexTable, utf8_hex_glyphs};
use super::{Dialog, EntryColumn, FileAccess, Ui, UiAction, render};
use crate::settings::{HexLineWidth, Layout, PositionBar};

pub(super) const BYTE_BODY: Style = Style::new().fg(Color::LightCyan).bg(Color::Blue);
pub(super) const CURRENT_OFFSET: Style = BYTE_BODY.fg(Color::White).add_modifier(Modifier::BOLD);
const TITLE_OFFSET: Style = render::PANEL.fg(Color::Blue).add_modifier(Modifier::BOLD);
const SELECTED: Style = Style::new().fg(Color::Blue).bg(Color::Gray);
const CHANGED: Style = BYTE_BODY.fg(Color::LightYellow);
const SCROLLBAR: Style = Style::new().fg(Color::Green).bg(Color::Black);

pub(super) fn centered_hex_origin(offset: FileOffset, stride: u64, rows: u64) -> u64 {
    let half_page = rows * stride / 2;
    offset.get().saturating_sub(half_page) / stride * stride
}

/// How many bytes a Hex row takes.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub(super) struct HexRows {
    /// Adaptive rows may take 32 bytes instead of 16.
    pub(super) wide: bool,
    /// Rows keep `line` bytes while the pane has room for them.
    pub(super) fixed: bool,
    pub(super) line: HexLineWidth,
}

impl HexRows {
    pub(super) fn from_layout(layout: Layout) -> Self {
        Self {
            wide: layout.wide,
            fixed: layout.hex_line_width.is_some(),
            line: layout.hex_line_width.unwrap_or_default(),
        }
    }
}

/// Rows that `/` moved: the first cell of the former rows and of the present
/// ones, both modulo the row width.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) struct HexAlignment {
    stride: u64,
    from: u64,
    to: u64,
}

pub(super) struct HexLayout {
    address_width: usize,
    pub(super) bytes_per_row: usize,
    words: bool,
}

impl HexLayout {
    pub(super) fn new(width: u16, len: u64, pe64: bool, rows: HexRows) -> Self {
        // PE32+ and large raw files keep the full value in the title. Expand
        // the row address when the complete line and two trailing cells fit.
        let address_width = if width >= 89 && (pe64 || len.saturating_sub(1) > u64::from(u32::MAX))
        {
            17
        } else {
            8
        };
        let (columns, line) = (usize::from(width), rows.line.bytes());
        let bytes_per_row = if rows.fixed && hex_row_fits(columns, address_width, line) {
            line
        } else {
            hex_row_bytes(columns, address_width, rows.wide, |_, _| true)
        };
        Self {
            address_width,
            bytes_per_row,
            words: false,
        }
    }

    /// The first cell after the row address and its colon and space.
    pub(super) fn notes_column(&self) -> usize {
        self.address_width + 4
    }

    fn hex_column(&self, index: usize) -> usize {
        let digits = if self.words {
            // File words are little endian, so the high byte is printed first.
            (index / 2) * 5 + (1 - index % 2) * 2
        } else {
            index * 3
        };
        self.address_width + 5 + digits
    }

    fn character_column(&self, index: usize) -> usize {
        let (digits, cell) = if self.words {
            (self.bytes_per_row / 2 * 5, index / 2)
        } else {
            (self.bytes_per_row * 3, index)
        };
        self.address_width + 6 + digits + cell
    }
}

impl<S: ByteSource> Ui<S> {
    pub(super) fn hex_digit_navigation(&self) -> bool {
        self.editor.is_editing()
            && !self.editor.is_inserting()
            && self.entry_column == EntryColumn::Hex
    }

    pub(super) fn move_hex_digit(&mut self, forward: bool) -> UiAction {
        let cursor = self.editor.cursor().get();
        let length = self.editor.document().len();
        if cursor == length {
            if !forward && self.pointed_low_nibble {
                self.pointed_low_nibble = false;
            } else if !forward && length != 0 {
                self.dispatch(Command::Move(-1));
                self.pointed_low_nibble = true;
            }
            return UiAction::Continue;
        }

        let low = self.hex_caret_on_low_digit();
        if low != forward {
            if let Err(error) = self.commit_pending_overwrite() {
                self.notice(error.to_string());
                return UiAction::Continue;
            }
            self.pointed_low_nibble = forward;
            return UiAction::Continue;
        }

        if forward || cursor != 0 {
            self.move_hex_byte(forward);
            self.pointed_low_nibble = !forward;
        }
        UiAction::Continue
    }

    pub(super) fn move_hex_byte(&mut self, forward: bool) -> UiAction {
        if self.editor.mode() != hiewbie_core::ViewMode::Text
            && forward
            && self.editor.cursor().get().saturating_add(1) >= self.editor.document().len()
        {
            self.dispatch(Command::GotoHexEof)
        } else {
            self.dispatch(Command::Move(if forward { 1 } else { -1 }))
        }
    }

    /// The width of a row of bytes in the form that a command takes.
    pub(super) fn row_width(&self) -> NonZeroU16 {
        let width = u16::try_from(self.bytes_per_row).unwrap_or(u16::MAX);
        NonZeroU16::new(width).unwrap_or(NonZeroU16::MIN)
    }

    /// Where the rows on the screen start inside the normal row grid.
    pub(super) fn row_phase(&self) -> u8 {
        (self.top % u64::from(self.row_width().get())) as u8
    }

    pub(super) fn move_hex_row(&mut self, forward: bool) -> Result<(), Error> {
        let origin = self.editor.cursor().get();
        let cursor = origin;
        let stride = self.bytes_per_row as u64;
        let length = self.editor.document().len();
        // A character can be selected from either digit pair. A partial
        // target word has only a low byte, even if we started on a high one.
        let cursor = if self.hex_eof_after_partial_word() {
            cursor.saturating_add(1)
        } else if let Some(odd) = self.hex_character_alignment() {
            cursor.saturating_sub(u64::from(cursor % 2 != u64::from(odd)))
        } else {
            cursor
        };
        let target = if forward {
            cursor.checked_add(stride).filter(|&target| {
                target < length || (self.editor.is_inserting() && target == length)
            })
        } else {
            cursor.checked_sub(stride)
        };
        let row = Command::MoveRows {
            rows: if forward { 1 } else { -1 },
            width: self.row_width(),
        };
        let Some(target) = target else {
            // There is no row to go to here, but a playback can start at
            // another place.
            let recording = self.editor.pause_recording();
            self.editor.resume_recording(recording, &[row]);
            return Ok(());
        };
        let low = self.hex_digit_navigation() && self.hex_caret_on_low_digit();
        // Another row can have the character on the other side of the pair, so
        // only a movement by whole rows is recorded as rows.
        self.dispatch_checked(if cursor == origin {
            row
        } else {
            Command::Move(target.wrapping_sub(origin) as i64)
        })?;
        self.pointed_low_nibble = low;
        Ok(())
    }

    pub(super) fn hex_row_edge(&mut self, end: bool) -> Result<(), Error> {
        let stride = self.bytes_per_row as u64;
        let editing = self.editor.is_editing();
        if !editing && !end && !self.top.is_multiple_of(stride) {
            // Home on a byte-shifted screen restores the normal row grid.
            self.top -= self.top % stride;
            self.hex_unaligned = false;
            return Ok(());
        }
        let width = self.row_width();
        let phase = if editing { self.row_phase() } else { 0 };
        self.dispatch_checked(if end {
            // In edit mode End can select the blank EOF cell on a short row.
            // A missing high byte on a partial word is only padding (H25-03).
            let padding = self.hex_word_rows(self.bytes_per_row)
                && self.editor.document().len() % 2 != u64::from(phase % 2);
            Command::GotoRowEnd {
                width,
                phase,
                eof: editing && !padding,
            }
        } else {
            Command::GotoRowStart { width, phase }
        })
        .map(drop)
    }

    pub(super) fn page_hex(&mut self, forward: bool) -> Result<(), Error> {
        let length = self.editor.document().len();
        if length == 0 {
            return Ok(());
        }
        // HIEW's one-byte last page traps Page Up in view only (HEX-01).
        let editing = self.editor.is_editing();
        if !editing && !forward && length.saturating_sub(self.top) == 1 {
            self.record_row_key(RowKey::PageUp, 0, Some(self.row_width()));
            return Ok(());
        }

        let stride = self.bytes_per_row as u64;
        let span = self.visible_rows as u64 * stride;
        let cursor = self.editor.cursor().get();
        let column = cursor.saturating_sub(self.top) % stride;
        let key = if forward {
            RowKey::PageDown
        } else {
            RowKey::PageUp
        };
        if forward && cursor == length {
            // Page Down at the blank EOF cell must not move backward.
            self.record_row_key(key, 0, Some(self.row_width()));
            return Ok(());
        }
        let (top, target) = if forward {
            let next_top = self.top.saturating_add(span);
            let first = next_top.saturating_add(column);
            if first < length {
                (next_top, first)
            } else {
                // Stay on the old page. The final partial row may not contain
                // the active column, so find the last row that does.
                let first = self.top.saturating_add(column);
                let last = next_top.min(length) - 1;
                let rows = last.saturating_sub(first) / stride;
                (self.top, first + rows * stride)
            }
        } else if self.top < span {
            let first_top = self.top % stride;
            (first_top, first_top + column)
        } else {
            let top = self.top - span;
            (top, cursor.min(self.top - stride + column))
        };
        if editing && target == cursor {
            self.record_row_key(key, 0, Some(self.row_width()));
            self.top = top;
            return Ok(());
        }
        let low = self.hex_digit_navigation() && self.hex_caret_on_low_digit();
        // The two bytes are in the same column.
        let rows = (target.abs_diff(cursor) / stride) as i32;
        self.dispatch_checked(Command::MoveOnScreen {
            key,
            rows: if target < cursor { -rows } else { rows },
            width: Some(self.row_width()),
            inside: 0,
        })?;
        self.top = top;
        self.pointed_low_nibble = low;
        Ok(())
    }

    pub(super) fn shift_hex_view(&mut self, key: KeyCode) -> UiAction {
        if self.editor.is_editing() || self.editor.document().is_empty() {
            return UiAction::Continue;
        }
        let stride = self.bytes_per_row as u64;
        let span = self.visible_rows as u64 * stride;
        let length = self.editor.document().len();
        let top = self.top;
        let shifted = match key {
            KeyCode::Left if top == 0 => return self.dispatch(Command::Move(-1)),
            KeyCode::Left => top - 1,
            KeyCode::Right => top.saturating_add(1).min(length - 1),
            KeyCode::PageUp if top >= stride => top - stride,
            KeyCode::PageDown if top.saturating_add(span) < length => top + stride,
            _ => top,
        };
        if shifted == top {
            return UiAction::Continue;
        }
        self.hex_unaligned = true;
        self.top = shifted;
        let cursor = self.editor.cursor().get();
        let last = shifted.saturating_add(span).min(length) - 1;
        if cursor < shifted {
            let target = cursor.saturating_add(shifted.saturating_sub(top)).min(last);
            self.dispatch(Command::Move((target - cursor) as i64))
        } else if cursor > last {
            let target = cursor
                .saturating_sub(top.saturating_sub(shifted))
                .max(shifted);
            self.dispatch(Command::Move(-(cursor.saturating_sub(target) as i64)))
        } else {
            UiAction::Continue
        }
    }

    /// Start a row at the current byte. On the first byte of a row moved this
    /// way, return to the former rows. The byte keeps its screen row, and in
    /// a Unicode table the row starts at the word that holds it.
    pub(super) fn align_hex_row(&mut self) {
        let stride = self.bytes_per_row as u64;
        let cursor = self.editor.cursor().get();
        let start = match self.text.encoding.hex_table() {
            HexTable::Unicode { odd, .. } if stride.is_multiple_of(2) => {
                cursor.saturating_sub(u64::from(cursor % 2 != u64::from(odd)))
            }
            _ => cursor,
        };
        let phase = self.top % stride;
        let moved = self
            .hex_alignment
            .take()
            .filter(|moved| self.hex_unaligned && (moved.stride, moved.to) == (stride, phase));
        let column = start.saturating_sub(self.top) % stride;
        if column != 0 {
            self.top += column;
            self.hex_unaligned = true;
            self.hex_alignment = Some(HexAlignment {
                stride,
                from: moved.map_or(phase, |moved| moved.from),
                to: self.top % stride,
            });
        } else if let Some(moved) = moved {
            let back = (phase + stride - moved.from) % stride;
            self.top = self.top.saturating_sub(back);
            self.hex_unaligned = !self.top.is_multiple_of(stride);
        }
    }

    /// Switch between the adaptive and the fixed row width of this session.
    pub(super) fn toggle_hex_row_width(&mut self) {
        self.hex_rows.fixed = !self.hex_rows.fixed;
        let line = self.hex_rows.line.bytes();
        if self.hex_rows.fixed && self.hex_layout(self.viewport_area.width).bytes_per_row != line {
            self.notice(format!("The window is too narrow for rows of {line} bytes"));
        }
    }

    /// Whether Shift+Up and Shift+Down move the block mark here instead of the
    /// cursor (HIEW 8.79).
    pub(super) fn shifts_hex_block(&self) -> bool {
        self.later_keys
            && self
                .editor
                .view_control_unavailable(ViewControl::ShiftBlockBack)
                .is_none()
    }

    pub(super) fn center_hex_position(&mut self, offset: FileOffset) {
        self.top = centered_hex_origin(offset, self.bytes_per_row as u64, self.visible_rows as u64);
        self.hex_unaligned = false;
    }

    pub(super) fn hex_percentbar_position(&self, action: PercentBarAction) -> (FileOffset, u64) {
        use PercentBarAction::*;
        let stride = self.bytes_per_row as u64;
        let visible = self.visible_rows as u64;
        let page = visible * stride;
        let last = self.editor.document().len().saturating_sub(1);
        let last_row = last / stride * stride;
        let last_page = last_row.saturating_sub(visible.saturating_sub(1) * stride);
        match action {
            Start => (FileOffset::new(0), 0),
            End => (FileOffset::new(last), last_page),
            Byte(offset) => (offset, centered_hex_origin(offset, stride, visible)),
            PreviousPage | NextPage => {
                let origin = if matches!(action, NextPage) {
                    self.top.saturating_add(page)
                } else {
                    self.top.saturating_sub(page)
                }
                .min(last_row);
                let column = self.editor.cursor().get().saturating_sub(self.top) % stride;
                let offset = origin.saturating_add(column).min(last);
                (FileOffset::new(offset), origin.min(last_page))
            }
        }
    }

    fn hex_format(&self) -> Option<BinaryFormat> {
        if self.editor.is_editing() {
            self.edit_format
        } else {
            self.editor.executable().map(|image| image.format)
        }
    }

    /// The format name of the extension whose address map applies.
    fn map_label(&self) -> &str {
        self.editor
            .address_map()
            .and_then(|(space, _)| space.label.as_deref())
            .unwrap_or_default()
    }

    /// The full address of a byte as the title of the current view shows it.
    pub(super) fn title_address(&self, offset: FileOffset) -> String {
        let format = self.hex_format();
        let base = self.editor.display_base();
        let (address, mapped) = match self.editor.mode() {
            ViewMode::Hex => self.hex_presentation_address(offset),
            ViewMode::Code => self.editor.presentation_address(offset),
            ViewMode::Text => {
                let address = self
                    .editor
                    .executable()
                    .filter(|image| {
                        matches!(image.format, BinaryFormat::Pe32 | BinaryFormat::Pe64)
                            || executable_title_format(image.format)
                    })
                    .filter(|_| base.delta() == 0 && !self.editor.shows_file_offsets())
                    .and_then(|image| image.file_view_va(offset).ok());
                (
                    base.apply(address.map_or(offset.get(), |address| address.get())),
                    address.is_some(),
                )
            }
        };
        let wide = format.is_some_and(wide_title_format)
            || self.editor.document().len().saturating_sub(1) > u64::from(u32::MAX)
            || wide_display_address(address);
        display_address(address, self.title_address_marker(mapped), wide)
    }

    fn hex_presentation_address(&self, offset: FileOffset) -> (i128, bool) {
        hex_address(&self.editor, offset)
    }

    pub(super) fn align_unicode_hex_viewport(&mut self, cursor: u64) {
        if let HexTable::Unicode { odd, .. } = self.text.encoding.hex_table()
            && self.bytes_per_row.is_multiple_of(2)
            && self.top % 2 != u64::from(odd)
        {
            let aligned = (self.top & !1) | u64::from(odd);
            if aligned <= cursor {
                self.top = aligned;
            }
        }
    }

    fn hex_word_rows(&self, stride: usize) -> bool {
        stride >= 2
            && stride.is_multiple_of(2)
            && matches!(self.text.encoding.hex_table(),
                HexTable::Unicode { odd, .. } if self.top % 2 == u64::from(odd))
    }

    pub(super) fn hex_character_alignment(&self) -> Option<bool> {
        (self.editor.mode() == hiewbie_core::ViewMode::Hex
            && self.editor.is_editing()
            && !self.editor.is_inserting()
            && self.entry_column == EntryColumn::Ascii
            && self.hex_word_rows(self.bytes_per_row))
        .then_some(!self.top.is_multiple_of(2))
    }

    pub(super) fn hex_eof_after_partial_word(&self) -> bool {
        self.hex_character_alignment().is_some_and(|odd| {
            let length = self.editor.document().len();
            self.editor.cursor().get() == length && length % 2 != u64::from(odd)
        })
    }

    pub(super) fn move_hex_character(&mut self, odd: bool, forward: bool) -> UiAction {
        match self.editor.adjacent_hex_word(odd, forward) {
            Ok(at) if at.get() == self.editor.document().len() => {
                self.dispatch(Command::GotoHexEof)
            }
            Ok(at) => {
                let distance = at.get().wrapping_sub(self.editor.cursor().get());
                self.dispatch(Command::Move(distance as i64))
            }
            Err(error) => {
                self.notice(error.to_string());
                UiAction::Continue
            }
        }
    }

    pub(super) fn enter_hex_word(&mut self, odd: bool, character: char) -> UiAction {
        let value = u16::try_from(u32::from(character)).ok().filter(|&word| {
            !super::unsafe_terminal_character(character)
                && self.text.encoding.hex_table().word_glyph(word) == character
        });
        let Some(value) = value else {
            self.notice("The current table cannot represent this character in one word");
            return UiAction::Continue;
        };
        self.hint("Character staged. F9 saves. Esc discards.");
        self.dispatch(Command::WriteHexWord { odd, value })
    }

    pub(super) fn hex_layout(&self, width: u16) -> HexLayout {
        let length = self.editor.document().len();
        let base = self.editor.display_base();
        let cursor = self.hex_presentation_address(self.editor.cursor()).0;
        let wide = self.hex_format().is_some_and(wide_title_format)
            || wide_display_address(cursor)
            || (base.delta() != 0
                && [0, length.saturating_sub(1)]
                    .into_iter()
                    .any(|address| wide_display_address(base.apply(address))));
        HexLayout::new(self.rows_width(width), length, wide, self.hex_rows)
    }

    // The title always presents the full address. PE Hex editing uses file
    // offsets, and ambiguous or unbacked addresses also fall back to file offsets.
    pub(super) fn render_hex_title(&self, frame: &mut Frame<'_>, area: Rect, scan: Option<u64>) {
        let format = self.hex_format();
        let cursor = FileOffset::new(scan.unwrap_or(self.editor.cursor().get()));
        let address = self.title_address(cursor);
        let mode = match format {
            Some(format) => title_format_label(format),
            None => self.map_label(),
        };
        let detail = match format {
            Some(BinaryFormat::Pe32) => pe32_title_detail("", &address),
            Some(
                BinaryFormat::Nlm
                | BinaryFormat::Lan
                | BinaryFormat::Dsk
                | BinaryFormat::Ne
                | BinaryFormat::Le
                | BinaryFormat::Lx,
            ) => {
                let position = format!("{mode}{address}");
                format!("{position:>26}")
            }
            Some(format) if executable_title_format(format) => {
                let position = format!("{mode:<3}{address}");
                format!("{position:>26}")
            }
            _ => format!("     {mode:>3}{address:>18}"),
        };
        self.render_byte_title(frame, area, &address, &detail, mode, scan.is_none());
    }

    pub(super) fn render_text_title(&self, frame: &mut Frame<'_>, area: Rect, scan: Option<u64>) {
        let offset = scan.map_or_else(|| self.editor.cursor(), FileOffset::new);
        let column = self
            .text
            .horizontal()
            .map_or_else(String::new, |column| column.to_string());
        if let Some(image) = self.editor.executable()
            && (matches!(image.format, BinaryFormat::Pe32 | BinaryFormat::Pe64)
                || executable_title_format(image.format))
        {
            let format = title_format_label(image.format);
            let address = self.title_address(offset);
            let detail = match image.format {
                BinaryFormat::Pe32 => pe32_title_detail(&column, &address),
                BinaryFormat::Pe64 => format!("{column:>5}{format:>3}{address:>18}"),
                _ => {
                    let separator = if column.is_empty() { "" } else { " " };
                    let position = format!("{column}{separator}{format:<3}{address}");
                    format!("{position:>26}")
                }
            };
            self.render_byte_title(frame, area, &address, &detail, format, scan.is_none());
            return;
        }
        let label = self.title_address(offset);
        let address = label.trim_start();
        let address_width = address.len().max(13);
        let column_width = 26 - address_width;
        let detail = format!("{column:>column_width$}{address:>address_width$}");
        self.render_byte_title(frame, area, address, &detail, &column, scan.is_none());
    }

    pub(super) fn render_code_title(&self, frame: &mut Frame<'_>, area: Rect, scan: Option<u64>) {
        let cursor = scan.map_or_else(|| self.editor.cursor(), FileOffset::new);
        let profile = self.editor.decode_context();
        let address = self.title_address(cursor);
        let automatic = self.editor.decode_mode_override().is_none();
        let contributed;
        let thumb;
        let context = match (profile.mode, automatic, profile.arm_revision) {
            // The first four characters of an extension's decoder id.
            (Some(DecodeMode::Contributed(name)), _, _) => {
                contributed = name
                    .local()
                    .chars()
                    .take(4)
                    .collect::<String>()
                    .to_uppercase();
                contributed.as_str()
            }
            (Some(DecodeMode::Arm), _, Some(revision)) => revision.title(),
            (Some(DecodeMode::Thumb), _, Some(revision)) => {
                // The field holds eight columns, as many as `THMv5TEJ`.
                let version = revision.title().trim_start_matches("ARM");
                let space = if version.len() < 5 { " " } else { "" };
                thumb = format!("THM{space}{version}");
                thumb.as_str()
            }
            (Some(DecodeMode::X86_16), true, _) => "a16",
            (Some(DecodeMode::X86_32), true, _) => "a32",
            (Some(DecodeMode::X86_64), true, _) => "a64",
            (Some(DecodeMode::X86_16), false, _) => "16",
            (Some(DecodeMode::X86_32), false, _) => "32",
            (Some(DecodeMode::X86_64), false, _) => "64",
            // HIEW 8.63 titles automatic ARM with its 32-bit width (H21-16).
            (Some(DecodeMode::Arm), true, None) => "a32",
            (Some(DecodeMode::Arm), _, _) => "ARM",
            (Some(DecodeMode::Thumb), _, _) => "THM",
            (Some(DecodeMode::Aarch64), _, _) => "A64",
            (None, _, _) => "",
        };
        // HIEW 8.63 keeps the x86 width in the title after Shift+F1.
        let context = self.toggled_decoder_label().unwrap_or(context);
        let address_width = address.len().max(13);
        let context_width = 26 - address_width;
        let detail = match self.hex_format() {
            Some(BinaryFormat::Nlm | BinaryFormat::Lan | BinaryFormat::Dsk) => {
                format!("{context:>4}{:>4}{address:>18}", "NLM")
            }
            // HIEW 8.63 writes `a16     00000074`; the owner kept hiewbie's tag and
            // load-module address (DOS-02).
            Some(BinaryFormat::Mz) => format!("{context:>4}{:>4}{address:>18}", "MZ"),
            Some(BinaryFormat::Com) => format!("{context:>4}{:>4}{address:>18}", "COM"),
            // HIEW 8.63 writes `a16  NE.00010004` and `a32  LX.00010010`.
            Some(format @ (BinaryFormat::Ne | BinaryFormat::Le | BinaryFormat::Lx)) => {
                split_title_detail(context, &format!("{format}{address}"))
            }
            Some(BinaryFormat::Pe32) => pe32_title_detail(context, &address),
            Some(BinaryFormat::Pe64) => format!("{context:>4}{:>4}{address:>18}", "PE+"),
            // HIEW 8.63 shows `a64 M64.00000000`00001500` at a Mach-O entry.
            Some(format)
                if executable_title_format(format) && context.len() + 4 + address.len() <= 26 =>
            {
                let label = title_format_label(format);
                let separator = if context.is_empty() { "" } else { " " };
                let position = format!("{context}{separator}{label:<3}{address}");
                format!("{position:>26}")
            }
            _ => format!("{context:>context_width$}{address:>address_width$}"),
        };
        self.render_byte_title(frame, area, &address, &detail, context, scan.is_none());
    }

    fn render_byte_title(
        &self,
        frame: &mut Frame<'_>,
        area: Rect,
        address: &str,
        detail: &str,
        context: &str,
        at_cursor: bool,
    ) {
        let highlight = self.profile_layout.wide
            && area.width > 100
            && matches!(self.editor.mode(), ViewMode::Hex | ViewMode::Code)
            && at_cursor;
        let inserting_in_view = self.editor.is_inserting() && !self.editor.is_editing();
        // HIEW 8.63 shows F2 Direct and F4 Area in the title while Search is open.
        let (search_direction, search_block) = match &self.dialog {
            Some(Dialog::Search(search)) => (search.direction, search.block_area),
            _ => match self.search_draft {
                Some(draft) => (draft.direction, draft.block_area),
                None => (
                    self.editor.search_direction(),
                    self.editor.search_uses_block(),
                ),
            },
        };
        let scope = if search_block { 'B' } else { 'F' };
        let access = match (self.file_access, inserting_in_view) {
            (FileAccess::Read, true) => "RI",
            (FileAccess::Write, true) => "WI",
            (FileAccess::Updated, true) => "UI",
            (FileAccess::Read, false) => "RO",
            (FileAccess::Write, false) => "WO",
            (FileAccess::Updated, false) => "UO",
        };
        let bookmarks: String;
        let accessible = self.theme != crate::settings::Theme::Classic;
        // HIEW 8.63 marks recording with `R` before the direction arrow and
        // keeps the state field (FK-49). The narrow title has no arrow.
        let recording = self.editor.is_recording();
        let state = if self.reopen_required {
            "REOPEN  "
        } else if recording && area.width < 63 {
            "RECORD  "
        } else if accessible && self.editor.is_read_only() {
            "READONLY"
        } else if accessible && (self.editor.document().is_dirty() || self.pending_nibble.is_some())
        {
            "DIRTY   "
        } else if accessible && self.editor.block_selection().is_some() {
            "MARKED  "
        } else if self.editor.is_editing() && self.editor.is_inserting() {
            "INSERT  "
        } else if self.editor.is_editing() {
            "EDITMODE"
        } else {
            bookmarks = self
                .editor
                .bookmark_marks()
                .into_iter()
                .enumerate()
                .map(|(index, mark)| match mark {
                    BookmarkMark::Empty => '-',
                    BookmarkMark::Stored => char::from(b'1' + index as u8),
                    BookmarkMark::Current => '♦',
                })
                .collect();
            &bookmarks
        };
        if area.width < MIN_FULL_TITLE_WIDTH {
            let title = if self.editor.mode() == hiewbie_core::ViewMode::Code {
                let context = if address.len() + context.len() + 2 > usize::from(area.width) {
                    // `ARMv6T2` and `THMv5TEJ` leave out the version.
                    match context.get(..3) {
                        Some(short @ ("ARM" | "THM")) => short,
                        _ => context,
                    }
                } else {
                    context
                };
                let dirty = if self.editor.document().is_dirty() {
                    "*"
                } else {
                    ""
                };
                format!(
                    " {context} {} {dirty}{scope}{access} {state}",
                    address.trim_start()
                )
            } else {
                format!(" {address} {scope}{access} {state} {context}")
            };
            let title = match (self.source_label, self.editor.member_origin()) {
                (Some(source), Some(origin)) => {
                    format!(" {source} {}{title}", origin.label())
                }
                (Some(source), None) => format!(" {source}{title}"),
                (None, _) => title,
            };
            let line = position_title(&title, address, highlight);
            frame.render_widget(Paragraph::new(line).style(render::PANEL), area);
        } else {
            let start = area.right() - TITLE_STATUS_WIDTH;
            let version = self
                .live_caption()
                .unwrap_or(concat!("hiewbie ", env!("CARGO_PKG_VERSION")));
            let cpu_label;
            let caption = if let Some(source) = self.source_label {
                source
            } else if self.editor.mode() == hiewbie_core::ViewMode::Code
                && let Some(cpu) = self.editor.decode_context().cpu
                && self.editor.cpu_profile_override() == Some(cpu)
            {
                // The caption cell holds 18 columns.
                cpu_label = match cpu {
                    hiewbie_core::instructions::CpuProfile::Arm(core) => format!(
                        "CPU {} r{}p{}",
                        core.part.short_name(),
                        core.variant,
                        core.revision
                    ),
                    // The names of the plugin and of its decoder do not fit.
                    _ => {
                        let name = cpu.to_string();
                        format!("CPU {}", name.rsplit('.').next().unwrap_or(&name))
                    }
                };
                &cpu_label
            } else {
                version
            };
            let direction = match search_direction {
                hiewbie_core::SearchDirection::Forward => '↓',
                hiewbie_core::SearchDirection::Backward => '↑',
            };
            let status = format!("{direction}{scope}{access} {state}{detail}│{caption:<18}");
            frame.render_widget(Paragraph::new("").style(render::PANEL), area);
            frame.render_widget(
                Paragraph::new(position_title(&status, address, highlight)).style(render::PANEL),
                Rect::new(start, area.y, TITLE_STATUS_WIDTH, 1),
            );
            let mut label_width = start - area.x - 5;
            if label_width >= 40
                && let Some((_, section)) = self.editor.code_section(self.editor.cursor())
            {
                let label = format!("[{} > {}]", section.segment, section.name);
                let label = shorten_name(&label, usize::from(label_width / 2));
                let width = Line::raw(label.as_ref()).width() as u16;
                label_width -= width + 1;
                frame.render_widget(
                    Paragraph::new(label).style(render::PANEL),
                    Rect::new(start - width - 1, area.y, width, 1),
                );
            }
            frame.render_widget(
                Paragraph::new(self.fitted_title_label(label_width)).style(render::PANEL),
                Rect::new(area.x + 5, area.y, label_width, 1),
            );
            // HIEW 8.63 uses the cell before the arrow for `R` on red while
            // recording and for the slot digit on green while a macro plays.
            let mark = if recording {
                Some(('R', Color::LightRed))
            } else {
                self.macro_replay
                    .as_ref()
                    .map(|replay| (replay.slot_digit(), Color::Green))
            };
            if let Some((mark, background)) = mark
                && start > area.x
            {
                frame.render_widget(
                    Paragraph::new(mark.to_string())
                        .style(Style::new().fg(Color::White).bg(background)),
                    Rect::new(start - 1, area.y, 1, 1),
                );
            }
        }
        if let Some(bar) = self.position_bar_area(area) {
            frame.render_widget(
                Paragraph::new("▲").style(SCROLLBAR),
                Rect::new(bar.x, area.y, 1, 1),
            );
        }
    }

    pub(super) fn render_hex(&mut self, frame: &mut Frame<'_>, body: Rect, layout: &HexLayout) {
        self.mouse_map.begin(body);
        let length = self.editor.document().len();
        if self.reopen_required {
            frame.render_widget(
                Paragraph::new("<file was replaced; exit and reopen to verify its saved state>")
                    .style(BYTE_BODY),
                body,
            );
            return;
        }
        let mut layout = HexLayout { ..*layout };
        let context = match self.text.encoding.hex_table() {
            HexTable::Utf8 => 3,
            HexTable::Unicode { .. } => {
                layout.words = self.hex_word_rows(layout.bytes_per_row);
                0
            }
            _ => 0,
        };
        let prefix = self.top.min(context) as usize;
        let start = self.top - prefix as u64;
        let wanted = (self.visible_rows * layout.bytes_per_row).min(MAX_READ_BYTES - prefix);
        let limit = length
            .saturating_sub(start)
            .min((wanted + prefix + context as usize).min(MAX_READ_BYTES) as u64)
            as usize;
        let mut bytes = vec![0; limit];
        let count = match self
            .editor
            .document_mut()
            .read_at(FileOffset::new(start), &mut bytes)
        {
            Ok(count) => count,
            Err(error) => {
                self.notice_view_error(format!("Read failed: {error}"));
                frame.render_widget(Paragraph::new("<bytes unavailable>").style(BYTE_BODY), body);
                return;
            }
        };
        bytes.truncate(count);
        let relative = self.editor.cursor().get().saturating_sub(start);
        let glyphs = (context != 0).then(|| {
            // Render the staged digit in the same frame and decode sequences
            // across row and viewport boundaries without moving a byte hit.
            let pending = self
                .pending_nibble
                .zip(usize::try_from(relative).ok())
                .and_then(|(digit, index)| {
                    let byte = bytes.get_mut(index)?;
                    let original = std::mem::replace(byte, (digit << 4) | (*byte & 15));
                    Some((index, original))
                });
            let glyphs = utf8_hex_glyphs(&bytes);
            if let Some((index, original)) = pending {
                bytes[index] = original;
            }
            glyphs
        });
        let first = prefix.min(bytes.len());
        let count = (bytes.len() - first).min(wanted);
        let at_eof = self.editor.cursor().get() == length;
        // The character after an unpaired byte occupies the next cell.
        // Its visual position does not move the physical EOF or create a hit.
        let gap = usize::from(self.hex_eof_after_partial_word() && length < u64::MAX);
        if self.editing_caret_visible() {
            let relative = self.editor.cursor().get().saturating_sub(self.top);
            if relative < count as u64 || (at_eof && relative == count as u64) {
                let position = relative as usize + gap;
                let index = position % layout.bytes_per_row;
                let row = position / layout.bytes_per_row;
                let column = match self.entry_column {
                    EntryColumn::Ascii => layout.character_column(index),
                    EntryColumn::Hex => {
                        layout.hex_column(index) + usize::from(self.hex_caret_on_low_digit())
                    }
                };
                render::set_body_caret(frame, body, column, row);
            }
        }
        let mut rows = Vec::new();
        for (row, bytes) in bytes[first..first + count]
            .chunks(layout.bytes_per_row)
            .enumerate()
        {
            let index = row * layout.bytes_per_row;
            let offset = self.top + index as u64;
            for index in 0..bytes.len() {
                let position = FileOffset::new(offset + index as u64);
                let hex = layout.hex_column(index);
                self.mouse_map
                    .add(row, hex..hex + 2, position, Some(EntryColumn::Hex));
                if !layout.words || index.is_multiple_of(2) {
                    let ascii = layout.character_column(index);
                    self.mouse_map
                        .add(row, ascii..ascii + 1, position, Some(EntryColumn::Ascii));
                }
            }
            let glyphs = glyphs
                .as_ref()
                .map(|glyphs| &glyphs[first + index..first + index + bytes.len()]);
            rows.push(self.hex_line(offset, bytes, &layout, glyphs, body.width > 100));
        }
        if at_eof
            && (count + gap).is_multiple_of(layout.bytes_per_row)
            && rows.len() < self.visible_rows
        {
            rows.push(self.hex_line(
                self.top + (count + gap) as u64,
                &[],
                &layout,
                None,
                body.width > 100,
            ));
        }
        frame.render_widget(Paragraph::new(rows).style(BYTE_BODY), body);
        // The Hex bar scales the last offset of one extra display row.
        let end = self
            .top
            .saturating_add(wanted as u64 + layout.bytes_per_row as u64 - 1);
        self.draw_position(frame, body, end, length);
        if self.inspector_visible()
            && let Some(space) = hiewbie_core::InspectorSpace::hex(
                body.width.into(),
                body.height.into(),
                layout.address_width,
                layout.bytes_per_row,
            )
        {
            let panel = self.editor.inspect_hex(space, self.pending_nibble);
            super::render::render_inspector(frame, body, panel);
        }
    }

    // Entering edit mode starts a new document revision. Never paint
    // relocation marks from a prior layout or an edited table.
    pub(super) fn hex_edit_needs_relocations(&self) -> bool {
        self.editor.mode() == ViewMode::Hex
            && self.editor.is_editing()
            && matches!(
                self.edit_format,
                Some(BinaryFormat::Mz | BinaryFormat::Pe32 | BinaryFormat::Pe64)
            )
    }

    fn hex_line(
        &self,
        offset: u64,
        bytes: &[u8],
        layout: &HexLayout,
        glyphs: Option<&[char]>,
        wide: bool,
    ) -> Line<'static> {
        let editing = self.editor.is_editing();
        let (address, mapped) = self.hex_presentation_address(FileOffset::new(offset));
        let address = display_address(
            address,
            if mapped { '.' } else { ' ' },
            layout.address_width == 17,
        );
        let cursor = self.editor.cursor().get();
        let selected =
            (offset..offset.saturating_add(layout.bytes_per_row as u64)).contains(&cursor);
        let address_style = if self.profile_layout.wide && wide && selected {
            CURRENT_OFFSET
        } else {
            BYTE_BODY
        };
        let mut spans = vec![Span::styled(format!(" {address}:  "), address_style)];
        let mut characters = Vec::with_capacity(bytes.len());
        let block = self.editor.block_selection().map(|block| block.range);
        let search_match = self.view_search_match();
        let table = self.text.encoding.hex_table();
        let cell = |index: usize| {
            let position = offset.checked_add(index as u64).map(FileOffset::new);
            let Some(byte) = bytes.get(index).copied() else {
                let eof = FileOffset::new(self.editor.document().len());
                let selected = !editing && position == Some(eof) && self.editor.cursor() == eof;
                return (None, if selected { SELECTED } else { BYTE_BODY }, BYTE_BODY);
            };
            let position = position.expect("a visible byte has a valid file offset");
            let current = position == self.editor.cursor();
            let shown = self
                .pending_nibble
                .filter(|_| current)
                .map_or(byte, |nibble| (nibble << 4) | (byte & 15));
            let modified =
                editing && (shown != byte || self.editor.document().is_byte_modified(position));
            let hit = !editing && search_match.is_some_and(|range| range.contains(position));
            let style = if hit {
                render::SEARCH_HIT
            } else {
                byte_style(editing, current, modified, block, position)
            };
            let style = if style == BYTE_BODY {
                super::annotations::byte_mark_style(&self.editor, style, position)
            } else {
                style
            };
            let separator = if modified || style == render::MARK {
                style
            } else {
                BYTE_BODY
            };
            (Some(shown), style, separator)
        };
        let relocated = self.editor.relocation_marks(FileRange {
            offset: FileOffset::new(offset),
            len: bytes.len() as u64,
        });
        let digit_span = |byte: Option<u8>, style, index: usize| {
            let style = relocation_style(
                style,
                relocated.get(index).copied().unwrap_or(false),
                self.theme,
            );
            Span::styled(
                byte.map_or_else(|| "  ".to_owned(), |byte| format!("{byte:02X}")),
                style,
            )
        };
        let unit_width = if layout.words { 2 } else { 1 };
        let units = layout.bytes_per_row / unit_width;
        for unit in 0..units {
            let index = unit * unit_width;
            let (low, low_style, low_separator) = cell(index);
            let mut separator = low_separator;
            if layout.words {
                let (high, high_style, high_separator) = cell(index + 1);
                // HIEW pads a final half-word with zeros in the number only.
                // Keep the glyph, mouse targets and edits tied to real bytes.
                let high_digits = high.or(low.map(|_| 0));
                spans.push(digit_span(high_digits, high_style, index + 1));
                if separator == BYTE_BODY {
                    separator = high_separator;
                }
                if let Some(low) = low {
                    let glyph = high.map_or('?', |high| {
                        table.word_glyph(u16::from_le_bytes([low, high]))
                    });
                    let style = if low_style == BYTE_BODY {
                        high_style
                    } else {
                        low_style
                    };
                    characters.push(Span::styled(glyph.to_string(), style));
                } else if low_style == SELECTED {
                    characters.push(Span::styled(" ", SELECTED));
                }
            } else if let Some(byte) = low {
                let glyph = glyphs.map_or_else(|| table.byte_glyph(byte), |glyphs| glyphs[index]);
                characters.push(Span::styled(glyph.to_string(), low_style));
            } else if low_style == SELECTED {
                characters.push(Span::styled(" ", SELECTED));
            }
            spans.push(digit_span(low, low_style, index));
            let delimiter = if unit + 1 < units && unit % 4 == 3 {
                "-"
            } else {
                " "
            };
            spans.push(Span::styled(delimiter, separator));
        }
        spans.push(Span::raw(" "));
        spans.extend(characters);
        Line::from(spans)
    }

    pub(super) fn title_address_marker(&self, mapped: bool) -> char {
        if mapped {
            '.'
        } else if self.editor.display_base().delta() != 0 {
            '+'
        } else {
            ' '
        }
    }
}

/// The address of a byte in Hex, and whether it is a local one.
pub(super) fn hex_address<S: ByteSource>(editor: &Editor<S>, offset: FileOffset) -> (i128, bool) {
    if editor.display_base().delta() == 0
        && !editor.is_editing()
        && !editor.shows_file_offsets()
        && !editor.decode_context().raw
        && let Some(image) = editor.executable()
    {
        if let Some(module) = image.netware.as_ref()
            && let Some(range) = [module.code, module.data]
                .into_iter()
                .flatten()
                .find(|range| range.contains(offset))
        {
            return (i128::from(offset.get() - range.offset.get()), true);
        }
        if let Some(address) = super::ne_header::stored_iterated_address(image, offset) {
            return (i128::from(address.packed().get()), true);
        }
    }
    editor.presentation_address(offset)
}

/// Classic uses HIEW's 13h instead of 1Bh on the affected digits.
/// Other palettes can map both cyan intensities to the same foreground.
pub(super) fn relocation_style(style: Style, marked: bool, theme: crate::settings::Theme) -> Style {
    if !marked || style != BYTE_BODY {
        return style;
    }
    let relocated = BYTE_BODY.fg(Color::Cyan);
    if theme == crate::settings::Theme::Classic {
        relocated
    } else {
        relocated.add_modifier(Modifier::UNDERLINED)
    }
}

fn byte_style(
    editing: bool,
    current: bool,
    modified: bool,
    block: Option<FileRange>,
    position: FileOffset,
) -> Style {
    if !editing && current {
        SELECTED
    } else if block.is_some_and(|range| range.contains(position)) {
        render::MARK
    } else if modified {
        CHANGED
    } else {
        BYTE_BODY
    }
}

/// HIEW labels the image format next to the title address.
const fn title_format_label(format: BinaryFormat) -> &'static str {
    match format {
        BinaryFormat::Mz => "MZ",
        BinaryFormat::Com => "COM",
        BinaryFormat::Ne => "NE",
        BinaryFormat::Le => "LE",
        BinaryFormat::Lx => "LX",
        BinaryFormat::Nlm | BinaryFormat::Lan | BinaryFormat::Dsk => "NLM",
        BinaryFormat::Pe32 => "PE",
        BinaryFormat::Pe64 => "PE+",
        BinaryFormat::Elf32 => "ELF",
        BinaryFormat::Elf64 => "E64",
        BinaryFormat::MachO32 => "MCH",
        BinaryFormat::MachO64 => "M64",
        BinaryFormat::Te32 => "TE",
        // HIEW 8.63 does not recognize these; the labels are hiewbie's.
        BinaryFormat::Te64 => "TE64",
        BinaryFormat::TeUnknown => "TE?",
        BinaryFormat::Coff32 | BinaryFormat::Coff64 => "COFF",
    }
}

/// ELF, Mach-O, and TE titles put the label directly before the address.
const fn executable_title_format(format: BinaryFormat) -> bool {
    matches!(
        format,
        BinaryFormat::Elf32
            | BinaryFormat::Elf64
            | BinaryFormat::MachO32
            | BinaryFormat::MachO64
            | BinaryFormat::Te32
            | BinaryFormat::Te64
            | BinaryFormat::TeUnknown
            | BinaryFormat::Coff32
            | BinaryFormat::Coff64
    )
}

/// 64-bit images always show the full 16-digit title address.
pub(super) const fn wide_title_format(format: BinaryFormat) -> bool {
    matches!(
        format,
        BinaryFormat::Pe64
            | BinaryFormat::Elf64
            | BinaryFormat::MachO64
            | BinaryFormat::Te64
            | BinaryFormat::Coff64
    )
}

/// HIEW 8.63 right-aligns the decoder and the position in two 13-cell halves.
fn split_title_detail(context: &str, position: &str) -> String {
    if context.len() <= 13 && position.len() <= 13 {
        format!("{context:>13}{position:>13}")
    } else {
        let detail = format!("{context} {position}");
        format!("{:>26}", detail.trim_start())
    }
}

fn pe32_title_detail(context: &str, address: &str) -> String {
    let separator = if context.is_empty() { "" } else { " " };
    let detail = format!("{context}{separator}PE {address}");
    format!("{detail:>26}")
}

/// The share of the file before `end`, in whole percent.
fn file_percent(end: u64, length: u64) -> u8 {
    (u128::from(end.min(length)) * 100 / u128::from(length.max(1))) as u8
}

pub(super) fn byte_percentbar_fill(bar: Rect, end: u64, length: u64) -> u16 {
    let percent = u32::from(file_percent(end, length));
    let scaled = percent * (u32::from(bar.height) + 1) / 100;
    scaled
        .saturating_sub(2)
        .min(u32::from(scrollbar_track(bar).height)) as u16
}

/// The cells of the bar column between its two arrows at each end.
pub(super) fn scrollbar_track(bar: Rect) -> Rect {
    Rect::new(
        bar.x,
        bar.y.saturating_add(1),
        bar.width.min(1),
        bar.height.saturating_sub(3),
    )
}

impl<S: ByteSource> Ui<S> {
    /// The width that rows can use: everything except a bar on the right.
    /// Hex and Decode rows start with a blank cell, which a bar on the left
    /// covers.
    pub(super) fn rows_width(&self, width: u16) -> u16 {
        width.saturating_sub(u16::from(self.profile_layout.bar == PositionBar::Right))
    }

    /// The rows of a document view below the title, without a bar on the right.
    pub(super) fn document_rows(&self, area: Rect) -> Rect {
        Rect::new(
            area.x,
            area.y + 1,
            self.rows_width(area.width),
            area.height.saturating_sub(2),
        )
    }

    /// The column of the position bar in `area`.
    fn position_bar_area(&self, area: Rect) -> Option<Rect> {
        let x = match self.profile_layout.bar {
            PositionBar::Left => area.x,
            PositionBar::Right => area.right().saturating_sub(1),
            PositionBar::Percent => return None,
        };
        Some(Rect {
            x,
            width: area.width.min(1),
            ..area
        })
    }

    /// Shows how much of the file lies before `end`: the bar beside the rows,
    /// or the number at the start of the title row above them.
    pub(super) fn draw_position(
        &mut self,
        frame: &mut Frame<'_>,
        body: Rect,
        end: u64,
        length: u64,
    ) {
        let screen = Rect {
            width: body.width + u16::from(self.profile_layout.bar == PositionBar::Right),
            ..body
        };
        let Some(bar) = self.position_bar_area(screen) else {
            // A narrow title row starts with the address.
            if body.width >= MIN_FULL_TITLE_WIDTH && body.y > 0 {
                frame.render_widget(
                    Paragraph::new(format!("{:>3}%", file_percent(end, length)))
                        .style(render::PANEL),
                    Rect::new(body.x, body.y - 1, 4, 1),
                );
            }
            return;
        };
        let filled = byte_percentbar_fill(bar, end, length);
        let track = scrollbar_track(bar).height;
        let mut lines = Vec::with_capacity(usize::from(bar.height));
        lines.push(Line::raw("↑"));
        lines.extend((0..track).map(|row| Line::raw(if row < filled { "▓" } else { "░" })));
        lines.push(Line::raw("↓"));
        lines.push(Line::raw("▼"));
        frame.render_widget(Paragraph::new(lines).style(SCROLLBAR), bar);
        self.mouse_map.record_position_bar(bar);
    }

    /// The cells of the title row that hold the file name, from column 5 to
    /// the status fields.
    pub(super) fn title_label_width(&self, area: Rect) -> u16 {
        area.width.saturating_sub(TITLE_STATUS_WIDTH + 5)
    }

    /// The file name as the title row shows it in `label_width` cells. HIEW
    /// 8.63 keeps two blank cells before the status. A name that does not
    /// fit is cut one cell shorter and ends with a mark.
    pub(super) fn fitted_title_label(&self, label_width: u16) -> String {
        let room = usize::from(label_width).saturating_sub(2);
        if Span::raw(self.label.as_str()).width() <= room {
            self.label.clone()
        } else if let Some(label) = &self.member_label
            && Span::raw(label.as_str()).width() <= room
        {
            label.clone()
        } else if Span::raw(self.short_label.as_str()).width() <= room {
            self.short_label.clone()
        } else {
            cut_label(&self.short_label, room.saturating_sub(1))
        }
    }
}

/// The narrowest title row with separate file name and status fields.
const MIN_FULL_TITLE_WIDTH: u16 = 63;

fn position_title<'a>(text: &'a str, address: &str, highlight: bool) -> Line<'a> {
    let address = address.trim_start();
    if highlight && let Some(start) = text.rfind(address) {
        let end = start + address.len();
        return Line::from(vec![
            Span::raw(&text[..start]),
            Span::styled(&text[start..end], TITLE_OFFSET),
            Span::raw(&text[end..]),
        ]);
    }
    Line::raw(text)
}

/// The status fields at the right end of a full title row.
const TITLE_STATUS_WIDTH: u16 = 58;

pub(super) use hiewbie_core::codepage::pc_glyph;

/// Keeps the leading characters of `label` that fit in `width` cells and
/// appends HIEW's continuation mark.
fn cut_label(label: &str, width: usize) -> String {
    let mut used = 0;
    let mut cut: String = label
        .chars()
        .take_while(|&character| {
            used += Span::raw(character.to_string()).width();
            used <= width
        })
        .collect();
    cut.push('►');
    cut
}
