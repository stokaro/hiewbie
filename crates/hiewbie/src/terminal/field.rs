//! Bounded prompt edits and in-session history. These keys never edit file bytes.

use std::borrow::Cow;
use std::cell::Cell;
use std::collections::VecDeque;
use std::sync::atomic::{AtomicUsize, Ordering::Relaxed};

use ratatui::Frame;
use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use ratatui::layout::{Margin, Rect};
use ratatui::style::Style;
use ratatui::text::Line;
use ratatui::widgets::Paragraph;

use hiewbie_core::calculator::result_entry;
use hiewbie_core::hex_text::{HexTextError, has_control_data};

use crate::settings::cursor::{CaretMode, LineEditMode};

use super::render::{FOCUSED_ROW, HEADER, dialog_surface, list_menu_surface, row};
use super::{escaped_text, is_control_char, unsafe_terminal_character};

const HISTORY_LIMIT: usize = 32;
pub(super) const COMMAND_ARGUMENT_LIMIT: usize = 32 * 1024;
const HISTORY_VISIBLE: usize = 7;
/// The digits of a Calculator result that `$` puts into Goto.
pub(super) const ADDRESS_DIGITS: usize = 16;

pub(super) fn normalize_numeric_paste(text: &str) -> Cow<'_, str> {
    let (sign, number) = match text.as_bytes().first() {
        Some(b'+' | b'-') => text.split_at(1),
        _ => ("", text),
    };
    if let Some(digits) = number
        .strip_prefix("0x")
        .or_else(|| number.strip_prefix("0X"))
        && !digits.is_empty()
        && digits.bytes().all(|byte| byte.is_ascii_hexdigit())
    {
        Cow::Owned(format!("{sign}{digits}"))
    } else {
        Cow::Borrowed(text)
    }
}

pub(super) fn toggles_insert(key: KeyEvent) -> bool {
    (key.code, key.modifiers) == (KeyCode::Insert, KeyModifiers::NONE) || is_control_char(key, 't')
}

thread_local! {
    /// The profile sets the mode once, before the interface thread opens its
    /// first field.
    static LINE_EDIT_MODE: Cell<LineEditMode> = const { Cell::new(LineEditMode::Overwrite) };
}

pub(super) fn set_line_edit_mode(mode: LineEditMode) {
    LINE_EDIT_MODE.set(mode);
}

/// Whether a field opens in insert mode.
pub(super) fn opens_inserting() -> bool {
    LINE_EDIT_MODE.get() == LineEditMode::Insert
}

