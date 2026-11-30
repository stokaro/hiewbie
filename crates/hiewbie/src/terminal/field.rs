//! Bounded prompt edits and in-session history. These keys never edit file bytes.

use std::collections::VecDeque;

use ratatui::Frame;
use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use ratatui::layout::Rect;
use ratatui::text::Line;
use ratatui::widgets::Paragraph;

use super::render::{FOCUSED_ROW, HEADER, dialog_surface, row};
use super::{escaped_text, is_control_char, unsafe_terminal_character};

const HISTORY_LIMIT: usize = 32;
const HISTORY_VISIBLE: usize = 7;

#[derive(Clone)]
pub(super) struct Field<T> {
    values: Vec<T>,
    caret: usize,
    insert: bool,
}

impl<T> Default for Field<T> {
    fn default() -> Self {
        Self::new(Vec::new())
    }
}

impl<T> Field<T> {
    pub(super) fn new(values: Vec<T>) -> Self {
        Self {
            caret: values.len(),
            values,
            insert: false,
        }
    }

    pub(super) fn inserting(values: Vec<T>) -> Self {
        Self {
            insert: true,
            ..Self::new(values)
        }
    }

    pub(super) fn values(&self) -> &[T] {
        &self.values
    }

    pub(super) fn caret(&self) -> usize {
        self.caret
    }

    pub(super) fn move_to_end(&mut self) {
        self.caret = self.values.len();
    }

    pub(super) fn set(&mut self, values: Vec<T>) {
        self.caret = values.len();
        self.values = values;
    }

    pub(super) fn reset(&mut self, values: Vec<T>, caret: usize) {
        self.caret = caret.min(values.len());
        self.values = values;
    }

    pub(super) fn edits(&mut self, key: KeyEvent) -> bool {
        match (key.code, key.modifiers) {
            (KeyCode::Home, KeyModifiers::NONE) => self.caret = 0,
            (KeyCode::End, KeyModifiers::NONE) => self.move_to_end(),
            (KeyCode::Left, KeyModifiers::NONE) => self.caret = self.caret.saturating_sub(1),
            (KeyCode::Right, KeyModifiers::NONE) => {
                self.caret = (self.caret + 1).min(self.values.len());
            }
            (KeyCode::Backspace, KeyModifiers::NONE) => {
                if self.caret > 0 {
                    self.caret -= 1;
                    self.values.remove(self.caret);
                }
            }
            (KeyCode::Delete, KeyModifiers::NONE) => {
                if self.caret < self.values.len() {
                    self.values.remove(self.caret);
                }
            }
            (KeyCode::Insert, KeyModifiers::NONE) => self.insert = !self.insert,
            (KeyCode::PageUp, KeyModifiers::NONE) => self.reset(Vec::new(), 0),
            (KeyCode::End, KeyModifiers::CONTROL)
            | (KeyCode::Char('x' | 'X'), KeyModifiers::ALT) => self.values.truncate(self.caret),
            _ if is_control_char(key, 'u') => self.reset(Vec::new(), 0),
            _ => return false,
        }
        true
    }

    pub(super) fn put(
        &mut self,
        incoming: Vec<T>,
        limit: usize,
        size: impl Fn(&T) -> usize,
    ) -> Result<(), &'static str> {
        let end = if self.insert {
            self.caret
        } else {
            self.caret
                .saturating_add(incoming.len())
                .min(self.values.len())
        };
        let retained = self.values[..self.caret]
            .iter()
            .chain(&self.values[end..])
            .map(&size)
            .sum::<usize>();
        if retained + incoming.iter().map(size).sum::<usize>() > limit {
            return Err("Input limit reached");
        }
        let next = self.caret + incoming.len();
        self.values.splice(self.caret..end, incoming);
        self.caret = next;
        Ok(())
    }
}

impl Field<char> {
    pub(super) fn text(&self) -> String {
        self.values.iter().collect()
    }

    pub(super) fn put_text(&mut self, input: &str, limit: usize) -> Result<(), &'static str> {
        self.put(input.chars().collect(), limit, |ch| ch.len_utf8())
    }

    pub(super) fn type_char(&mut self, character: char, limit: usize) -> Result<(), &'static str> {
        self.put(vec![character], limit, |ch| ch.len_utf8())
    }
}

