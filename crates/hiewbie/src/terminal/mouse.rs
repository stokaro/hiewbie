//! Hit targets derived from the byte and instruction cells in the last frame.

use std::io;
use std::ops::Range;

use hiewbie_core::{ByteSource, FileOffset};
use ratatui::crossterm::event::{
    KeyCode, KeyEvent, KeyModifiers, MouseButton, MouseEvent, MouseEventKind,
};
use ratatui::layout::{Position, Rect};

use super::{Command, Dialog, EntryColumn, ModeChoice, Ui, UiAction};

pub(super) fn capture(enable: bool) -> io::Result<()> {
    #[cfg(windows)]
    {
        use ratatui::crossterm::{
            event::{DisableMouseCapture, EnableMouseCapture},
            execute,
        };

        if enable {
            execute!(io::stdout(), EnableMouseCapture)
        } else {
            execute!(io::stdout(), DisableMouseCapture)
        }
    }
    #[cfg(unix)]
    {
        use std::io::Write;

        // Normal tracking sends button and wheel reports without idle motion.
        // SGR coordinates also work in wide terminals.
        let modes: &[u8] = if enable {
            b"\x1b[?1000h\x1b[?1006h"
        } else {
            b"\x1b[?1006l\x1b[?1000l"
        };
        let mut output = io::stdout().lock();
        output.write_all(modes)?;
        output.flush()
    }
}

#[derive(Default)]
pub(super) struct MouseMap {
    body: Rect,
    scrollbar: bool,
    covered_row: Option<u16>,
    hits: Vec<Hit>,
    instructions: Vec<FileOffset>,
}

#[derive(Clone, Copy)]
struct Hit {
    offset: FileOffset,
    column: u16,
    end: u16,
    row: u16,
    entry: Option<EntryColumn>,
}

impl MouseMap {
    pub(super) fn begin(&mut self, body: Rect) {
        self.body = body;
        self.scrollbar = false;
        self.covered_row = None;
        self.hits.clear();
        self.instructions.clear();
    }

    pub(super) fn record_scrollbar(&mut self) {
        self.scrollbar = true;
    }

    fn scrollbar_target(&self, position: Position, length: u64) -> Option<FileOffset> {
        let track = super::hex_view::scrollbar_track(self.body);
        if !self.scrollbar || length == 0 || !track.contains(position) {
            return None;
        }
        let row = u128::from(position.y - track.y);
        let last_row = u128::from(track.height.saturating_sub(1).max(1));
        let offset = row * u128::from(length - 1) / last_row;
        Some(FileOffset::new(offset as u64))
    }

    pub(super) fn cover_row(&mut self, row: u16) {
        self.covered_row = Some(row);
    }

    pub(super) fn add(
        &mut self,
        row: usize,
        columns: Range<usize>,
        offset: FileOffset,
        entry: Option<EntryColumn>,
    ) {
        let end = columns.end.min(usize::from(self.body.width));
        if row < usize::from(self.body.height) && columns.start < end {
            self.hits.push(Hit {
                offset,
                column: self.body.x + columns.start as u16,
                end: self.body.x + end as u16,
                row: self.body.y + row as u16,
                entry,
            });
        }
    }

    pub(super) fn add_instruction(&mut self, offset: FileOffset) {
        self.instructions.push(offset);
    }

    fn adjacent_instruction(&self, offset: FileOffset, forward: bool) -> Option<FileOffset> {
        let next = self.instructions.partition_point(|start| *start <= offset);
        let index = if forward { next } else { next.checked_sub(2)? };
        self.instructions.get(index).copied()
    }

    fn accepts(&self, position: Position) -> bool {
        self.body.contains(position) && self.covered_row != Some(position.y)
    }

    fn hit(&self, position: Position) -> Option<Hit> {
        self.hits
            .iter()
            .copied()
            .find(|hit| hit.row == position.y && (hit.column..hit.end).contains(&position.x))
    }
}

impl<S: ByteSource> Ui<S> {
    pub(super) fn mouse(&mut self, event: MouseEvent) -> Option<UiAction> {
        let position = Position::new(event.column, event.row);
        if self.screen_export.is_some()
            || self.reopen_required
            || self.editor.is_searching()
            || self.editor.block_fill_position().is_some()
            || self.export_in_progress
        {
            return None;
        }
        if self.dialog.is_some() {
            return self.dialog_mouse(event, std::time::Instant::now());
        }
        if !event.modifiers.is_empty() || !self.mouse_map.accepts(position) {
            return None;
        }

        match event.kind {
            MouseEventKind::Down(MouseButton::Left) => {
                if !self.editor.is_editing()
                    && let Some(offset) = self
                        .mouse_map
                        .scrollbar_target(position, self.editor.document().len())
                {
                    if offset != self.editor.cursor() {
                        self.show_hex_message = false;
                        self.capture_navigation_viewport();
                        return Some(self.dispatch(Command::GotoFileTarget(offset)));
                    }
                    return None;
                }
                self.select_hit(self.mouse_map.hit(position)?, position.x);
                Some(UiAction::Continue)
            }
            MouseEventKind::Down(MouseButton::Middle) if !self.editor.is_editing() => {
                Some(self.key(KeyEvent::new(KeyCode::Backspace, KeyModifiers::NONE)))
            }
            MouseEventKind::ScrollUp => Some(self.pointer_scroll(position.x, false)),
            MouseEventKind::ScrollDown => Some(self.pointer_scroll(position.x, true)),
            _ => None,
        }
    }

