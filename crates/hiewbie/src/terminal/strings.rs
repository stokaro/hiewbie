use hiewbie::file::TextExportDestination;
use hiewbie_core::instructions::DecodeMode;
use hiewbie_core::strings::{
    HiewStringType, MIN_STRING_CHARS, StringEncoding, StringPolicy, StringProgress, StringRequest,
    StringScan, StringScope,
};
use hiewbie_core::{ByteSource, Command, Effect, FileOffset, ViewMode};
use ratatui::Frame;
use ratatui::crossterm::event::{KeyEventKind, MouseEvent};
use ratatui::layout::Rect;
use ratatui::style::Color;
use ratatui::text::Line;
use ratatui::widgets::Paragraph;

use super::field::{History, TextField};
use super::modal_keys::{self, Bar, Binding};
use super::mouse::{ListGesture, ListPointer};
use super::render::{FOCUSED_ROW, HEADER, PANEL, centered_table, dialog_surface_layout, row};
use super::{
    Dialog, Help, HelpTopic, KeyCode, KeyEvent, KeyModifiers, Ui, UiAction, escaped_text,
    is_control_char,
};
use crate::settings::cursor::CaretMode;

pub(super) const STEP_BYTES: usize = 32 * 1024;
const OPTIONS: [StringScope; 3] = [
    StringScope::File,
    StringScope::Selection,
    StringScope::Image,
];

enum Pane {
    List,
    Type(StringRequest),
    Filter(TextField),
    Goto(TextField),
    Store(TextField, Option<Box<TextExportDestination>>),
}

#[derive(Clone, Copy)]
enum ListCommand {
    Help,
    Offset,
    Reread,
    Goto,
    Type,
    TypeOptions,
    Filter,
    Store,
}

const LIST_BINDINGS: &[Binding<ListCommand>] = &[
    Binding::help_key(ListCommand::Help),
    Binding::new(2, "Offset", ListCommand::Offset).documented("Toggle file offsets"),
    Binding::new(4, "ReRead", ListCommand::Reread).documented("Collect again from the beginning"),
    Binding::new(5, "Goto", ListCommand::Goto)
        .documented("Go to an address and return to this list with Backspace"),
    Binding::new(6, "Type", ListCommand::Type)
        .documented("Cycle HIEW collection types or choose an explicit encoding"),
    Binding::new(6, "Options", ListCommand::TypeOptions)
        .modified(KeyModifiers::SHIFT)
        .documented("Choose encoding, scope, or printable policy"),
    Binding::new(9, "Filter", ListCommand::Filter)
        .documented("Use a case-sensitive * and ? filter"),
    Binding::new(10, "Store", ListCommand::Store)
        .documented("Save the complete filtered string list to a file"),
];

const FIELD_HELP_BINDINGS: &[Binding<ListCommand>] = &[Binding::help_key(ListCommand::Help)];

pub(super) struct StringBrowser {
    request: StringRequest,
    encodings: Vec<StringEncoding>,
    pane: Pane,
    selected: usize,
    first: usize,
    rows: usize,
    offsets: bool,
    error: Option<String>,
    pub(super) help: Option<Help>,
    pointer: ListPointer,
    pointer_page: Option<u64>,
}

pub(super) struct StringReturn {
    browser: Box<StringBrowser>,
    mode: ViewMode,
    listing: Option<DecodeMode>,
    cursor: FileOffset,
    top: u64,
    column: u16,
    pub(super) navigation_order: u64,
    pub(super) reference_order: u64,
    pub(super) references: bool,
}

