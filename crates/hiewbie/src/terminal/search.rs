use super::modal_keys::{self, Binding};
use std::fmt::Write;
use std::sync::Arc;

use hiewbie_core::formats::FileRange;
use hiewbie_core::translation::TranslationTable;
use hiewbie_core::{
    ByteSource, Command, MAX_SEARCH_PATTERN_BYTES, SearchCase, SearchDirection, SearchProgress,
    SearchRepeat, SearchRequest, ViewMode,
};
use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

use super::field::{Field, HistoryMenu, check_paste};
use super::{Dialog, Ui, escaped_text, is_control_char, unsafe_terminal_character};

pub(super) const SEARCH_STEP_BYTES: usize = 64 * 1024;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum SearchField {
    Text,
    Hex,
}

pub(super) struct SearchDialog {
    pub(super) field: SearchField,
    pub(super) direction: SearchDirection,
    pub(super) scope: Option<FileRange>,
    input: Field<char>,
    translated: Option<Box<TranslatedSearch>>,
    pub(super) error: Option<String>,
    pub(super) help: Option<super::Help>,
    pub(super) history: Option<HistoryMenu>,
}

struct TranslatedSearch {
    table: TranslationTable,
    bytes: Field<u8>,
}

#[derive(Eq, PartialEq)]
pub(super) enum SearchQuery {
    Text(String),
    Hex(Vec<u8>),
    Mapped {
        bytes: Vec<u8>,
        case: Arc<[u8; 256]>,
    },
}

impl SearchQuery {
    pub(super) fn display(&self) -> String {
        match self {
            Self::Text(text) => format!("ASCII  {text}"),
            Self::Hex(bytes) => format!("Hex    {}", format_hex(bytes)),
            Self::Mapped { bytes, .. } => format!("Table  {}", format_hex(bytes)),
        }
    }
}

#[derive(Clone, Copy)]
pub(super) enum SearchFunction {
    Help,
    Direction,
    Area,
    LastHit,
}

impl SearchDialog {
    pub(super) fn functions(
        &self,
        has_block: bool,
        has_last_hit: bool,
    ) -> [Binding<SearchFunction>; 4] {
        use SearchFunction::*;

        [
            Binding::new(1, "Help", Help),
            Binding::new(2, "Direct", Direction).documented("Reverse the search direction"),
            Binding::new(4, "Area", Area)
                .documented("Switch between the file and a marked range")
                .disabled_if(
                    self.scope.is_none() && !has_block,
                    "Finish marking a block with * before selecting its area",
                ),
            Binding::new(5, "GoLast", LastHit)
                .documented("Jump to the most recent hit")
                .disabled_if(
                    !has_last_hit,
                    "No match recorded for the current document bytes",
                ),
        ]
    }

    fn request(&self) -> Result<(SearchRequest, SearchQuery), String> {
        let query = match (self.field, &self.translated) {
            (SearchField::Text, Some(input)) => SearchQuery::Mapped {
                bytes: input.bytes.values().to_vec(),
                case: input.table.search_case(),
            },
            (SearchField::Text, None) => SearchQuery::Text(self.input.text()),
            (SearchField::Hex, _) => SearchQuery::Hex(parse_hex_pattern(&self.input.text())?),
        };
        let mut request = match &query {
            SearchQuery::Text(text) => {
                SearchRequest::utf8(text.clone(), SearchCase::AsciiInsensitive)
            }
            SearchQuery::Hex(bytes) => SearchRequest::bytes(bytes.clone()),
            SearchQuery::Mapped { bytes, case } => {
                SearchRequest::mapped_bytes(bytes.clone(), Arc::clone(case))
            }
        }
        .map_err(|error| error.to_string())?;
        request.direction = self.direction;
        if let Some(scope) = self.scope {
            request.scope = Some(scope.offset..scope.end().map_err(|error| error.to_string())?);
        }
        Ok((request, query))
    }

    pub(super) fn input(&self) -> String {
        match (self.field, &self.translated) {
            (SearchField::Text, Some(input)) => input.display(input.bytes.values()),
            _ => self.input.text(),
        }
    }

    pub(super) fn caret(&self) -> usize {
        match (self.field, &self.translated) {
            (SearchField::Text, Some(input)) => input.bytes.caret(),
            _ => self.input.caret(),
        }
    }

