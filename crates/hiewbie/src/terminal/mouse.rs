//! Hit targets derived from the cells in the last frame.

use std::ops::Range;
use std::time::{Duration, Instant};

use hiewbie_core::{ByteSource, FileOffset, ViewMode};
use ratatui::crossterm::event::{
    KeyCode, KeyEvent, KeyModifiers, MouseButton, MouseEvent, MouseEventKind,
};
use ratatui::layout::{Position, Rect};

use super::render::FunctionSlots;
use super::{Command, Dialog, EntryColumn, ModeChoice, Ui, UiAction};

#[derive(Default)]
pub(super) struct MouseMap {
    body: Rect,
    scrollbar: bool,
    covered_row: Option<u16>,
    hits: Vec<Hit>,
    instructions: Vec<FileOffset>,
    block_clicks: BlockClicks,
    function_bar: Option<(Rect, FunctionSlots, [bool; 12])>,
}

#[derive(Clone, Copy)]
struct Hit {
    offset: FileOffset,
    column: u16,
    end: u16,
    row: u16,
    entry: Option<EntryColumn>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
struct BlockClick {
    cell: Position,
    body: Rect,
    offset: FileOffset,
    mode: ViewMode,
}

#[derive(Default)]
struct BlockClicks {
    pressed: Option<BlockClick>,
    completed: Option<(BlockClick, Instant)>,
}

impl BlockClicks {
    fn press(&mut self, target: BlockClick) {
        if self.pressed.replace(target).is_some() {
            self.completed = None;
        }
    }

    fn release(&mut self, target: Option<BlockClick>, now: Instant) -> bool {
        let pressed = self.pressed.take();
        let completed = self.completed.take();
        let Some(target) = target.filter(|target| Some(*target) == pressed) else {
            return false;
        };
        if completed.is_some_and(|(previous, when)| {
            previous == target && now.saturating_duration_since(when) <= Duration::from_millis(500)
        }) {
            true
        } else {
            self.completed = Some((target, now));
            false
        }
    }
}

impl<S: ByteSource> Ui<S> {
    fn track_block_click(&mut self, kind: MouseEventKind, cell: Position, now: Instant) -> bool {
        let mode = self.editor.mode();
        let down = kind == MouseEventKind::Down(MouseButton::Left);
        if self.editor.is_editing()
            || mode == ViewMode::Text
            || (!down && kind != MouseEventKind::Up(MouseButton::Left))
        {
            return false;
        }
        let target = self.mouse_map.hit(cell).map(|hit| BlockClick {
            cell,
            body: self.mouse_map.body,
            offset: hit.offset,
            mode,
        });
        match (down, target) {
            (true, Some(target)) => self.mouse_map.block_clicks.press(target),
            (true, None) => self.mouse_map.reset_block_clicks(),
            (false, target) => {
                let target = target.filter(|target| target.offset == self.editor.cursor());
                return self.mouse_map.block_clicks.release(target, now);
            }
        }
        false
    }
}

#[cfg(test)]
#[test]
fn block_double_click_requires_two_matching_completed_clicks_in_time() {
    let target = BlockClick {
        cell: Position::new(20, 5),
        body: Rect::new(0, 1, 80, 23),
        offset: FileOffset::new(1),
        mode: ViewMode::Hex,
    };
    let another_frame = BlockClick {
        body: Rect::new(0, 1, 80, 24),
        ..target
    };
    let first = Instant::now();
    let mut clicks = BlockClicks::default();
    clicks.press(target);
    assert!(!clicks.release(Some(target), first));
    clicks.press(target);
    assert!(!clicks.release(Some(target), first + Duration::from_millis(501)));
    clicks.press(target);
    assert!(!clicks.release(Some(another_frame), first + Duration::from_millis(502)));
    clicks.press(target);
    clicks.press(target);
    assert!(!clicks.release(Some(target), first + Duration::from_millis(503)));
    clicks.press(target);
    assert!(clicks.release(Some(target), first + Duration::from_millis(504)));
    assert!(!clicks.release(Some(target), first + Duration::from_millis(505)));
}

impl MouseMap {
    pub(super) fn begin(&mut self, body: Rect) {
        self.body = body;
        self.scrollbar = false;
        self.covered_row = None;
        self.hits.clear();
        self.instructions.clear();
        self.function_bar = None;
    }

    pub(super) fn set_function_bar(
        &mut self,
        area: Rect,
        slots: FunctionSlots,
        labeled: [bool; 12],
    ) {
        self.function_bar = Some((area, slots, labeled));
    }