impl<S: ByteSource> Ui<S> {
    pub(super) fn open_strings(&mut self) {
        let scope = if self
            .editor
            .block_selection()
            .is_some_and(|mark| !mark.is_marking)
        {
            StringScope::Selection
        } else {
            StringScope::File
        };
        let text_encoding =
            (self.editor.mode() == ViewMode::Text).then(|| self.current_text_profile());
        let encoding = text_encoding
            .clone()
            .filter(|profile| {
                *profile != StringEncoding::Cp437 || !self.text.encoding.uses_automatic_detection()
            })
            .unwrap_or(StringEncoding::Hiew(HiewStringType::default()));
        let mut encodings: Vec<_> = HiewStringType::ALL
            .into_iter()
            .map(StringEncoding::Hiew)
            .chain(StringEncoding::ALL)
            .collect();
        if let Some(profile) = text_encoding.filter(|profile| !encodings.contains(profile)) {
            encodings.push(profile);
        }
        let request = StringRequest {
            encoding,
            scope,
            ..StringRequest::default()
        };
        match self.editor.start_strings(&request) {
            Ok(()) => {
                self.string_return = None;
                self.dialog = Some(Dialog::Strings(Box::new(StringBrowser {
                    request,
                    encodings,
                    pane: Pane::List,
                    selected: 0,
                    first: 0,
                    rows: 1,
                    offsets: true,
                    error: None,
                    help: None,
                    pointer: ListPointer::default(),
                    pointer_page: None,
                })));
            }
            Err(error) => self.notice(error.to_string()),
        }
    }

    pub(super) fn strings_scanning(&self) -> bool {
        matches!(self.dialog, Some(Dialog::Strings(_)))
            && self
                .editor
                .strings()
                .is_some_and(|scan| scan.progress() == StringProgress::Scanning)
    }

    #[cfg(test)]
    pub(super) fn advance_strings(&mut self) {
        if let Err(error) = self.editor.step_strings(STEP_BYTES) {
            self.report_strings_error(error);
        }
    }

    pub(super) fn scan_string_list(&self) -> bool {
        self.strings_scanning()
            && matches!(&self.dialog, Some(Dialog::Strings(browser))
                if matches!(browser.pane, Pane::List) && browser.help.is_none())
    }

    pub(super) fn report_strings_error(&mut self, error: impl std::fmt::Display) {
        self.editor.cancel_strings();
        if let Some(Dialog::Strings(browser)) = &mut self.dialog {
            browser.clear_pointer();
            browser.error = Some(escaped_text(&error.to_string()));
        }
    }

    pub(super) fn return_from_string_reference(&mut self) -> bool {
        self.string_return
            .as_ref()
            .is_some_and(|origin| origin.references)
            && self.return_to_strings()
    }

    pub(super) fn return_to_strings(&mut self) -> bool {
        let Some(origin) = self.string_return.take() else {
            return false;
        };
        if self.editor.strings().is_none() {
            self.notice("The strings list is stale. Alt+F6 collects it again.");
            return true;
        }
        let _ = self.editor.dispatch(Command::SetMode(origin.mode));
        let _ = self.editor.dispatch(Command::Goto(origin.cursor));
        self.editor.keep_listing_mode(origin.listing);
        self.top = origin.top;
        if origin.mode == ViewMode::Text {
            self.text.restore_horizontal(origin.column);
        }
        self.dialog = Some(Dialog::Strings(origin.browser));
        true
    }