    pub(super) fn has_caret(&self) -> bool {
        self.help.is_none() && self.history.is_none()
    }

    pub(super) fn alternate_input(&self) -> Result<String, String> {
        let value = self.input.text();
        match (self.field, &self.translated) {
            (SearchField::Text, Some(input)) => Ok(format_hex(input.bytes.values())),
            (SearchField::Text, None) => Ok(format_hex(value.as_bytes())),
            (SearchField::Hex, _) if value.is_empty() => Ok(String::new()),
            (SearchField::Hex, Some(input)) => Ok(input.display(&parse_hex_pattern(&value)?)),
            (SearchField::Hex, None) => {
                let text = String::from_utf8(parse_hex_pattern(&value)?)
                    .map_err(|_| "Hex query is not valid UTF-8; Ctrl+U clears it")?;
                if text.chars().any(char::is_control) {
                    return Err("Control bytes require the Hex field; Ctrl+U clears it".into());
                }
                Ok(text)
            }
        }
    }

    fn switch_field(&mut self) -> Result<(), String> {
        let display = self.alternate_input()?;
        match self.field {
            SearchField::Text => {
                let offset = match &mut self.translated {
                    Some(input) => {
                        let offset = input.bytes.caret();
                        input.bytes.reset(Vec::new(), 0);
                        offset
                    }
                    None => self.input.values()[..self.input.caret()]
                        .iter()
                        .map(|ch| ch.len_utf8())
                        .sum(),
                };
                self.input.reset(display.chars().collect(), offset * 3);
                self.field = SearchField::Hex;
            }
            SearchField::Hex => {
                let offset = self.input.values()[..self.input.caret()]
                    .iter()
                    .filter(|ch| ch.is_ascii_hexdigit())
                    .count()
                    / 2;
                if let Some(input) = &mut self.translated {
                    // Retain raw bytes for tables that display multiple bytes with one glyph.
                    let value = self.input.text();
                    let bytes = if value.is_empty() {
                        Vec::new()
                    } else {
                        parse_hex_pattern(&value)?
                    };
                    input.bytes.reset(bytes, offset);
                    self.input.reset(Vec::new(), 0);
                } else {
                    let caret = display
                        .char_indices()
                        .take_while(|&(byte, ch)| byte + ch.len_utf8() <= offset)
                        .count();
                    self.input.reset(display.chars().collect(), caret);
                }
                self.field = SearchField::Text;
            }
        }
        Ok(())
    }

    fn recall(&mut self, query: &SearchQuery) -> Result<(), &'static str> {
        match query {
            SearchQuery::Text(value) => {
                if self.translated.is_some() {
                    return Err("Switch to the same translation table to recall this input");
                }
                self.input.set(value.chars().collect());
                self.field = SearchField::Text;
            }
            SearchQuery::Hex(bytes) => {
                self.input.set(format_hex(bytes).chars().collect());
                self.field = SearchField::Hex;
            }
            SearchQuery::Mapped { bytes, case } => {
                let input = self
                    .translated
                    .as_mut()
                    .filter(|input| &input.table.search_case() == case)
                    .ok_or("Switch to the same translation table to recall this input")?;
                input.bytes.set(bytes.clone());
                self.input.reset(Vec::new(), 0);
                self.field = SearchField::Text;
            }
        }
        Ok(())
    }

    fn edits(&mut self, key: KeyEvent) -> bool {
        match (self.field, &mut self.translated) {
            (SearchField::Text, Some(input)) => input.bytes.edits(key),
            _ => self.input.edits(key),
        }
    }

    fn put(&mut self, text: &str) -> Result<(), &'static str> {
        match (self.field, &mut self.translated) {
            (SearchField::Text, Some(input)) => {
                let bytes = text
                    .chars()
                    .map(|character| {
                        input
                            .table
                            .encode(character)
                            .ok_or("Character is outside the PC console map; use Hex bytes")
                    })
                    .collect::<Result<Vec<_>, _>>()?;
                input.bytes.put(bytes, MAX_SEARCH_PATTERN_BYTES, |_| 1)
            }
            (SearchField::Text, None) => self.input.put_text(text, MAX_SEARCH_PATTERN_BYTES),
            (SearchField::Hex, _) => self.input.put_text(text, MAX_SEARCH_PATTERN_BYTES * 3),
        }
    }

    pub(super) fn paste_limit(&self) -> usize {
        match self.field {
            SearchField::Hex => MAX_SEARCH_PATTERN_BYTES * 3,
            SearchField::Text => MAX_SEARCH_PATTERN_BYTES,
        }
    }

    pub(super) fn paste(&mut self, data: Result<&str, &'static str>) {
        self.error = data
            .and_then(|text| {
                check_paste(text, self.paste_limit())?;
                if self.field == SearchField::Hex
                    && !text.chars().all(|ch| ch == ' ' || ch.is_ascii_hexdigit())
                {
                    return Err("Paste into Hex requires hexadecimal digits and spaces");
                }
                self.put(text)
            })
            .err()
            .map(str::to_owned);
    }
}

