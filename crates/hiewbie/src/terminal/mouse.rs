//! Hit targets derived from the cells in the last frame.

use std::cell::Cell;
use std::ops::Range;
use std::time::{Duration, Instant};

use hiewbie_core::{ByteSource, FileOffset, RowKey, ViewMode, formats::FileRange};
use ratatui::crossterm::event::{
    Event, KeyCode, KeyEvent, KeyModifiers, MouseButton, MouseEvent, MouseEventKind,
};
use ratatui::layout::{Position, Rect};

use super::render::FunctionSlots;
use super::{Command, Dialog, EntryColumn, ModeChoice, SaveDisplay, Ui, UiAction};

thread_local! {
    /// The close box of the progress window on the screen, empty without one.
    /// A worker draws this window by itself, while the `Ui` is not at hand.
    static PROGRESS_CLOSE: Cell<Rect> = const { Cell::new(Rect::ZERO) };
}

pub(super) fn set_progress_close(close: Rect) {
    PROGRESS_CLOSE.set(close);
}

/// Turn a press on the close box of a progress window into Esc. It does not
/// wait for the release, because the window can end in between.
pub(super) fn progress_click(event: Event) -> Event {
    match event {
        Event::Mouse(mouse)
            if mouse.kind == MouseEventKind::Down(MouseButton::Left)
                && mouse.modifiers.is_empty()
                && PROGRESS_CLOSE
                    .get()
                    .contains(Position::new(mouse.column, mouse.row)) =>
        {
            Event::Key(KeyEvent::new(KeyCode::Esc, KeyModifiers::NONE))
        }
        event => event,
    }
}

#[derive(Default)]
pub(super) struct MouseMap {
    body: Rect,
    /// The column of the position bar, if the last frame has one.
    bar: Option<Rect>,
    /// The rows of the view under a message.
    covered: Range<u16>,
    hits: Vec<Hit>,
    instructions: Vec<FileOffset>,
    block_clicks: BlockClicks,
    function_bar: Option<(Rect, FunctionSlots, [bool; 12])>,
    function_press: Option<(Rect, KeyCode)>,
    viewport_drag: Option<(Rect, Position, ViewMode)>,
}

#[derive(Clone, Copy)]
pub(super) enum PercentBarAction {
    Start,
    PreviousPage,
    Byte(FileOffset),
    NextPage,
    End,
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
    dragged_to: Option<BlockClick>,
}

impl BlockClicks {
    fn press(&mut self, target: BlockClick) {
        self.dragged_to = None;
        if self.pressed.replace(target).is_some() {
            self.completed = None;
        }
    }

    fn drag(&mut self, target: Option<BlockClick>) {
        self.completed = None;
        self.dragged_to = target.filter(|end| {
            self.pressed
                .is_some_and(|start| start.body == end.body && start.mode == end.mode)
        });
        if self.dragged_to.is_none() {
            self.pressed = None;
        }
    }