#[derive(Clone)]
pub(super) struct Field<T> {
    values: Vec<T>,
    caret: usize,
    insert: bool,
    replace_on_input: bool,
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
            insert: opens_inserting(),
            replace_on_input: false,
        }
    }

    pub(super) fn caret_mode(&self) -> CaretMode {
        CaretMode::field(self.insert)
    }

    /// Go back to the mode in which a field opens. The text stays.
    pub(super) fn reopen(&mut self) {
        self.insert = opens_inserting();
        self.move_to_end();
    }

    pub(super) fn values(&self) -> &[T] {
        &self.values
    }

    pub(super) fn caret(&self) -> usize {
        self.caret
    }

    pub(super) fn move_to_end(&mut self) {
        self.move_caret(self.values.len());
    }

    pub(super) fn move_caret(&mut self, position: usize) {
        self.caret = position.min(self.values.len());
    }

    pub(super) fn set(&mut self, values: Vec<T>) {
        let end = values.len();
        self.reset(values, end);
    }

    pub(super) fn reset(&mut self, values: Vec<T>, caret: usize) {
        self.caret = caret.min(values.len());
        self.values = values;
        self.replace_on_input = false;
    }

    pub(super) fn replace_on_next_input(&mut self) {
        self.replace_on_input = !self.values.is_empty();
    }

    /// The next key edits the text, also when it is an offered entry.
    pub(super) fn keep_on_input(&mut self) {
        self.replace_on_input = false;
    }

    pub(super) fn replaces_on_input(&self) -> bool {
        self.replace_on_input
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
            _ if toggles_insert(key) => self.insert = !self.insert,
            (KeyCode::PageUp, KeyModifiers::NONE) => self.reset(Vec::new(), 0),
            (KeyCode::End, KeyModifiers::CONTROL)
            | (KeyCode::Char('x' | 'X'), KeyModifiers::ALT) => self.values.truncate(self.caret),
            _ if is_control_char(key, 'u') => self.reset(Vec::new(), 0),
            _ => return false,
        }
        self.replace_on_input = false;
        true
    }

    pub(super) fn put(
        &mut self,
        incoming: Vec<T>,
        limit: usize,
        size: impl Fn(&T) -> usize,
    ) -> Result<(), &'static str> {
        if incoming.is_empty() {
            return Ok(());
        }
        let replaced = if self.replace_on_input {
            0..self.values.len()
        } else if self.insert {
            self.caret..self.caret
        } else {
            self.caret
                ..self
                    .caret
                    .saturating_add(incoming.len())
                    .min(self.values.len())
        };
        let retained = self.values[..replaced.start]
            .iter()
            .chain(&self.values[replaced.end..])
            .map(&size)
            .sum::<usize>();
        if retained + incoming.iter().map(size).sum::<usize>() > limit {
            return Err("Input limit reached");
        }
        self.caret = replaced.start + incoming.len();
        self.values.splice(replaced, incoming);
        self.replace_on_input = false;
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

    /// Type `text` into an address entry, where each `$` puts in the last
    /// Calculator result with at least `digits` digits.
    pub(super) fn put_address(
        &mut self,
        text: &str,
        limit: usize,
        last: u64,
        digits: usize,
    ) -> Result<(), &'static str> {
        let mut parts = text.split('$');
        self.put_text(parts.next().unwrap_or_default(), limit)?;
        for part in parts {
            // The first key replaces the entry of the previous dialog.
            let entry = if self.replace_on_input {
                String::new()
            } else {
                self.text()
            };
            self.set(result_entry(&entry, last, digits).chars().collect());
            self.put_text(part, limit)?;
        }
        Ok(())
    }
}

#[derive(Clone, Copy)]
enum TextKind {
    Path,
    FileNumber,
    MacroName,
    CodePage,
    /// The decimal milliseconds of a macro slot.
    Delay,
    Integer,
    Filter,
    CommandFilter,
    CommandArguments,
    ExtensionArgument,
    Password,
    Highlight,
}

impl TextKind {
    fn capacity(self) -> usize {
        match self {
            Self::Path => 4096,
            Self::FileNumber => 64,
            Self::MacroName => hiewbie_core::CommandScript::MAX_NAME_BYTES,
            Self::CodePage => 5,
            Self::Delay => 10,
            Self::Integer => 32,
            Self::Filter => hiewbie_core::strings::MAX_STRING_FILTER_CHARS,
            Self::CommandFilter | Self::Highlight => 80,
            Self::CommandArguments => COMMAND_ARGUMENT_LIMIT,
            Self::ExtensionArgument => hiewbie_core::extensions::MAX_ARGUMENT_BYTES,
            Self::Password => 1024,
        }
    }

    fn size(self, ch: &char) -> usize {
        if matches!(self, Self::Filter) {
            1
        } else {
            ch.len_utf8()
        }
    }

    fn validate(self, text: &str) -> Result<(), &'static str> {
        match self {
            Self::FileNumber if !text.is_ascii() => Err("Use ASCII for offsets and lengths"),
            Self::CodePage if !text.bytes().all(|digit| digit.is_ascii_digit()) => {
                Err("Use decimal digits for CodePg")
            }
            Self::Delay if !text.bytes().all(|digit| digit.is_ascii_digit()) => {
                Err("Use decimal digits for the delay")
            }
            Self::Integer if !text.is_ascii() => Err("Use ASCII for the integer value"),
            _ => Ok(()),
        }
    }
}