impl TranslatedSearch {
    fn display(&self, bytes: &[u8]) -> String {
        bytes.iter().map(|&byte| self.table.glyph(byte)).collect()
    }
}

fn format_hex(bytes: &[u8]) -> String {
    let mut hex = String::with_capacity(bytes.len() * 3);
    for byte in bytes {
        if !hex.is_empty() {
            hex.push(' ');
        }
        let _ = write!(hex, "{byte:02X}");
    }
    hex
}

impl<S: ByteSource> Ui<S> {
    pub(super) fn open_search_prompt(&mut self) {
        let (field, translated) = if self.editor.mode() == ViewMode::Text {
            let translated = self.text.encoding.active_table().cloned().map(|table| {
                Box::new(TranslatedSearch {
                    table,
                    bytes: Field::default(),
                })
            });
            (SearchField::Text, translated)
        } else {
            (SearchField::Hex, None)
        };
        self.dialog = Some(Dialog::Search(SearchDialog {
            field,
            direction: SearchDirection::Forward,
            scope: None,
            input: Field::default(),
            translated,
            error: None,
            help: None,
            history: None,
        }));
    }

    pub(super) fn search_key(&mut self, mut dialog: SearchDialog, key: KeyEvent) {
        let block = self
            .editor
            .block_selection()
            .filter(|block| !block.is_marking);
        let last_hit = self.editor.last_search_hit();
        let Some(key) = super::Help::route_key(&mut dialog.help, key) else {
            self.dialog = Some(Dialog::Search(dialog));
            return;
        };
        if dialog.history.is_some() {
            if let Some(query) = self.search_history.pick(&mut dialog.history, key) {
                dialog.error = dialog.recall(query).err().map(str::to_owned);
            }
        } else if is_control_char(key, 'c') || key.code == KeyCode::Esc && key.modifiers.is_empty()
        {
            self.hint("Search dialog canceled");
            return;
        } else if let Some(action) =
            modal_keys::action(&dialog.functions(block.is_some(), last_hit.is_some()), key)
        {
            match action {
                Ok(SearchFunction::Help) => {
                    dialog.help = Some(
                        super::Help::new(super::HelpTopic::Search)
                            .with_bindings(&dialog.functions(block.is_some(), last_hit.is_some())),
                    );
                }
                Ok(SearchFunction::Direction) => {
                    dialog.direction = match dialog.direction {
                        SearchDirection::Forward => SearchDirection::Backward,
                        SearchDirection::Backward => SearchDirection::Forward,
                    };
                }
                Ok(SearchFunction::Area) => {
                    if dialog.scope.take().is_none() {
                        dialog.scope = block.map(|block| block.range);
                    }
                    dialog.error = None;
                }
                Ok(SearchFunction::LastHit) => {
                    self.dispatch(Command::GotoLastSearchHit);
                    if let Some(offset) = last_hit {
                        self.notice(format!("Last match at {:016X}", offset.get()));
                    }
                    return;
                }
                Err(reason) => dialog.error = Some(reason.into()),
            }
        } else {
            match (key.code, key.modifiers) {
                (KeyCode::Enter, KeyModifiers::NONE) => match dialog.request() {
                    Ok((request, query)) => {
                        self.search_history.remember(query);
                        self.editor.start_search(request);
                        self.scan_position = None;
                        self.hint("Searching; Esc cancels");
                        return;
                    }
                    Err(error) => dialog.error = Some(escaped_text(&error)),
                },
                (KeyCode::Tab | KeyCode::Up | KeyCode::Down, KeyModifiers::NONE)
                | (KeyCode::BackTab, KeyModifiers::SHIFT) => {
                    dialog.error = dialog.switch_field().err();
                }
                (KeyCode::PageDown, KeyModifiers::NONE) => {
                    dialog.history = self.search_history.menu();
                }
                (KeyCode::Char(character), KeyModifiers::NONE | KeyModifiers::SHIFT)
                    if !unsafe_terminal_character(character) =>
                {
                    let mut utf8 = [0; 4];
                    dialog.error = dialog
                        .put(character.encode_utf8(&mut utf8))
                        .err()
                        .map(str::to_owned);
                }
                _ if dialog.edits(key) => dialog.error = None,
                _ => {}
            }
        }
        self.dialog = Some(Dialog::Search(dialog));
    }