const FILE_PATH_LIMIT: usize = 4096;
const FILE_NUMBER_LIMIT: usize = 64;

/// One path or numeric field within a native file dialog.
pub(super) struct FileField {
    input: Field<char>,
    history: Option<HistoryMenu>,
    numeric: bool,
}

impl FileField {
    pub(super) fn path() -> Self {
        Self {
            input: Field::default(),
            history: None,
            numeric: false,
        }
    }

    pub(super) fn number() -> Self {
        Self {
            numeric: true,
            ..Self::path()
        }
    }

    pub(super) fn limit(&self) -> usize {
        if self.numeric {
            FILE_NUMBER_LIMIT
        } else {
            FILE_PATH_LIMIT
        }
    }

    pub(super) fn is_empty(&self) -> bool {
        self.input.values().is_empty()
    }

    pub(super) fn text(&self) -> String {
        self.input.text()
    }

    pub(super) fn browsing_history(&self) -> bool {
        self.history.is_some()
    }

    pub(super) fn history_key(&mut self, key: KeyEvent, history: &History<String>) -> bool {
        if self.browsing_history() {
            if let Some(value) = history.pick(&mut self.history, key) {
                self.input.set(value.chars().collect());
            }
        } else if (key.code, key.modifiers) == (KeyCode::PageDown, KeyModifiers::NONE) {
            self.history = history.menu();
        } else {
            return false;
        }
        true
    }

    pub(super) fn edit(&mut self, key: KeyEvent) -> Result<bool, &'static str> {
        if self.input.edits(key) {
            return Ok(true);
        }
        if let KeyCode::Char(ch) = key.code
            && matches!(key.modifiers, KeyModifiers::NONE | KeyModifiers::SHIFT)
            && !unsafe_terminal_character(ch)
        {
            if self.numeric && !ch.is_ascii() {
                return Err("Use ASCII for offsets and lengths");
            }
            self.input.type_char(ch, self.limit())?;
            return Ok(true);
        }
        Ok(false)
    }

    pub(super) fn paste(&mut self, data: Result<&str, &'static str>) -> Result<(), &'static str> {
        let text = data?;
        check_paste(text, self.limit())?;
        if self.numeric && !text.is_ascii() {
            return Err("Use ASCII for offsets and lengths");
        }
        self.input.put_text(text, self.limit())
    }

    pub(super) fn remember(&self, history: &mut History<String>) {
        if !self.is_empty() {
            history.remember(self.text());
        }
    }

    pub(super) fn render(&self, frame: &mut Frame<'_>, area: Rect, active: bool, patterned: bool) {
        use super::render::{ACTIVE_SEARCH_FIELD, PANEL, SELECTED, render_edit_field};
        let style = match (active, patterned) {
            (true, true) => ACTIVE_SEARCH_FIELD,
            (true, false) => SELECTED,
            (false, _) => PANEL,
        };
        render_edit_field(
            frame,
            area,
            &self.text(),
            (active && !self.browsing_history()).then_some(self.input.caret()),
            style,
            patterned,
        );
    }

    pub(super) fn render_history(
        &self,
        frame: &mut Frame<'_>,
        area: Rect,
        history: &History<String>,
    ) {
        if let Some(menu) = &self.history {
            history.render(menu, frame, area, String::clone);
        }
    }
}

pub(super) fn check_paste(input: &str, limit: usize) -> Result<(), &'static str> {
    if input.len() > limit {
        Err("Paste exceeds the field limit")
    } else if input.chars().any(unsafe_terminal_character) {
        Err("Paste contains control characters")
    } else {
        Ok(())
    }
}

pub(super) struct History<T>(VecDeque<T>);

impl<T> Default for History<T> {
    fn default() -> Self {
        Self(VecDeque::new())
    }
}

impl<T: PartialEq> History<T> {
    pub(super) fn remember(&mut self, value: T) {
        if let Some(index) = self.0.iter().position(|item| *item == value) {
            self.0.remove(index);
        }
        self.0.push_front(value);
        self.0.truncate(HISTORY_LIMIT);
    }