/// Shared native text editing and history for dialog fields.
pub(super) struct TextField {
    input: Field<char>,
    history: Option<HistoryMenu>,
    kind: TextKind,
    replace_prefill: bool,
}

impl TextField {
    pub(super) fn path() -> Self {
        Self::new("", TextKind::Path)
    }

    pub(super) fn prefilled_path(path: &str) -> Result<Self, &'static str> {
        let mut field = Self::path();
        field.paste(Ok(path))?;
        field.replace_prefill = true;
        Ok(field)
    }

    /// Keeps a prefilled path, so that the next typed character extends it.
    pub(super) fn keep_prefill(&mut self) {
        self.replace_prefill = false;
    }

    pub(super) fn number() -> Self {
        Self::new("", TextKind::FileNumber)
    }

    /// The first typed character replaces the text of before, as in HIEW.
    pub(super) fn highlight(text: &str) -> Self {
        Self::new(text, TextKind::Highlight)
    }

    pub(super) fn password(text: &str) -> Self {
        Self::new(text, TextKind::Password)
    }

    pub(super) fn macro_name(name: &str) -> Self {
        Self::new(name, TextKind::MacroName)
    }

    pub(super) fn code_page(number: u16) -> Self {
        Self::new(&number.to_string(), TextKind::CodePage)
    }

    /// The first typed digit replaces the current delay, as in HIEW.
    pub(super) fn delay(milliseconds: u32) -> Self {
        Self::new(&milliseconds.to_string(), TextKind::Delay)
    }

    pub(super) fn integer(text: &str) -> Self {
        Self::new(text, TextKind::Integer)
    }

    /// Fixed-width value entry opens at the end of the selected number.
    /// The first digit replaces it. Subsequent digits overwrite in place.
    pub(super) fn fixed_integer(text: &str) -> Self {
        let mut field = Self::integer(text);
        field.input.move_to_end();
        field
    }

    pub(super) fn filter(text: &str) -> Self {
        Self::new(text, TextKind::Filter)
    }

    pub(super) fn command_filter() -> Self {
        Self::new("", TextKind::CommandFilter)
    }

    pub(super) fn command_arguments() -> Self {
        Self::new("{}", TextKind::CommandArguments)
    }

    /// The first typed character replaces `text`; a caret key keeps it.
    pub(super) fn extension_argument(text: &str) -> Self {
        Self::new(text, TextKind::ExtensionArgument)
    }

    fn new(text: &str, kind: TextKind) -> Self {
        let input = match kind {
            TextKind::Path | TextKind::FileNumber => Field::default(),
            TextKind::MacroName
            | TextKind::CommandFilter
            | TextKind::CommandArguments
            | TextKind::Filter
            | TextKind::CodePage
            | TextKind::Delay
            | TextKind::ExtensionArgument
            | TextKind::Highlight
            | TextKind::Password => Field::new(text.chars().collect()),
            TextKind::Integer => {
                let mut input = Field::default();
                input.reset(text.chars().collect(), 0);
                input
            }
        };
        Self {
            kind,
            input,
            history: None,
            replace_prefill: matches!(
                kind,
                TextKind::CodePage
                    | TextKind::Delay
                    | TextKind::Integer
                    | TextKind::ExtensionArgument
                    | TextKind::Highlight
            ),
        }
    }

    pub(super) fn limit(&self) -> usize {
        self.kind.capacity()
            * if matches!(self.kind, TextKind::Filter) {
                4
            } else {
                1
            }
    }

    pub(super) fn is_empty(&self) -> bool {
        self.input.values().is_empty()
    }

    pub(super) fn text(&self) -> String {
        self.input.text()
    }

    pub(super) fn caret_mode(&self) -> CaretMode {
        self.input.caret_mode()
    }

    pub(super) fn active_caret(&self) -> Option<usize> {
        (!self.browsing_history()).then_some(self.input.caret())
    }

    pub(super) fn browsing_history(&self) -> bool {
        self.history.is_some()
    }

    pub(super) fn history_key(&mut self, key: KeyEvent, history: &History<String>) -> bool {
        if self.browsing_history() {
            if let Some(value) = history.pick(&mut self.history, key) {
                self.input.set(value.chars().collect());
                self.replace_prefill = false;
            }
        } else if (key.code, key.modifiers) == (KeyCode::PageDown, KeyModifiers::NONE) {
            self.history = history.menu();
        } else {
            return false;
        }
        true
    }

    pub(super) fn edit(&mut self, key: KeyEvent) -> Result<bool, &'static str> {
        if self.replace_prefill
            && matches!(self.kind, TextKind::Integer)
            && key.modifiers.is_empty()
            && matches!(key.code, KeyCode::Backspace | KeyCode::Delete)
        {
            self.input.reset(Vec::new(), 0);
            self.replace_prefill = false;
            return Ok(true);
        }
        if self.input.edits(key) {
            self.replace_prefill = false;
            return Ok(true);
        }
        if let KeyCode::Char(ch) = key.code
            && matches!(key.modifiers, KeyModifiers::NONE | KeyModifiers::SHIFT)
            && !unsafe_terminal_character(ch)
        {
            let mut bytes = [0; 4];
            self.put(ch.encode_utf8(&mut bytes))?;
            return Ok(true);
        }
        Ok(false)
    }

    pub(super) fn paste(&mut self, data: Result<&str, &'static str>) -> Result<(), &'static str> {
        let text = data?;
        // Hiew 8.82 ignores the clipboard's 0x prefix in numeric value
        // entry. Paths, filters, and other text fields preserve their bytes.
        if matches!(self.kind, TextKind::Integer | TextKind::FileNumber) {
            check_paste(text, self.limit() + 2)?;
            let normalized = normalize_numeric_paste(text);
            check_paste(&normalized, self.limit())?;
            return self.put(&normalized);
        }
        check_paste(text, self.limit())?;
        self.put(text)
    }

    /// Paste into an address entry, where `$` is the last Calculator result.
    pub(super) fn paste_address(
        &mut self,
        data: Result<&str, &'static str>,
        last: u64,
    ) -> Result<(), &'static str> {
        let text = data?;
        if !text.contains('$') {
            return self.paste(Ok(text));
        }
        check_paste(text, self.limit())?;
        self.kind.validate(text)?;
        self.replace_prefill = false;
        self.input
            .put_address(text, self.limit(), last, ADDRESS_DIGITS)
    }

    /// Edit an address entry, where `$` is the last Calculator result.
    pub(super) fn edit_address(&mut self, key: KeyEvent, last: u64) -> Result<bool, &'static str> {
        if key.code == KeyCode::Char('$')
            && matches!(key.modifiers, KeyModifiers::NONE | KeyModifiers::SHIFT)
        {
            self.paste_address(Ok("$"), last).map(|()| true)
        } else {
            self.edit(key)
        }
    }

    fn put(&mut self, text: &str) -> Result<(), &'static str> {
        let kind = self.kind;
        kind.validate(text)?;
        if text.is_empty() {
            return Ok(());
        }
        let incoming: Vec<_> = text.chars().collect();
        if incoming.iter().map(|ch| kind.size(ch)).sum::<usize>() > kind.capacity() {
            return Err("Input limit reached");
        }
        if self.replace_prefill {
            self.input.reset(Vec::new(), 0);
            self.replace_prefill = false;
        }
        self.input
            .put(incoming, kind.capacity(), |ch| kind.size(ch))
    }

    pub(super) fn remember(&self, history: &mut History<String>) {
        if !self.is_empty() {
            history.remember(self.text());
        }
    }

    pub(super) fn render(&self, frame: &mut Frame<'_>, area: Rect, active: bool, patterned: bool) {
        self.render_text(frame, area, &self.text(), active, patterned);
    }

    /// Asterisks stand for the characters unless `shown` is set.
    pub(super) fn render_password(
        &self,
        frame: &mut Frame<'_>,
        area: Rect,
        active: bool,
        shown: bool,
    ) {
        let text = if shown {
            self.text()
        } else {
            "*".repeat(self.input.values().len())
        };
        self.render_text(frame, area, &text, active, true);
    }

    fn render_text(
        &self,
        frame: &mut Frame<'_>,
        area: Rect,
        text: &str,
        active: bool,
        patterned: bool,
    ) {
        use super::render::{ACTIVE_SEARCH_FIELD, PANEL, SELECTED, render_edit_field};
        let style = match (active, patterned) {
            (true, true) => ACTIVE_SEARCH_FIELD,
            (true, false) => SELECTED,
            (false, _) => PANEL,
        };
        render_edit_field(
            frame,
            area,
            text,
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

/// Room for `0x00, ` and a line break around each byte.
pub(super) const HEX_PASTE_WIDTH: usize = 8;

/// The bytes that a pasted text adds to a Hex field, as pairs of digits. Its
/// rows can have tabs and line breaks. `inside_byte` tells that the caret is
/// between two digits, where whole bytes would change the ones around them.
pub(super) fn pasted_hex<T>(
    text: &str,
    limit: usize,
    inside_byte: bool,
    parse: impl FnOnce(&str) -> Result<T, HexTextError>,
) -> Result<T, String> {
    if text.len() > limit {
        return Err("Paste exceeds the field limit".into());
    }
    if has_control_data(text) {
        return Err("Paste contains control characters".into());
    }
    if inside_byte {
        return Err("Nothing pasted: complete the byte before the caret first".into());
    }
    parse(text).map_err(|error| format!("Nothing pasted: {error}"))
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

    pub(super) fn iter(&self) -> impl DoubleEndedIterator<Item = &T> {
        self.0.iter()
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
        self.render_list(menu, frame, area, HistoryList::COMPACT, format);
    }

    /// Renders the menu with a given panel width and row layout. An empty
    /// history still draws its frame when the caller opened the menu.
    pub(super) fn render_list(
        &self,
        menu: &HistoryMenu,
        frame: &mut Frame<'_>,
        area: Rect,
        list: HistoryList,
        format: impl Fn(&T) -> String,
    ) {
        let cap = match &menu.pages {
            // HIEW 8.63 (FK-55) lists up to the screen height minus 8 rows.
            Some(_) => usize::from(area.height.saturating_sub(8)).max(1),
            None => HISTORY_VISIBLE,
        };
        let rows = self.0.len().min(cap);
        let surface = if list.anchored {
            list_menu_surface
        } else {
            dialog_surface
        };
        let body = surface(
            frame,
            area,
            list.width,
            rows as u16 + 4,
            Line::raw(" History ").centered(),
            HEADER,
        );
        let visible = usize::from(body.height);
        let first = match &menu.pages {
            Some(pages) => pages.show(menu.index, visible, self.0.len()),
            None => (menu.index + 1).saturating_sub(visible),
        };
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
                list.row
            };
            frame.render_widget(
                Paragraph::new(escaped_text(&format(value))).style(style),
                row(body, (position - first) as u16).inner(Margin::new(list.margin, 0)),
            );
        }
    }
}