    fn function_key(&self, position: Position) -> Option<KeyCode> {
        let (area, slots, labeled) = self.function_bar?;
        if !area.contains(position) {
            return None;
        }
        let index = slots.at(position.x - area.x)?;
        labeled[index].then_some(KeyCode::F(index as u8 + 1))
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

    pub(super) fn reset_block_clicks(&mut self) {
        self.block_clicks = BlockClicks::default();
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
        if self.macro_replay.is_some() {
            return None;
        }
        self.mouse_at(event, Instant::now())
    }

    pub(super) fn mouse_at(&mut self, event: MouseEvent, now: Instant) -> Option<UiAction> {
        if !event.modifiers.is_empty()
            || !matches!(
                event.kind,
                MouseEventKind::Down(MouseButton::Left)
                    | MouseEventKind::Up(MouseButton::Left)
                    | MouseEventKind::Moved
            )
        {
            self.mouse_map.reset_block_clicks();
        }
        let position = Position::new(event.column, event.row);
        if self.screen_export.is_some()
            || self.save_display.is_some()
            || self.reopen_required
            || self.editor.is_searching()
            || self.editor.block_fill_position().is_some()
            || self.editor.block_transfer_position().is_some()
            || self.export_in_progress
            || self.import_in_progress
            || self.patch_export_in_progress
        {
            if event.kind != MouseEventKind::Moved {
                self.mouse_map.reset_block_clicks();
            }
            return None;
        }
        if self.dialog.is_some() {
            return self.dialog_mouse(event, now);
        }
        if !event.modifiers.is_empty() || !self.held_modifiers.is_empty() {
            return None;
        }
        if event.kind == MouseEventKind::Down(MouseButton::Left)
            && let Some(code) = self.mouse_map.function_key(position)
        {
            return Some(self.key(KeyEvent::new(code, KeyModifiers::NONE)));
        }
        if !self.mouse_map.accepts(position) {
            return None;
        }

        match event.kind {
            _ if self.track_block_click(event.kind, position, now) => {
                Some(self.key(KeyEvent::new(KeyCode::Char('*'), KeyModifiers::NONE)))
            }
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
        self.shortcut_pointer = ListPointer::default();
        if let Some(Dialog::PeChecksum(dialog)) = &mut self.dialog {
            dialog.pointer.reset();
        }
        if let Some(Dialog::Mode(picker)) = &mut self.dialog {
            picker.pointer = ListPointer::default();
        }
        if let Some(Dialog::Base(dialog)) = &mut self.dialog {
            dialog.pointer.reset();
        }
        if let Some(Dialog::TextEncoding(picker)) = &mut self.dialog {
            picker.clear_pointer();
        }
        if let Some(Dialog::Strings(browser)) = &mut self.dialog {
            browser.clear_pointer();
        }
        if let Some(Dialog::BlockWrite(dialog)) = &mut self.dialog {
            dialog.pointer = ListPointer::default();
        }
        if let Some(Dialog::Extensions(picker)) = &mut self.dialog {
            picker.clear_pointer();
        }
        if let Some(help) = self.active_help() {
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
        if matches!(
            self.dialog,
            Some(
                Dialog::KeyHints(_)
                    | Dialog::CommandIndex(_)
                    | Dialog::Macro(_)
                    | Dialog::License(_)
                    | Dialog::FileInformation(_)
            )
        ) {
            return matches!(
                self.shortcut_pointer.gesture(event, now),
                Some(ListGesture::Close)
            )
            .then(|| self.key(KeyEvent::new(KeyCode::Esc, KeyModifiers::NONE)));
        }
        if let Some(Dialog::PeChecksum(dialog)) = &mut self.dialog {
            return matches!(dialog.pointer.gesture(event, now), Some(ListGesture::Close))
                .then(|| self.key(KeyEvent::new(KeyCode::Esc, KeyModifiers::NONE)));
        }
        if matches!(self.dialog, Some(Dialog::Extensions(_))) {
            return self.extension_mouse(event, now);
        }
        if matches!(self.dialog, Some(Dialog::TextEncoding(_))) {
            return self.text_encoding_mouse(event, now);
        }
        if matches!(self.dialog, Some(Dialog::Strings(_))) {
            return self.strings_mouse(event, now);
        }
        if matches!(self.dialog, Some(Dialog::BlockWrite(_))) {
            return self.block_write_mouse(event, now);
        }
        if matches!(self.dialog, Some(Dialog::Base(_))) {
            return self.base_mouse(event, now);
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
            if self.editor.mode() == ViewMode::Hex {
                let step = self.page_step();
                self.show_hex_message = false;
                return self.dispatch(Command::Move(if forward { step } else { -step }));
            }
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
    column_step: Option<u16>,
    pressed: Option<(ListTarget, Position)>,
    clicked: Option<(usize, Position, std::time::Instant)>,
}

impl ListPointer {
    pub(super) fn frame(&mut self, mut rows: Rect, first: usize, count: usize, close: Rect) {
        rows.height = usize::from(rows.height).min(count.saturating_sub(first)) as u16;
        self.set_frame(rows, first, close, None);
    }

    pub(super) fn columns(&mut self, area: Rect, first: usize, close: Rect, step: u16) {
        self.set_frame(area, first, close, Some(step));
    }

    fn set_frame(&mut self, area: Rect, first: usize, close: Rect, column_step: Option<u16>) {
        if (area, first, close, column_step)
            != (self.rows, self.first, self.close, self.column_step)
        {
            self.reset();
        }
        (self.rows, self.first, self.close, self.column_step) = (area, first, close, column_step);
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
            let index = self
                .column_step
                .map_or(at.y - self.rows.y, |step| (at.x - self.rows.x) / step);
            Some(ListTarget::Row(self.first + usize::from(index)))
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