    pub(super) fn strings_key(
        &mut self,
        mut browser: Box<StringBrowser>,
        key: KeyEvent,
    ) -> UiAction {
        browser.clear_pointer();
        let Some(key) = Help::route_key(&mut browser.help, key) else {
            self.dialog = Some(Dialog::Strings(browser));
            return UiAction::Continue;
        };
        let editing_history = match &mut browser.pane {
            Pane::Filter(input) => input.history_key(key, &self.string_filter_history),
            Pane::Store(input, None) => input.history_key(key, &self.strings_store_history),
            _ => false,
        };
        if editing_history {
            self.dialog = Some(Dialog::Strings(browser));
            return UiAction::Continue;
        }
        let cancel = key.code == KeyCode::Esc || is_control_char(key, 'c');
        if cancel {
            match &mut browser.pane {
                Pane::List => {
                    self.editor.cancel_strings();
                    return UiAction::Continue;
                }
                Pane::Store(_, destination) if destination.is_some() => *destination = None,
                _ => browser.pane = Pane::List,
            }
            browser.error = None;
            self.dialog = Some(Dialog::Strings(browser));
            return UiAction::Continue;
        }

        let command = modal_keys::action(browser.bindings(), key);
        if matches!(command, Some(Ok(ListCommand::Help))) {
            let help = match &browser.pane {
                Pane::Filter(_) => Help::new(HelpTopic::StringInput),
                Pane::Store(_, destination) => Help::new(HelpTopic::StringsStore {
                    confirming: destination.is_some(),
                }),
                _ => Help::new(HelpTopic::Strings).with_bindings(LIST_BINDINGS),
            };
            browser.help = Some(help);
            self.dialog = Some(Dialog::Strings(browser));
            return UiAction::Continue;
        }
        if let Pane::Store(input, confirmation) = &mut browser.pane {
            let pressed = key.kind == KeyEventKind::Press;
            let action = if confirmation.is_some() {
                match (key.code, key.modifiers) {
                    (KeyCode::Char('y' | 'Y'), KeyModifiers::NONE | KeyModifiers::SHIFT)
                        if pressed =>
                    {
                        UiAction::SaveStrings
                    }
                    (KeyCode::Char('n' | 'N'), KeyModifiers::NONE | KeyModifiers::SHIFT)
                        if pressed =>
                    {
                        *confirmation = None;
                        browser.error = None;
                        UiAction::Continue
                    }
                    _ => UiAction::Continue,
                }
            } else if pressed && (key.code, key.modifiers) == (KeyCode::Enter, KeyModifiers::NONE) {
                if input.is_empty() {
                    browser.pane = Pane::List;
                    browser.error = None;
                    UiAction::Continue
                } else {
                    UiAction::SaveStrings
                }
            } else {
                match input.edit(key) {
                    Ok(true) => browser.error = None,
                    Ok(false) => {}
                    Err(error) => browser.error = Some(error.into()),
                }
                UiAction::Continue
            };
            self.dialog = Some(Dialog::Strings(browser));
            return action;
        }
        if let Pane::Goto(input) = &mut browser.pane {
            if (key.code, key.modifiers) == (KeyCode::Enter, KeyModifiers::NONE) {
                let expression = input.text();
                let mode = self.editor.mode();
                let listing = self.editor.listing_mode();
                let cursor = self.editor.cursor();
                let top = self.top;
                let column = self.text.horizontal().unwrap_or(0) as u16;
                match self.editor.goto_display_expression(&expression) {
                    Ok(effect) => {
                        if matches!(effect, Effect::PositionViewport(_)) && self.code_navigation() {
                            self.place_code_context(0);
                        }
                        browser.pane = Pane::List;
                        browser.error = None;
                        let order = self.editor.navigation_order();
                        self.string_return = Some(StringReturn {
                            browser,
                            mode,
                            listing,
                            cursor,
                            top,
                            column,
                            navigation_order: order,
                            reference_order: order,
                            references: false,
                        });
                        return UiAction::Continue;
                    }
                    Err(error) => {
                        browser.error = Some(escaped_text(&error.to_string()));
                    }
                }
            } else {
                let last = self.calculator.last_result();
                browser.error = input.edit_address(key, last).err().map(str::to_owned);
            }
            self.dialog = Some(Dialog::Strings(browser));
            return UiAction::Continue;
        }

        if let Some(request) = browser.draft_key(key) {
            self.refresh_strings(&mut browser, request);
        } else if let Some(command) = command {
            match command {
                Ok(ListCommand::Help) => {}
                Ok(ListCommand::Offset) => browser.offsets = !browser.offsets,
                Ok(ListCommand::Reread) => {
                    let request = browser.request.clone();
                    self.refresh_strings(&mut browser, request);
                }
                Ok(ListCommand::Goto) => {
                    browser.error = None;
                    browser.pane = Pane::Goto(TextField::integer(""));
                }
                Ok(ListCommand::Type) => {
                    if let StringEncoding::Hiew(kind) = browser.request.encoding {
                        let request = StringRequest {
                            encoding: StringEncoding::Hiew(kind.next()),
                            ..browser.request.clone()
                        };
                        self.refresh_strings(&mut browser, request);
                    } else {
                        browser.open_type_options();
                    }
                }
                Ok(ListCommand::TypeOptions) => browser.open_type_options(),
                Ok(ListCommand::Filter) => {
                    browser.error = None;
                    browser.pane = Pane::Filter(TextField::filter(&browser.request.filter));
                }
                Ok(ListCommand::Store) => {
                    browser.error = None;
                    let path = self
                        .strings_store_history
                        .latest()
                        .and_then(|path| TextField::prefilled_path(path).ok())
                        .unwrap_or_else(TextField::path);
                    browser.pane = Pane::Store(path, None);
                }
                Err(reason) => browser.error = Some(reason.into()),
            }
        } else if matches!(browser.pane, Pane::List)
            && matches!(key.modifiers, KeyModifiers::NONE | KeyModifiers::SHIFT)
        {
            let len = self.editor.strings().map_or(0, |scan| scan.hits().len());
            let last = len.saturating_sub(1);
            match key.code {
                KeyCode::Char('+' | '-') => {
                    let mut request = browser.request.clone();
                    request.minimum = if key.code == KeyCode::Char('+') {
                        request.minimum.saturating_add(1)
                    } else {
                        request.minimum.saturating_sub(1).max(MIN_STRING_CHARS)
                    };
                    self.refresh_strings(&mut browser, request);
                }
                KeyCode::Up => browser.selected = browser.selected.saturating_sub(1),
                KeyCode::Down => browser.selected = (browser.selected + 1).min(last),
                KeyCode::Home => browser.selected = 0,
                KeyCode::End => browser.selected = last,
                KeyCode::PageUp => {
                    if browser.selected == 0 && self.editor.previous_string_page().unwrap_or(false)
                    {
                        browser.first = 0;
                    } else {
                        browser.selected = browser.selected.saturating_sub(browser.rows);
                    }
                }
                KeyCode::PageDown => {
                    if browser.selected == last && self.editor.next_string_page().unwrap_or(false) {
                        browser.selected = 0;
                        browser.first = 0;
                    } else {
                        browser.selected = (browser.selected + browser.rows).min(last);
                    }
                }
                KeyCode::Enter | KeyCode::Char('g' | 'G' | 'r' | 'R') if len > 0 => {
                    let references = matches!(key.code, KeyCode::Char('r' | 'R'))
                        || (key.code == KeyCode::Enter && self.editor.mode() == ViewMode::Code);
                    let command = if references {
                        Command::FindStringReferences(browser.selected)
                    } else {
                        Command::GotoString(browser.selected)
                    };
                    let mode = self.editor.mode();
                    let listing = self.editor.listing_mode();
                    let cursor = self.editor.cursor();
                    let top = self.top;
                    let column = self.text.horizontal().unwrap_or(0) as u16;
                    match self.editor.dispatch(command) {
                        Ok(effect) => {
                            if let Effect::PositionViewport(offset) = effect {
                                self.top = offset.get();
                            }
                            if references {
                                self.scan_position = self.editor.reference_scan_position();
                            }
                            let order = self.editor.navigation_order();
                            self.string_return = Some(StringReturn {
                                browser,
                                mode,
                                listing,
                                cursor,
                                top,
                                column,
                                navigation_order: order,
                                reference_order: order,
                                references,
                            });
                            return UiAction::Continue;
                        }
                        Err(error) => browser.error = Some(escaped_text(&error.to_string())),
                    }
                }
                _ => {}
            }
        }
        self.dialog = Some(Dialog::Strings(browser));
        UiAction::Continue
    }