/// Panel width and row style of a history menu.
#[derive(Clone, Copy)]
pub(super) struct HistoryList {
    pub(super) width: u16,
    pub(super) margin: u16,
    pub(super) row: Style,
    pub(super) anchored: bool,
}

impl HistoryList {
    const COMPACT: Self = Self {
        width: 34,
        margin: 0,
        row: HEADER,
        anchored: false,
    };
}

#[derive(Default)]
pub(super) struct HistoryMenu {
    index: usize,
    pages: Option<Pages>,
}

/// The window of a paged history list: its first row and the rows the last
/// frame showed, which Page Up and Page Down turn.
/// The frame records them, so they are atomics: the editor state is `Sync`.
#[derive(Default)]
struct Pages {
    top: AtomicUsize,
    rows: AtomicUsize,
}

impl Pages {
    /// Scroll only as far as the selection needs, and return the first row.
    fn show(&self, index: usize, rows: usize, len: usize) -> usize {
        let mut top = self.top.load(Relaxed).min(index);
        if index >= top + rows {
            top = index + 1 - rows;
        }
        let top = top.min(len.saturating_sub(rows));
        self.top.store(top, Relaxed);
        self.rows.store(rows, Relaxed);
        top
    }

    /// HIEW 8.63 (FK-55): Page Down shows the next page and selects its last
    /// row; Page Up shows the previous page and selects its first row.
    fn turn(&self, index: &mut usize, down: bool, len: usize) {
        let rows = self.rows.load(Relaxed).max(1);
        let top = if down {
            (self.top.load(Relaxed) + rows).min(len.saturating_sub(rows))
        } else {
            self.top.load(Relaxed).saturating_sub(rows)
        };
        self.top.store(top, Relaxed);
        *index = if down {
            (top + rows - 1).min(len.saturating_sub(1))
        } else {
            top
        };
    }
}