    pub(super) fn clear_dialog_pointer(&mut self) {
        if let Some(Dialog::Mode(picker)) = &mut self.dialog {
            picker.pointer = ListPointer::default();
        } else if let Some(help) = self.active_help() {
            help.clear_pointer();
        }
    }

    fn dialog_mouse(&mut self, event: MouseEvent, now: std::time::Instant) -> Option<UiAction> {
        if let Some(help) = self.active_help() {
            return Some(if help.mouse(event, now)? {
                self.key(KeyEvent::new(KeyCode::Esc, KeyModifiers::NONE))
            } else {
                UiAction::Continue
            });
        }
        let Some(Dialog::Mode(picker)) = &mut self.dialog else {
            return None;
        };
        let code = match picker.pointer.gesture(event, now)? {
            ListGesture::Select(row) => {
                picker.selected = ModeChoice::ALL[row];
                return Some(UiAction::Continue);
            }
            ListGesture::Activate(row) => {
                picker.selected = ModeChoice::ALL[row];
                KeyCode::Enter
            }
            ListGesture::Scroll(true) => KeyCode::Down,
            ListGesture::Scroll(false) => KeyCode::Up,
            ListGesture::Close => KeyCode::Esc,
        };
        Some(self.key(KeyEvent::new(code, KeyModifiers::NONE)))
    }

    fn pointer_scroll(&mut self, column: u16, forward: bool) -> UiAction {
        if self.mouse_map.scrollbar && column == self.mouse_map.body.x {
            let key = if forward {
                KeyCode::PageDown
            } else {
                KeyCode::PageUp
            };
            return self.key(KeyEvent::new(key, KeyModifiers::NONE));
        }
        if let Some(offset) = self
            .mouse_map
            .adjacent_instruction(self.editor.cursor(), forward)
        {
            self.show_hex_message = false;
            return self.dispatch(Command::Goto(offset));
        }

        let key = if forward { KeyCode::Down } else { KeyCode::Up };
        self.key(KeyEvent::new(key, KeyModifiers::NONE))
    }

    fn select_hit(&mut self, hit: Hit, column: u16) {
        let entry = hit.entry.filter(|_| self.editor.is_editing());
        let focus_changed = entry.is_some_and(|entry| entry != self.entry_column);
        let low = entry == Some(EntryColumn::Hex)
            && column == hit.column + 1
            && !self.editor.is_inserting();
        if hit.offset != self.editor.cursor() || focus_changed {
            self.show_hex_message = false;
            self.dispatch(Command::Goto(hit.offset));
        }
        if let Some(entry) = entry {
            self.entry_column = entry;
            if self.pending_nibble.is_none() {
                self.pointed_low_nibble = low;
            }
        }
    }
}

// List editors receive press and release events from both native input APIs.
// Two completed clicks must select the same rendered entry.
const DOUBLE_CLICK: std::time::Duration = std::time::Duration::from_millis(500);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ListTarget {
    Row(usize),
    Close,
}

pub(super) enum ListGesture {
    Select(usize),
    Activate(usize),
    Scroll(bool),
    Close,
}

#[derive(Debug, Default)]
pub(super) struct ListPointer {
    rows: Rect,
    close: Rect,
    first: usize,
    pressed: Option<(ListTarget, Position)>,
    clicked: Option<(usize, Position, std::time::Instant)>,
}

impl ListPointer {
    pub(super) fn frame(&mut self, mut rows: Rect, first: usize, count: usize, close: Rect) {
        rows.height = usize::from(rows.height).min(count.saturating_sub(first)) as u16;
        if (rows, first, close) != (self.rows, self.first, self.close) {
            self.reset();
        }
        (self.rows, self.first, self.close) = (rows, first, close);
    }

    pub(super) fn reset(&mut self) {
        self.pressed = None;
        self.clicked = None;
    }

    pub(super) fn gesture(
        &mut self,
        event: MouseEvent,
        now: std::time::Instant,
    ) -> Option<ListGesture> {
        if !event.modifiers.is_empty() {
            self.reset();
            return None;
        }
        let at = Position::new(event.column, event.row);
        let target = if self.close.contains(at) {
            Some(ListTarget::Close)
        } else if self.rows.contains(at) {
            Some(ListTarget::Row(
                self.first + usize::from(at.y - self.rows.y),
            ))
        } else {
            None
        };
        match event.kind {
            MouseEventKind::Down(MouseButton::Left) => {
                self.pressed = target.map(|target| (target, at));
                match target {
                    Some(ListTarget::Row(row)) => Some(ListGesture::Select(row)),
                    _ => {
                        self.clicked = None;
                        None
                    }
                }
            }
            MouseEventKind::Up(MouseButton::Left) => {
                let pressed = self.pressed.take();
                let previous = self.clicked.take();
                match target {
                    Some(target) if pressed == Some((target, at)) => match target {
                        ListTarget::Close => Some(ListGesture::Close),
                        ListTarget::Row(row) => {
                            if previous.is_some_and(|(last, pos, when)| {
                                last == row
                                    && pos == at
                                    && now.saturating_duration_since(when) <= DOUBLE_CLICK
                            }) {
                                Some(ListGesture::Activate(row))
                            } else {
                                self.clicked = Some((row, at, now));
                                None
                            }
                        }
                    },
                    _ => None,
                }
            }
            MouseEventKind::ScrollDown | MouseEventKind::ScrollUp => {
                self.reset();
                self.rows.contains(at).then_some(ListGesture::Scroll(
                    event.kind == MouseEventKind::ScrollDown,
                ))
            }
            MouseEventKind::Moved => None,
            _ => {
                self.reset();
                None
            }
        }
    }
}