    pub(super) fn take_strings_destination(&mut self) -> Option<TextExportDestination> {
        let Some(Dialog::Strings(browser)) = &mut self.dialog else {
            return None;
        };
        let Pane::Store(_, destination) = &mut browser.pane else {
            return None;
        };
        destination.take().map(|destination| *destination)
    }

    pub(super) fn strings_store_path(&self) -> Option<std::path::PathBuf> {
        let Some(Dialog::Strings(browser)) = &self.dialog else {
            return None;
        };
        let Pane::Store(input, _) = &browser.pane else {
            return None;
        };
        Some(input.text().into())
    }

    pub(super) fn confirm_strings_destination(&mut self, destination: TextExportDestination) {
        if let Some(Dialog::Strings(browser)) = &mut self.dialog
            && let Pane::Store(_, confirmation) = &mut browser.pane
        {
            *confirmation = Some(Box::new(destination));
        }
    }

    pub(super) fn complete_strings_store(&mut self, rows: u64) {
        if let Some(Dialog::Strings(browser)) = &mut self.dialog
            && let Pane::Store(input, _) = &browser.pane
        {
            input.remember(&mut self.strings_store_history);
            browser.pane = Pane::List;
            browser.error = Some(format!("Stored {rows} string rows"));
        }
    }

    pub(super) fn report_strings_store_failure(&mut self, message: impl Into<String>) {
        if let Some(Dialog::Strings(browser)) = &mut self.dialog
            && let Pane::Store(_, destination) = &mut browser.pane
        {
            *destination = None;
            browser.error = Some(escaped_text(&message.into()));
        }
    }