    pub(super) fn latest(&self) -> Option<&T> {
        self.0.front()
    }

    pub(super) fn menu(&self) -> Option<HistoryMenu> {
        (!self.0.is_empty()).then_some(HistoryMenu::default())
    }

    pub(super) fn entry(&self, index: usize) -> Option<&T> {
        self.0.get(index)
    }

    pub(super) fn pick(&self, menu: &mut Option<HistoryMenu>, key: KeyEvent) -> Option<&T> {
        let action = menu.as_mut()?.apply(key, self.0.len());
        match action {
            HistoryAction::Continue => None,
            HistoryAction::Cancel => {
                *menu = None;
                None
            }
            HistoryAction::Pick(index) => {
                *menu = None;
                self.entry(index)
            }
        }
    }

    pub(super) fn render(
        &self,
        menu: &HistoryMenu,
        frame: &mut Frame<'_>,
        area: Rect,
        format: impl Fn(&T) -> String,
    ) {
        let rows = self.0.len().min(HISTORY_VISIBLE);
        let body = dialog_surface(
            frame,
            area,
            34,
            rows as u16 + 4,
            Line::raw(" History ").centered(),
            HEADER,
        );
        let first = (menu.index + 1).saturating_sub(usize::from(body.height));
        for (position, value) in self
            .0
            .iter()
            .enumerate()
            .skip(first)
            .take(usize::from(body.height))
        {
            let style = if position == menu.index {
                FOCUSED_ROW
            } else {
                HEADER
            };
            frame.render_widget(
                Paragraph::new(escaped_text(&format(value))).style(style),
                row(body, (position - first) as u16),
            );
        }
    }
}

#[derive(Default)]
pub(super) struct HistoryMenu {
    index: usize,
}

enum HistoryAction {
    Continue,
    Pick(usize),
    Cancel,
}

impl HistoryMenu {
    fn apply(&mut self, key: KeyEvent, len: usize) -> HistoryAction {
        if is_control_char(key, 'c') {
            return HistoryAction::Cancel;
        }
        if key.modifiers.is_empty() {
            match key.code {
                KeyCode::Esc => return HistoryAction::Cancel,
                KeyCode::Enter => return HistoryAction::Pick(self.index),
                KeyCode::Up => self.index = self.index.saturating_sub(1),
                KeyCode::Down => self.index = (self.index + 1).min(len - 1),
                KeyCode::Home => self.index = 0,
                KeyCode::End => self.index = len - 1,
                KeyCode::PageUp => self.index = self.index.saturating_sub(HISTORY_VISIBLE),
                KeyCode::PageDown => self.index = (self.index + HISTORY_VISIBLE).min(len - 1),
                _ => {}
            }
        }
        HistoryAction::Continue
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn edits_and_paste_respect_character_boundaries_and_limits() {
        let mut field = Field::new("a界b".chars().collect());
        for _ in 0..2 {
            field.edits(KeyEvent::new(KeyCode::Left, KeyModifiers::NONE));
        }
        assert!(field.put_text("é", 4).is_ok());
        assert_eq!(field.text(), "aéb");
        field.edits(KeyEvent::new(KeyCode::Insert, KeyModifiers::NONE));
        assert!(field.put_text("界", 4).is_err());
        assert_eq!(field.text(), "aéb");
        assert_eq!(field.caret(), 2);
        assert!(check_paste("a\u{1b}[21~\rb", 64).is_err());
        assert!(check_paste("abc", 2).is_err());
    }

    #[test]
    fn history_is_bounded_and_deduplicated_in_recency_order() {
        let mut history = History::default();
        for number in 0..40 {
            history.remember(number);
        }
        history.remember(8);
        assert_eq!(history.entry(0), Some(&8));
        assert_eq!(history.entry(1), Some(&39));
        assert_eq!(history.entry(31), Some(&9));
        assert_eq!(history.entry(32), None);
        let mut menu = history.menu();
        history.pick(&mut menu, KeyEvent::new(KeyCode::Down, KeyModifiers::NONE));
        assert_eq!(
            history.pick(&mut menu, KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE)),
            Some(&39)
        );
        assert!(menu.is_none());
    }
}