    pub(super) fn repeat_search(&mut self) {
        match self.editor.repeat_search() {
            SearchRepeat::Started => {
                self.scan_position = None;
                self.hint("Searching; Esc cancels");
            }
            SearchRepeat::NoQuery => self.notice("No previous search; F7/Ctrl+F opens search"),
            SearchRepeat::Exhausted => {
                self.hint("No further match; search does not wrap");
                self.dialog = Some(Dialog::SearchNotice("Target not found"));
            }
        }
    }

    pub(super) fn cancel_active_search(&mut self, references: bool) {
        self.editor.cancel_search();
        self.scan_position = None;
        if !references || !self.return_from_string_reference() {
            self.hint("Search canceled; cursor unchanged");
            self.dialog = Some(Dialog::SearchNotice("Aborted by hacker"));
        }
    }

    #[cfg(test)]
    pub(super) fn advance_search(&mut self) {
        let references = self.editor.is_searching_references();
        let previous_mode = self.editor.mode();
        let result = self.editor.step_search(SEARCH_STEP_BYTES);
        self.report_search_progress(references, previous_mode, result.map_err(Into::into));
    }

    pub(super) fn report_search_progress(
        &mut self,
        references: bool,
        previous_mode: ViewMode,
        progress: Result<Option<SearchProgress>, hiewbie::file::SaveError>,
    ) {
        match progress {
            Ok(Some(SearchProgress::Pending { next })) => {
                self.scan_position = Some(next);
                self.hint(format!("Scanning {:016X}; Esc cancels", next.get()));
            }
            Ok(Some(SearchProgress::Found(offset))) if references => {
                if previous_mode == ViewMode::Hex {
                    self.top = offset.get();
                }
                self.hint(format!(
                    "Reference at {:016X}; Ctrl+F6 finds the next",
                    offset.get()
                ));
            }
            Ok(Some(SearchProgress::Found(offset))) => self.hint(format!(
                "Found at {:016X}; Shift+F7/Ctrl+R repeats",
                offset.get()
            )),
            Ok(Some(SearchProgress::NotFound)) => {
                self.hint("No match; search does not wrap");
                self.dialog = Some(if references {
                    self.scan_position = self.editor.reference_scan_position();
                    Dialog::ReferenceMiss
                } else {
                    Dialog::SearchNotice("Target not found")
                });
            }
            Ok(None) => {}
            Err(error) => {
                self.editor.cancel_search();
                self.notice(format!("Search stopped: {error}"));
            }
        }
    }
}

pub(super) fn parse_hex_pattern(input: &str) -> Result<Vec<u8>, String> {
    let mut bytes = Vec::new();
    let mut high = None;
    for character in input.chars() {
        if character.is_ascii_whitespace() {
            continue;
        }
        let Some(digit) = character.to_digit(16).filter(|_| character.is_ascii()) else {
            return Err("Use pairs of hexadecimal digits, optionally separated by spaces".into());
        };
        if let Some(first) = high.take() {
            if bytes.len() == MAX_SEARCH_PATTERN_BYTES {
                return Err(format!(
                    "Search pattern exceeds {MAX_SEARCH_PATTERN_BYTES} bytes"
                ));
            }
            bytes.push((first << 4) | digit as u8);
        } else {
            high = Some(digit as u8);
        }
    }
    if high.is_some() {
        return Err("A hex search requires two digits for every byte".into());
    }
    if bytes.is_empty() {
        return Err("Search pattern must not be empty".into());
    }
    Ok(bytes)
}