    pub(super) fn strings_mouse(
        &mut self,
        event: MouseEvent,
        now: std::time::Instant,
    ) -> Option<UiAction> {
        let Some(Dialog::Strings(browser)) = &mut self.dialog else {
            return None;
        };
        if matches!(&browser.pane, Pane::Filter(input) | Pane::Store(input, None) if input.browsing_history())
        {
            browser.clear_pointer();
            return None;
        }
        let gesture = browser.pointer.gesture(event, now)?;
        if matches!(browser.pane, Pane::List)
            && !matches!(gesture, ListGesture::Close)
            && self
                .editor
                .strings()
                .is_none_or(|scan| Some(scan.page()) != browser.pointer_page)
        {
            browser.clear_pointer();
            return None;
        }
        let code = match gesture {
            ListGesture::Select(row) | ListGesture::Activate(row) => {
                match &mut browser.pane {
                    Pane::List => {
                        self.editor.strings()?.hits().get(row)?;
                        browser.selected = row;
                    }
                    Pane::Type(draft) => {
                        draft.encoding = browser.encodings.get(row)?.clone();
                        browser.error = None;
                    }
                    Pane::Filter(_) | Pane::Goto(_) | Pane::Store(..) => return None,
                }
                if matches!(gesture, ListGesture::Select(_)) {
                    return Some(UiAction::Continue);
                }
                KeyCode::Enter
            }
            ListGesture::Scroll(true) => KeyCode::Down,
            ListGesture::Scroll(false) => KeyCode::Up,
            ListGesture::Close => KeyCode::Esc,
        };
        Some(self.key(KeyEvent::new(code, KeyModifiers::NONE)))
    }

    fn refresh_strings(&mut self, browser: &mut StringBrowser, request: StringRequest) {
        match self.editor.start_strings(&request) {
            Ok(()) => {
                if let Pane::Filter(input) = &browser.pane {
                    input.remember(&mut self.string_filter_history);
                }
                browser.request = request;
                browser.pane = Pane::List;
                browser.selected = 0;
                browser.first = 0;
                browser.error = None;
            }
            Err(error) => browser.error = Some(escaped_text(&error.to_string())),
        }
    }
}

impl StringBrowser {
    fn open_type_options(&mut self) {
        self.error = None;
        self.pane = Pane::Type(self.request.clone());
    }

    pub(super) fn clear_pointer(&mut self) {
        self.pointer = ListPointer::default();
        self.pointer_page = None;
    }