enum HistoryAction {
    Continue,
    Pick(usize),
    Cancel,
}

impl HistoryMenu {
    /// The Search pattern history, which pages as HIEW 8.63 does.
    pub(super) fn paged() -> Self {
        Self {
            index: 0,
            pages: Some(Pages::default()),
        }
    }

    fn apply(&mut self, key: KeyEvent, len: usize) -> HistoryAction {
        if is_control_char(key, 'c') {
            return HistoryAction::Cancel;
        }
        if key.modifiers.is_empty() {
            let last = len.saturating_sub(1);
            match key.code {
                KeyCode::Esc => return HistoryAction::Cancel,
                KeyCode::Enter => return HistoryAction::Pick(self.index),
                KeyCode::Up => self.index = self.index.saturating_sub(1),
                KeyCode::Down => self.index = (self.index + 1).min(last),
                KeyCode::Home => self.index = 0,
                KeyCode::End => self.index = last,
                KeyCode::PageUp | KeyCode::PageDown => {
                    let down = key.code == KeyCode::PageDown;
                    match &self.pages {
                        Some(pages) => pages.turn(&mut self.index, down, len),
                        None if down => self.index = (self.index + HISTORY_VISIBLE).min(last),
                        None => self.index = self.index.saturating_sub(HISTORY_VISIBLE),
                    }
                }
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
    fn prefilled_input_is_replaced_only_by_valid_entry() {
        let mut field = Field::new("41 ".chars().collect());
        field.replace_on_next_input();
        assert!(field.put_text("too long", 3).is_err());
        assert_eq!(field.text(), "41 ");
        assert!(field.put_text("", 3).is_ok());
        assert_eq!(field.text(), "41 ");
        assert!(field.put_text("42", 3).is_ok());
        assert_eq!(field.text(), "42");

        field.replace_on_next_input();
        assert!(field.edits(KeyEvent::new(KeyCode::Left, KeyModifiers::NONE)));
        assert!(field.put_text("3", 3).is_ok());
        assert_eq!(field.text(), "43");
    }

    #[test]
    fn numeric_clipboard_prefix_is_ignored_only_in_integer_fields() {
        let digits = "FFFFFFFFFFFFFFFFFFFFFFFFFFFFFFFF";
        let mut integer = TextField::integer("00");
        integer.paste(Ok(&format!("0x{digits}"))).unwrap();
        assert_eq!(integer.text(), digits);

        let mut negative = TextField::integer("00");
        negative.paste(Ok("-0X10")).unwrap();
        assert_eq!(negative.text(), "-10");

        let mut path = TextField::path();
        path.paste(Ok("0xDEADBEEF.bin")).unwrap();
        assert_eq!(path.text(), "0xDEADBEEF.bin");
        let mut filter = TextField::filter("");
        filter.paste(Ok("0xAB*")).unwrap();
        assert_eq!(filter.text(), "0xAB*");

        let mut malformed = TextField::integer("00");
        malformed.paste(Ok("0x12t")).unwrap();
        assert_eq!(malformed.text(), "0x12t");
        assert!(malformed.paste(Ok("0x12\n")).is_err());
        assert_eq!(malformed.text(), "0x12t");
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