    fn finish_drag(&mut self, target: Option<BlockClick>) -> Option<(BlockClick, BlockClick)> {
        let expected = self.dragged_to.take()?;
        let pressed = self.pressed.take()?;
        (target == Some(expected) && pressed.offset != expected.offset)
            .then_some((pressed, expected))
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
    fn block_pointer(
        &mut self,
        kind: MouseEventKind,
        cell: Position,
        now: Instant,
    ) -> Option<UiAction> {
        let mode = self.editor.mode();
        if self.editor.is_editing() || mode == ViewMode::Text {
            return None;
        }
        let target = self
            .mouse_map
            .accepts(cell)
            .then(|| self.mouse_map.hit(cell))
            .flatten()
            .map(|hit| BlockClick {
                cell,
                body: self.mouse_map.body,
                offset: hit.offset,
                mode,
            });
        match kind {
            MouseEventKind::Down(MouseButton::Left) => {
                if let Some(target) = target {
                    self.mouse_map.block_clicks.press(target);
                } else {
                    self.mouse_map.reset_gestures();
                }
            }
            MouseEventKind::Drag(MouseButton::Left) => self.mouse_map.block_clicks.drag(target),
            MouseEventKind::Up(MouseButton::Left) => {
                if let Some((anchor, edge)) = self.mouse_map.block_clicks.finish_drag(target) {
                    if self.mouse_map.hit(anchor.cell)?.offset != anchor.offset {
                        return None;
                    }
                    let range = FileRange {
                        offset: anchor.offset.min(edge.offset),
                        len: anchor
                            .offset
                            .get()
                            .abs_diff(edge.offset.get())
                            .checked_add(1)?,
                    };
                    self.select_hit(self.mouse_map.hit(cell)?, cell.x);
                    return Some(self.dispatch(Command::SelectFileBlock(range)));
                }
                let target = target.filter(|target| target.offset == self.editor.cursor());
                if self.mouse_map.block_clicks.release(target, now) {
                    return Some(self.key(KeyEvent::new(KeyCode::Char('*'), KeyModifiers::NONE)));
                }
            }
            _ => {}
        }
        None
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
        self.bar = None;
        self.covered = 0..0;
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

    fn function_key(&self, position: Position) -> Option<(Rect, KeyCode)> {
        let (area, slots, labeled) = self.function_bar?;
        if !area.contains(position) {
            return None;
        }
        let index = slots.at(position.x - area.x)?;
        labeled[index].then_some((area, KeyCode::F(index as u8 + 1)))
    }

    pub(super) fn record_position_bar(&mut self, bar: Rect) {
        self.bar = Some(bar);
    }

    fn percentbar_action(
        &self,
        position: Position,
        length: u64,
        mode: ViewMode,
    ) -> Option<PercentBarAction> {
        let track = super::hex_view::scrollbar_track(self.bar?);
        if length == 0 || position.x != track.x || self.covered.contains(&position.y) {
            return None;
        }
        if mode == ViewMode::Code {
            // Decode continues to place an arbitrary byte independently of
            // instruction alignment and the native Hex/Text page gestures.
            if !track.contains(position) {
                return None;
            }
            let row = u128::from(position.y - track.y);
            let last_row = u128::from(track.height.saturating_sub(1).max(1));
            let offset = row * u128::from(length - 1) / last_row;
            return Some(PercentBarAction::Byte(FileOffset::new(offset as u64)));
        }
        if track.contains(position) {
            let step = length / (u64::from(track.height) + 1);
            let row = u64::from(position.y - track.y) + 1;
            return Some(PercentBarAction::Byte(FileOffset::new(step * row)));
        }
        use PercentBarAction::*;
        if self.body.y.checked_sub(1) == Some(position.y) {
            Some(Start)
        } else if position.y == self.body.y {
            Some(PreviousPage)
        } else if self.body.bottom().checked_sub(2) == Some(position.y) {
            Some(NextPage)
        } else if self.body.bottom().checked_sub(1) == Some(position.y) {
            Some(End)
        } else {
            None
        }
    }

    pub(super) fn cover_rows(&mut self, rows: Range<u16>) {
        self.covered = rows;
    }

    pub(super) fn reset_gestures(&mut self) {
        self.block_clicks = BlockClicks::default();
        self.function_press = None;
        self.viewport_drag = None;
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

    /// The next or the preceding instruction, and how far `offset` is inside
    /// its own one.
    fn adjacent_instruction(&self, offset: FileOffset, forward: bool) -> Option<(FileOffset, u64)> {
        let next = self.instructions.partition_point(|start| *start <= offset);
        let index = if forward { next } else { next.checked_sub(2)? };
        let target = *self.instructions.get(index)?;
        let start = next
            .checked_sub(1)
            .map_or(offset, |index| self.instructions[index]);
        Some((target, offset.get() - start.get()))
    }

    fn accepts(&self, position: Position) -> bool {
        self.body.contains(position) && !self.covered.contains(&position.y)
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
        if self.macro_replay.is_some()
            || self.text_index_seek().is_some()
            || self.replacing_matches()
        {
            return None;
        }
        if self.message_window.is_some() {
            return self.message_window_mouse(event, Instant::now());
        }
        self.mouse_at(event, Instant::now())
    }

    pub(super) fn mouse_at(&mut self, event: MouseEvent, now: Instant) -> Option<UiAction> {
        let viewport_drag = event.modifiers == KeyModifiers::CONTROL
            && matches!(
                event.kind,
                MouseEventKind::Down(MouseButton::Left)
                    | MouseEventKind::Drag(MouseButton::Left)
                    | MouseEventKind::Up(MouseButton::Left)
            );
        if viewport_drag {
            self.mouse_map.block_clicks = BlockClicks::default();
            self.mouse_map.function_press = None;
        } else {
            self.mouse_map.viewport_drag = None;
        }
        if !viewport_drag
            && (!event.modifiers.is_empty()
                || !matches!(
                    event.kind,
                    MouseEventKind::Down(MouseButton::Left)
                        | MouseEventKind::Up(MouseButton::Left)
                        | MouseEventKind::Drag(MouseButton::Left)
                        | MouseEventKind::Moved
                ))
        {
            self.mouse_map.reset_gestures();
        }
        if matches!(event.kind, MouseEventKind::Drag(_) | MouseEventKind::Moved) {
            self.mouse_map.function_press = None;
        }
        if event.kind == MouseEventKind::Moved {
            self.mouse_map.block_clicks.pressed = None;
            self.mouse_map.block_clicks.dragged_to = None;
        }
        let position = Position::new(event.column, event.row);
        if self.screen_export.is_none()
            && matches!(self.save_display, Some(SaveDisplay::Unfinished(_)))
        {
            self.mouse_map.reset_gestures();
            return self.unfinished_mouse(event, now);
        }
        if let Some(prompt) = &mut self.screen_export
            && prompt.mouse(event)
        {
            self.mouse_map.reset_gestures();
            return Some(UiAction::Continue);
        }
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
                self.mouse_map.reset_gestures();
            }
            return None;
        }
        if self.dialog.is_some() {
            self.mouse_map.reset_gestures();
            return self.dialog_mouse(event, now);
        }
        if let Some(action) = self.resident_mouse(event, now) {
            self.mouse_map.reset_gestures();
            return Some(action);
        }
        if viewport_drag && (self.held_modifiers - KeyModifiers::CONTROL).is_empty() {
            return self.drag_viewport(event.kind, position);
        }
        if !event.modifiers.is_empty() || !self.held_modifiers.is_empty() {
            return None;
        }
        match event.kind {
            MouseEventKind::Down(MouseButton::Left) => {
                self.mouse_map.function_press = self.mouse_map.function_key(position);
                if self.mouse_map.function_press.is_some() {
                    self.mouse_map.block_clicks = BlockClicks::default();
                    return Some(UiAction::Continue);
                }
            }
            MouseEventKind::Up(MouseButton::Left) => {
                if let Some((area, code)) = self.mouse_map.function_press.take() {
                    return (self.mouse_map.function_key(position) == Some((area, code)))
                        .then(|| self.key(KeyEvent::new(code, KeyModifiers::NONE)));
                }
            }
            _ => {}
        }
        if let Some(action) = self.block_pointer(event.kind, position, now) {
            return Some(action);
        }
        if !self.editor.is_editing()
            && let Some(action) = self.mouse_map.percentbar_action(
                position,
                self.editor.document().len(),
                self.editor.mode(),
            )
        {
            match event.kind {
                MouseEventKind::Down(MouseButton::Left) => return self.navigate_percentbar(action),
                MouseEventKind::Down(MouseButton::Middle) => {
                    return Some(self.key(KeyEvent::new(KeyCode::Backspace, KeyModifiers::NONE)));
                }
                _ => {}
            }
        }
        if !self.mouse_map.accepts(position) {
            return None;
        }

        match event.kind {
            MouseEventKind::Down(MouseButton::Left) => {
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

    fn navigate_percentbar(&mut self, action: PercentBarAction) -> Option<UiAction> {
        self.show_hex_message = false;
        self.capture_navigation_viewport();
        let mode = self.editor.mode();
        let result = match mode {
            ViewMode::Hex => {
                let (offset, origin) = self.hex_percentbar_position(action);
                if offset == self.editor.cursor() && origin == self.top {
                    return None;
                }
                let result = self.dispatch_checked(Command::GotoFileTarget(offset));
                if result.is_ok() {
                    self.top = origin;
                    self.hex_unaligned = false;
                }
                result
            }
            ViewMode::Text => {
                let offset = match self.text_percentbar_target(action) {
                    Ok(offset) if offset == self.editor.cursor() => return None,
                    Ok(offset) => offset,
                    Err(error) => {
                        self.notice(format!("Cannot read navigation context: {error}"));
                        return Some(UiAction::Continue);
                    }
                };
                self.dispatch_checked(Command::GotoFileTarget(offset))
            }
            ViewMode::Code => {
                let PercentBarAction::Byte(offset) = action else {
                    return None;
                };
                if offset == self.editor.cursor() {
                    return None;
                }
                self.dispatch_checked(Command::GotoFileTarget(offset))
            }
        };
        Some(match result {
            Ok(action) => action,
            Err(error) => {
                self.notice(error.to_string());
                UiAction::Continue
            }
        })
    }

    fn drag_viewport(&mut self, kind: MouseEventKind, at: Position) -> Option<UiAction> {
        let origin = self.mouse_map.viewport_drag.take();
        if self.editor.is_editing() || !self.mouse_map.accepts(at) {
            return None;
        }
        let mode = self.editor.mode();
        let body = self.mouse_map.body;
        match kind {
            MouseEventKind::Down(MouseButton::Left) if self.mouse_map.hit(at).is_some() => {
                self.mouse_map.viewport_drag = Some((body, at, mode));
                Some(UiAction::Continue)
            }
            MouseEventKind::Drag(MouseButton::Left) => {
                let (previous_body, previous, previous_mode) = origin?;
                if previous_body != body || previous_mode != mode {
                    return None;
                }
                self.mouse_map.viewport_drag = Some((body, at, mode));
                if at.y != previous.y {
                    let action = self.pointer_scroll(body.x.saturating_add(1), at.y < previous.y);
                    self.mouse_map.viewport_drag = Some((body, at, mode));
                    return Some(action);
                }
                if at.x == previous.x {
                    return None;
                }
                let key = if at.x < previous.x {
                    KeyCode::Right
                } else {
                    KeyCode::Left
                };
                match mode {
                    ViewMode::Hex => Some(self.shift_hex_view(key)),
                    ViewMode::Text if self.text_navigation() => Some(self.shift_text_view(key)),
                    _ => None,
                }
            }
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
        if let Some(Dialog::AddressMap(picker)) = &mut self.dialog {
            picker.pointer = ListPointer::default();
        }
        if let Some(Dialog::CursorOffsets(dialog)) = &mut self.dialog {
            dialog.pointer.reset();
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

    /// The close box and the wheel of the question about an earlier edit.
    fn unfinished_mouse(&mut self, event: MouseEvent, now: std::time::Instant) -> Option<UiAction> {
        let code = if let Some(help) = self.active_help() {
            if !help.mouse(event, now)? {
                return Some(UiAction::Continue);
            }
            KeyCode::Esc
        } else {
            match self.shortcut_pointer.gesture(event, now)? {
                ListGesture::Close => KeyCode::Esc,
                ListGesture::Scroll(true) => KeyCode::Down,
                ListGesture::Scroll(false) => KeyCode::Up,
                ListGesture::Select(_) | ListGesture::Activate(_) => return None,
            }
        };
        Some(self.key(KeyEvent::new(code, KeyModifiers::NONE)))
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
                    | Dialog::CodeRow(_)
                    | Dialog::Input(_)
                    | Dialog::TextPatch(_)
                    | Dialog::Annotations(_)
                    | Dialog::Resize(_)
                    | Dialog::Integer(_)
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
        if let Some(Dialog::InstructionRelocations(panel)) = &mut self.dialog {
            let code = match self.shortcut_pointer.gesture(event, now)? {
                ListGesture::Select(row) => {
                    panel.select(row);
                    return Some(UiAction::Continue);
                }
                ListGesture::Activate(row) => {
                    panel.select(row);
                    KeyCode::Enter
                }
                ListGesture::Scroll(true) => KeyCode::Down,
                ListGesture::Scroll(false) => KeyCode::Up,
                ListGesture::Close => KeyCode::Esc,
            };
            return Some(self.key(KeyEvent::new(code, KeyModifiers::NONE)));
        }
        if matches!(self.dialog, Some(Dialog::Screen(_))) {
            let gesture = self.shortcut_pointer.gesture(event, now)?;
            return self.screen_mouse(gesture);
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
        if matches!(self.dialog, Some(Dialog::CursorOffsets(_))) {
            return self.cursor_offset_mouse(event, now);
        }
        if matches!(self.dialog, Some(Dialog::Base(_))) {
            return self.base_mouse(event, now);
        }
        if matches!(self.dialog, Some(Dialog::AddressMap(_))) {
            return self.address_map_mouse(event, now);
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
        if self.mouse_map.bar.is_some_and(|bar| column == bar.x) {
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
        if let Some((target, inside)) = self
            .mouse_map
            .adjacent_instruction(self.editor.cursor(), forward)
        {
            self.show_hex_message = false;
            let (key, rows) = if forward {
                (RowKey::Down, 1)
            } else {
                (RowKey::Up, -1)
            };
            let result = self.go_to_code_row(key, target, inside, rows);
            return self.report(result);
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
            self.goto_on_screen(hit.offset);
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

/// Bind the topmost window after drawing its parents. Installing a hidden
/// parent's geometry even briefly would cancel a click during a repaint.
#[derive(Default)]
pub(super) struct ListFrame {
    close: Rect,
    rows: Rect,
    visible: Range<usize>,
}

impl ListFrame {
    pub(super) fn close(close: Rect) -> Self {
        Self {
            close,
            ..Self::default()
        }
    }

    pub(super) fn list(close: Rect, rows: Rect, visible: Range<usize>) -> Self {
        Self {
            close,
            rows,
            visible,
        }
    }

    pub(super) fn bind(self, pointer: &mut ListPointer) {
        pointer.frame(self.rows, self.visible.start, self.visible.end, self.close);
    }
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

    /// Columns between the left edge of the list and the pointer.
    pub(super) fn column(&self, event: MouseEvent) -> u16 {
        event.column.saturating_sub(self.rows.x)
    }

    /// Whether an event belongs to this list even when it does not complete a
    /// gesture. In particular, a single button release must not fall through
    /// to the document behind an adjacent resident view.
    pub(super) fn contains(&self, event: MouseEvent) -> bool {
        self.rows.contains(Position::new(event.column, event.row))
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