    pub(super) fn caret_mode(&self) -> CaretMode {
        match &self.pane {
            Pane::Filter(input) | Pane::Goto(input) | Pane::Store(input, _) => input.caret_mode(),
            _ => CaretMode::Overwrite,
        }
    }

    pub(super) fn has_caret(&self) -> bool {
        matches!(&self.pane, Pane::Filter(input) | Pane::Goto(input) | Pane::Store(input, None) if !input.browsing_history())
            && self.help.is_none()
    }

    pub(super) fn paste_limit(&self) -> Option<usize> {
        match &self.pane {
            Pane::Filter(input) | Pane::Goto(input) | Pane::Store(input, None)
                if self.has_caret() =>
            {
                Some(input.limit())
            }
            _ => None,
        }
    }

    /// `last` is the last Calculator result, the value of `$` in Goto.
    pub(super) fn paste(&mut self, data: Result<&str, &'static str>, last: u64) {
        self.clear_pointer();
        if !self.has_caret() {
            return;
        }
        let result = match &mut self.pane {
            Pane::Goto(input) => input.paste_address(data, last),
            Pane::Filter(input) | Pane::Store(input, None) => input.paste(data),
            _ => return,
        };
        self.error = result.err().map(str::to_owned);
    }

    fn draft_key(&mut self, key: KeyEvent) -> Option<StringRequest> {
        let plain = matches!(key.modifiers, KeyModifiers::NONE | KeyModifiers::SHIFT);
        match &mut self.pane {
            Pane::List => {}
            Pane::Type(draft) if plain => {
                let choices = &self.encodings;
                let index = choices
                    .iter()
                    .position(|encoding| *encoding == draft.encoding)
                    .unwrap_or(0);
                match key.code {
                    KeyCode::Enter => return Some(draft.clone()),
                    KeyCode::Up => draft.encoding = choices[index.saturating_sub(1)].clone(),
                    KeyCode::Down => {
                        draft.encoding = choices[(index + 1).min(choices.len() - 1)].clone()
                    }
                    KeyCode::Char('s' | 'S') => {
                        let scope = OPTIONS.iter().position(|s| *s == draft.scope).unwrap_or(0);
                        draft.scope = OPTIONS[(scope + 1) % OPTIONS.len()];
                    }
                    KeyCode::Char('p' | 'P') => {
                        draft.policy = if draft.policy == StringPolicy::Printable {
                            StringPolicy::Alphanumeric
                        } else {
                            StringPolicy::Printable
                        };
                    }
                    _ => return None,
                }
                self.error = None;
            }
            Pane::Filter(input) => {
                if (key.code, key.modifiers) == (KeyCode::Enter, KeyModifiers::NONE) {
                    return Some(StringRequest {
                        filter: input.text(),
                        ..self.request.clone()
                    });
                }
                match input.edit(key) {
                    Ok(true) => self.error = None,
                    Ok(false) => {}
                    Err(error) => self.error = Some(error.into()),
                }
            }
            _ => {}
        }
        None
    }

    fn bindings(&self) -> &'static [Binding<ListCommand>] {
        match &self.pane {
            Pane::List => LIST_BINDINGS,
            Pane::Filter(input) | Pane::Goto(input) | Pane::Store(input, _)
                if !input.browsing_history() =>
            {
                FIELD_HELP_BINDINGS
            }
            _ => &[],
        }
    }

    pub(super) fn render_functions(&self, frame: &mut Frame<'_>, area: Rect) {
        let bindings = if self.help.is_some() {
            &[]
        } else {
            self.bindings()
        };
        modal_keys::render(frame, area, bindings, Bar::Wide);
    }

    pub(super) fn render(
        &mut self,
        frame: &mut Frame<'_>,
        area: Rect,
        scan: Option<&StringScan>,
        filter_history: &History<String>,
        store_history: &History<String>,
    ) {
        match &self.pane {
            Pane::Filter(input) => {
                let surface = dialog_surface_layout(frame, area, 72, 6, " Filter ", PANEL);
                let content = surface.content;
                let close = if input.browsing_history() {
                    Rect::default()
                } else {
                    surface.close
                };
                self.pointer.frame(Rect::default(), 0, 0, close);
                if content.height != 0 {
                    input.render(frame, row(content, 0), self.help.is_none(), true);
                }
                if let Some(error) = self.error.as_deref().filter(|_| content.height >= 2) {
                    frame.render_widget(Paragraph::new(error).style(PANEL), row(content, 1));
                }
                input.render_history(frame, area, filter_history);
            }
            Pane::Goto(input) => {
                let surface = dialog_surface_layout(frame, area, 72, 6, " Goto ", PANEL);
                let content = surface.content;
                self.pointer.frame(Rect::default(), 0, 0, surface.close);
                if content.height != 0 {
                    input.render(frame, row(content, 0), self.help.is_none(), false);
                }
                if let Some(error) = self.error.as_deref().filter(|_| content.height >= 2) {
                    frame.render_widget(Paragraph::new(error).style(PANEL), row(content, 1));
                }
            }
            Pane::Store(input, destination) => {
                let surface = dialog_surface_layout(frame, area, 72, 6, " Store ", PANEL);
                let content = surface.content;
                let close = if input.browsing_history() {
                    Rect::default()
                } else {
                    surface.close
                };
                self.pointer.frame(Rect::default(), 0, 0, close);
                if content.height == 0 {
                    return;
                }
                if destination.is_some() {
                    frame.render_widget(
                        Paragraph::new("Replace output? Y replaces | N or Esc returns to path")
                            .style(PANEL),
                        row(content, 0),
                    );
                } else {
                    input.render(frame, row(content, 0), self.help.is_none(), false);
                }
                if let Some(error) = self.error.as_deref().filter(|_| content.height >= 2) {
                    frame.render_widget(Paragraph::new(error).style(PANEL), row(content, 1));
                }
                input.render_history(frame, area, store_history);
            }
            Pane::Type(_) => self.render_type(frame, area),
            Pane::List => self.render_list(frame, area, scan),
        }
    }

    fn render_type(&mut self, frame: &mut Frame<'_>, area: Rect) {
        let Pane::Type(draft) = &self.pane else {
            return;
        };
        let height = self.encodings.len() as u16 + 5;
        let surface = dialog_surface_layout(
            frame,
            area,
            55,
            height,
            Line::from(" Type ").centered(),
            HEADER,
        );
        let content = surface.content;
        let scope_line = format!(
            "S scope  {}     P policy  {}",
            scope_name(draft.scope),
            policy_name(draft.policy)
        );
        let count = usize::from(content.height);
        let reserve = usize::from(count > 1) + usize::from(count > 2 && self.error.is_some());
        let visible = count - reserve;
        let highlighted = self
            .encodings
            .iter()
            .position(|encoding| *encoding == draft.encoding)
            .unwrap_or_default();
        let first = (highlighted + 1).saturating_sub(visible);
        let list = Rect::new(content.x, content.y, content.width, visible as u16);
        self.pointer
            .frame(list, first, self.encodings.len(), surface.close);
        for (i, mode) in self.encodings.iter().skip(first).take(visible).enumerate() {
            let style = if *mode == draft.encoding {
                FOCUSED_ROW
            } else {
                HEADER.fg(Color::Blue)
            };
            frame.render_widget(
                Paragraph::new(mode.to_string()).style(style),
                row(content, i as u16),
            );
        }
        if reserve > 0 {
            frame.render_widget(
                Paragraph::new(scope_line).style(HEADER),
                row(content, visible as u16),
            );
        }
        if reserve > 1
            && let Some(error) = &self.error
        {
            frame.render_widget(
                Paragraph::new(error.as_str()).style(HEADER),
                row(content, visible as u16 + 1),
            );
        }
    }

    fn render_list(&mut self, frame: &mut Frame<'_>, area: Rect, scan: Option<&StringScan>) {
        // The frame and the bottom line are those of HIEW 8.63: six columns
        // from each side, with the count, type and minimum length below.
        let footer = scan.map_or_else(Line::default, |scan| {
            Line::from(format!(
                " {} [{} minlen={}] ",
                scan.hits().len(),
                scan.encoding(),
                self.request.minimum
            ))
            .centered()
        });
        let surface = centered_table(
            frame,
            area,
            area.width.saturating_sub(8).max(36),
            area.height.saturating_sub(4).max(10),
            Line::from(" Strings ").centered(),
            footer,
        );
        let content = surface.content;
        if content.height == 0 {
            self.pointer.frame(Rect::default(), 0, 0, surface.close);
            self.pointer_page = None;
            return;
        }
        self.rows = usize::from(content.height.saturating_sub(1)).max(1);
        let Some(scan) = scan else {
            self.pointer.frame(Rect::default(), 0, 0, surface.close);
            self.pointer_page = None;
            frame.render_widget(
                Paragraph::new(self.error.as_deref().unwrap_or("Reread strings")).style(HEADER),
                row(content, 0),
            );
            return;
        };
        let count = scan.hits().len();
        let noun = if count == 1 { "string" } else { "strings" };
        let back = if scan.has_previous_page() {
            "  PgUp back"
        } else {
            ""
        };
        let summary = match &self.error {
            Some(error) => error.clone(),
            None => format!(
                "{}  {}  min {}  page {}  {}",
                scan.encoding(),
                scope_name(self.request.scope),
                self.request.minimum,
                scan.page(),
                match scan.progress() {
                    StringProgress::Scanning => match scan.decoder_index_position() {
                        Some(position) => format!(
                            "Indexing text context {:X}/{:X}",
                            position.indexed_until, position.target
                        ),
                        None => format!("Scanning {}/{}", scan.scanned(), scan.range().len),
                    },
                    StringProgress::More => format!("{count} {noun}  PgDn more{back}"),
                    StringProgress::Complete => format!("{count} {noun}  end{back}"),
                },
            ),
        };
        frame.render_widget(Paragraph::new(summary).style(HEADER), row(content, 0));
        self.selected = self.selected.min(scan.hits().len().saturating_sub(1));
        self.first = self
            .first
            .clamp(self.selected.saturating_sub(self.rows - 1), self.selected);
        self.pointer.frame(
            Rect::new(content.x, content.y + 1, content.width, content.height - 1),
            self.first,
            count,
            surface.close,
        );
        self.pointer_page = Some(scan.page());
        for (index, hit) in scan
            .hits()
            .iter()
            .enumerate()
            .skip(self.first)
            .take(usize::from(content.height - 1))
        {
            let style = if index == self.selected {
                FOCUSED_ROW
            } else {
                HEADER.fg(Color::Blue)
            };
            let preview = escaped_text(&hit.preview);
            let ellipsis = if hit.characters > hit.preview.chars().count() as u64 {
                "…"
            } else {
                ""
            };
            let address = if self.offsets {
                format!("{:08X}  ", hit.range.offset.get())
            } else {
                String::new()
            };
            let line = format!(
                "{address}{:>6}  {}  {preview}{ellipsis}",
                hit.range.len, hit.encoding
            );
            frame.render_widget(
                Paragraph::new(line).style(style),
                row(content, (index - self.first) as u16 + 1),
            );
        }
    }
}

fn scope_name(scope: StringScope) -> &'static str {
    match scope {
        StringScope::File => "File",
        StringScope::Selection => "Block",
        StringScope::Image => "Image",
        StringScope::Range(_) => "Range",
    }
}

fn policy_name(policy: StringPolicy) -> &'static str {
    match policy {
        StringPolicy::Printable => "Printable",
        StringPolicy::Alphanumeric => "Alphanumeric",
    }
}
