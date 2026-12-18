use std::io::{self, Write};

use hiewbie::file::{FileSource, annotations as storage};
use hiewbie_core::annotations::{
    Annotation, AnnotationDialog, AnnotationDomain, AnnotationText, AnnotationValue,
    MAX_ANNOTATION_TEXT, MarkColor, SavedColor, TextAnnotation,
};
use hiewbie_core::{ByteSource, Command, Editor, FileOffset};
use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use ratatui::layout::Rect;
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::Line;
use ratatui::{Frame, widgets::Paragraph};

use super::field::{Field, TextField, check_paste};
use super::help::{Help, HelpTopic};
use super::hex_view::display_address;
use super::modal_keys::{self, Bar, Binding, HELP_KEYS};
use super::name_transfer::{self, Direction};
use super::render::{
    ACTIVE_SEARCH_FIELD, FOCUSED_ROW, HEADER, PANEL, centered_table, dialog_surface_layout,
    dimmed_dialog_layout, dos_style, palette_surface, render_dimmed_question, render_edit_field,
    render_message, row,
};
use super::text_encoding::HexTable;
use super::{Dialog, Ui, UiAction, escaped_text, is_control_char, unsafe_terminal_character};

/// The cells of the Names prompts and of the typed search, as HIEW 8.63 draws them.
const FILTER_CELLS: usize = 40;
const SHIFT_CELLS: usize = 15;
const SEARCH_CELLS: usize = 32;

#[derive(Debug, Default)]
pub(super) struct Visit {
    pub(super) checked: bool,
    pub(super) dirty: bool,
    stale: bool,
    stamp: storage::SidecarStamp,
}

impl Visit {
    pub(super) fn is_stale(&self) -> bool {
        self.stale
    }

    /// The state after loading a sidecar of another file revision.
    #[cfg(test)]
    pub(super) fn set_stale(&mut self) {
        self.stale = true;
    }
}

/// The entries that Names shows. F2 cycles them, and the top frame shows
/// HIEW's marker: `+;` for all, `-;` without comments, `;;` for comments only.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub(super) enum Shown {
    #[default]
    All,
    Names,
    Comments,
}

/// The order of Names: by text (F5), file offset (F4) or local address (F3).
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub(super) enum Order {
    #[default]
    Name,
    Global,
    Local,
}

/// How Names lists the entries. The editor keeps it between openings.
#[derive(Debug, Default)]
pub(super) struct NamesView {
    shown: Shown,
    order: Order,
    filter: String,
}

pub(super) enum Panel {
    List {
        /// The selected row of the shown entries.
        selected: usize,
        /// Letters typed to select the first entry that starts with them.
        search: String,
        prompt: Option<ListPrompt>,
        help: Option<Help>,
    },
    Text {
        kind: TextAnnotation,
        domain: AnnotationDomain,
        id: Option<u64>,
        input: Field<char>,
        error: String,
        help: Option<Help>,
    },
    /// The HIEW 8.63 Alt+M palette: a console attribute, background in the
    /// high four bits and foreground in the low four.
    Color {
        attribute: u8,
        help: Option<Help>,
    },
    Reconcile {
        selected: usize,
    },
    Leave(Box<UiAction>),
}

/// A small window over Names.
pub(super) enum ListPrompt {
    Filter(Field<char>),
    /// The distance to move every name and comment.
    Shift(Field<char>),
    /// F8 asks whether to save changed names before it clears them.
    Clear,
    /// A red message that any key closes.
    Message(String),
}

impl Panel {
    pub(super) fn list(selected: usize) -> Self {
        Self::List {
            selected,
            search: String::new(),
            prompt: None,
            help: None,
        }
    }

    fn message(selected: usize, message: impl Into<String>) -> Self {
        Self::List {
            selected,
            search: String::new(),
            prompt: Some(ListPrompt::Message(message.into())),
            help: None,
        }
    }

    pub(super) fn has_caret(&self) -> bool {
        matches!(
            self,
            Self::Text { help: None, .. }
                | Self::List {
                    prompt: Some(ListPrompt::Filter(_) | ListPrompt::Shift(_)),
                    help: None,
                    ..
                }
        )
    }

    pub(super) fn paste_limit(&self) -> Option<usize> {
        match self {
            Self::Text { help: None, .. } => Some(MAX_ANNOTATION_TEXT),
            Self::List {
                prompt: Some(prompt),
                help: None,
                ..
            } => prompt.field_limit(),
            _ => None,
        }
    }

    pub(super) fn paste(&mut self, data: Result<&str, &'static str>) {
        match self {
            Self::Text {
                input,
                error,
                help: None,
                ..
            } => {
                *error = data
                    .and_then(|text| {
                        check_paste(text, MAX_ANNOTATION_TEXT)?;
                        input.put_text(text, MAX_ANNOTATION_TEXT)
                    })
                    .err()
                    .unwrap_or_default()
                    .into();
            }
            Self::List {
                prompt: Some(prompt),
                help: None,
                ..
            } => {
                if let (Some(limit), Some(input)) = (prompt.field_limit(), prompt.field())
                    && let Ok(text) = data
                    && check_paste(text, limit).is_ok()
                {
                    // HIEW 8.63 leaves a field as it is when a key does not fit.
                    let _ = input.put_text(text, limit);
                }
            }
            _ => {}
        }
    }

    pub(super) fn help(&mut self) -> Option<&mut Option<Help>> {
        match self {
            Self::List { help, .. } | Self::Text { help, .. } | Self::Color { help, .. } => {
                Some(help)
            }
            _ => None,
        }
    }
}

impl ListPrompt {
    fn field(&mut self) -> Option<&mut Field<char>> {
        match self {
            Self::Filter(input) | Self::Shift(input) => Some(input),
            Self::Clear | Self::Message(_) => None,
        }
    }

    fn field_limit(&self) -> Option<usize> {
        match self {
            Self::Filter(_) => Some(FILTER_CELLS),
            Self::Shift(_) => Some(SHIFT_CELLS),
            Self::Clear | Self::Message(_) => None,
        }
    }
}

#[derive(Clone, Copy)]
enum ListAction {
    Help,
    Shown,
    Order(Order),
    Shift,
    Clear,
    Filter,
    /// Open a Names file, with the path of the document and this extension.
    Transfer(Direction, &'static str),
    Bookmarks,
    Reconcile,
    Reattach,
}

/// One row of Names.
struct NameRow {
    id: u64,
    offset: u64,
    /// The address as the view shows it, and whether it is mapped.
    address: (i128, bool),
    text: String,
    comment: bool,
    stale: bool,
}

const DOMAIN: Binding<()> =
    Binding::new(2, "Domain", ()).documented("Cycle file, virtual, and slice addresses");
const TEXT_KEYS: &[Binding<()>] = &[Binding::help_key(()), DOMAIN];

impl<S: ByteSource> Ui<S> {
    pub(super) fn open_annotations(&mut self, dialog: AnnotationDialog) {
        self.dialog = Some(Dialog::Annotations(match dialog {
            AnnotationDialog::List => {
                // HIEW 8.63 selects the entry at the cursor, or else the first.
                let cursor = self.editor.cursor().get();
                let selected = self
                    .name_rows()
                    .iter()
                    .position(|row| !row.stale && row.offset == cursor)
                    .unwrap_or(0);
                Panel::list(selected)
            }
            AnnotationDialog::Text(kind) => self.annotation_text_panel(kind),
            AnnotationDialog::Color => Panel::Color {
                attribute: self.mark_attribute,
                help: None,
            },
        }));
    }

    fn annotation_text_panel(&self, kind: TextAnnotation) -> Panel {
        let saved = self.editor.annotations().entries().iter().find(|entry| {
            self.editor
                .annotation_range(entry.id)
                .is_some_and(|range| range.offset == self.editor.cursor())
                && matches!(
                    (kind, &entry.value),
                    (TextAnnotation::Name, AnnotationValue::Name(_))
                        | (TextAnnotation::Comment, AnnotationValue::Comment(_))
                )
        });
        let mut input = Field::inserting(
            saved
                .and_then(|entry| entry.value.text())
                .unwrap_or_default()
                .chars()
                .collect(),
        );
        input.replace_on_next_input();
        Panel::Text {
            kind,
            domain: saved.map_or(AnnotationDomain::File, |entry| entry.anchor.domain),
            id: saved.map(|entry| entry.id),
            input,
            error: String::new(),
            help: None,
        }
    }

    /// The rows of Names in the chosen order, after F2 and the filter.
    fn name_rows(&self) -> Vec<NameRow> {
        let view = &self.names_view;
        let length = self.editor.document().len();
        let mut rows: Vec<NameRow> = self
            .editor
            .annotations()
            .entries()
            .iter()
            .filter_map(|entry| {
                let (comment, text) = match &entry.value {
                    AnnotationValue::Name(text) => (
                        false,
                        format!("{}{}", owner_prefix(entry), escaped_text(text)),
                    ),
                    AnnotationValue::Comment(text) => (
                        true,
                        format!("{}{}", owner_prefix(entry), escaped_text(text)),
                    ),
                    AnnotationValue::Color(color) => (
                        false,
                        format!("{}  length {:X}", color.label(), entry.anchor.length),
                    ),
                };
                let shown = match view.shown {
                    Shown::All => true,
                    Shown::Names => !comment,
                    Shown::Comments => comment,
                };
                if !shown || !wildcard_match(&view.filter, &text) {
                    return None;
                }
                let offset = entry.anchor.offset;
                let address = if offset < length {
                    self.editor.presentation_address(FileOffset::new(offset))
                } else {
                    (i128::from(offset), false)
                };
                Some(NameRow {
                    id: entry.id,
                    offset,
                    address,
                    text,
                    comment,
                    stale: self.editor.annotation_range(entry.id).is_none(),
                })
            })
            .collect();
        match view.order {
            Order::Name => rows.sort_by(|a, b| a.text.cmp(&b.text)),
            Order::Global => rows.sort_by_key(|row| row.offset),
            Order::Local => rows.sort_by_key(|row| row.address.0),
        }
        rows
    }

    /// Whether Names shows local addresses, so that F3 sorts and F6 shifts them.
    fn names_local(&self) -> bool {
        let length = self.editor.document().len();
        self.editor.annotations().entries().iter().any(|entry| {
            entry.anchor.offset < length
                && self
                    .editor
                    .presentation_address(FileOffset::new(entry.anchor.offset))
                    .1
        })
    }

    fn annotation_bindings(&self, selected: Option<&NameRow>) -> [Binding<ListAction>; 15] {
        let entries = self.editor.annotations().entries();
        let listed = !entries.is_empty();
        let texts = entries.iter().any(|entry| entry.value.text().is_some());
        let local = self.names_local();
        let stale = self.annotation_visit.is_stale();
        let transfer_unavailable = "Reconcile the current sidecar before transferring names";
        let no_texts = "No names or comments";
        let empty = "Names is empty";
        let order = |reason| if listed { reason } else { empty };
        [
            Binding::help_key(ListAction::Help),
            Binding::new(2, "Coment", ListAction::Shown)
                .documented("Show all entries, names only, or comments only"),
            Binding::new(3, "Local", ListAction::Order(Order::Local))
                .documented("Sort by local address")
                .disabled_if(!listed || !local, order("Names shows file offsets")),
            Binding::new(4, "Global", ListAction::Order(Order::Global))
                .documented("Sort by file offset")
                .disabled_if(!listed || local, order("Names shows local addresses")),
            Binding::new(5, "Names", ListAction::Order(Order::Name))
                .documented("Sort by name")
                .disabled_if(!listed, empty),
            Binding::new(6, "Shift", ListAction::Shift)
                .documented("Move every name and comment by a distance")
                .disabled_if(!texts, no_texts),
            Binding::new(8, "Clear", ListAction::Clear)
                .documented("Remove every name and comment")
                .disabled_if(!texts, no_texts),
            Binding::new(9, "Filter", ListAction::Filter)
                .documented("Show the entries that match a pattern with * and ?"),
            Binding::new(10, "Load", ListAction::Transfer(Direction::Import, "names"))
                .documented("Review a HIEW Names file")
                .disabled_if(stale, transfer_unavailable),
            Binding::new(
                11,
                "Store",
                ListAction::Transfer(Direction::Export, "names"),
            )
            .documented("Write the names and comments to a HIEW Names file")
            .disabled_if(
                stale || !texts,
                if stale {
                    transfer_unavailable
                } else {
                    no_texts
                },
            ),
            Binding::new(
                12,
                "Import",
                ListAction::Transfer(Direction::Import, "namet"),
            )
            .documented("Review a NAMET or linker map file")
            .disabled_if(stale, transfer_unavailable),
            Binding::new(
                12,
                "Export",
                ListAction::Transfer(Direction::Export, "namet"),
            )
            .modified(KeyModifiers::SHIFT)
            .documented("Write the names and comments to a NAMET or map file")
            .disabled_if(stale, transfer_unavailable),
            Binding::new(3, "Bkmark", ListAction::Bookmarks)
                .modified(KeyModifiers::CONTROL)
                .documented("Save the bookmarks with the names, or stop saving them"),
            Binding::new(4, "Recon", ListAction::Reconcile)
                .modified(KeyModifiers::CONTROL)
                .documented("Keep the entries of a sidecar from another revision")
                .disabled_if(!stale, "The sidecar is current"),
            Binding::new(5, "Attach", ListAction::Reattach)
                .modified(KeyModifiers::CONTROL)
                .documented("Move the selected entry to the cursor")
                .disabled_if(selected.is_none(), empty),
        ]
    }

    pub(super) fn render_annotation_functions(
        &self,
        frame: &mut Frame<'_>,
        area: Rect,
        panel: &Panel,
    ) {
        match panel {
            Panel::List {
                selected,
                prompt: None,
                ..
            } => {
                let modifiers = self
                    .held_modifiers
                    .intersection(KeyModifiers::SHIFT | KeyModifiers::CONTROL | KeyModifiers::ALT);
                let rows = self.name_rows();
                modal_keys::render_layer(
                    frame,
                    area,
                    &self.annotation_bindings(rows.get(*selected)),
                    Bar::Wide,
                    modifiers,
                );
            }
            // HIEW 8.63 leaves every slot blank under its name prompt.
            Panel::Text {
                kind: TextAnnotation::Name,
                ..
            } => modal_keys::render(frame, area, &[] as &[Binding<()>], Bar::Wide),
            Panel::List {
                prompt: Some(ListPrompt::Filter(_)),
                ..
            } => modal_keys::render(frame, area, HELP_KEYS, Bar::Wide),
            Panel::Text { id, .. } => {
                let keys = if id.is_none() { TEXT_KEYS } else { HELP_KEYS };
                modal_keys::render(frame, area, keys, Bar::Wide);
            }
            _ => modal_keys::render(frame, area, &[] as &[Binding<()>], Bar::Wide),
        }
    }

    /// Remove the names and comments that F8 clears.
    pub(super) fn clear_names(&mut self) -> Result<(), String> {
        let count = self
            .editor
            .clear_annotation_texts()
            .map_err(|error| error.to_string())?;
        if count != 0 {
            self.annotation_visit.dirty = true;
        }
        Ok(())
    }

    fn names_file(&self, direction: Direction, extension: &str) -> name_transfer::Panel {
        // HIEW 8.63 offers the document's path with the extension of the file.
        let path = self.source_path.with_extension(extension);
        let field = path
            .to_str()
            .and_then(|path| TextField::prefilled_path(path).ok())
            .unwrap_or_else(TextField::path);
        name_transfer::Panel::with_path(direction, field)
    }

    pub(super) fn annotation_key(&mut self, mut panel: Panel, key: KeyEvent) -> UiAction {
        let key = if let Some(help) = panel.help() {
            let Some(key) = Help::route_key(help, key) else {
                self.dialog = Some(Dialog::Annotations(panel));
                return UiAction::Continue;
            };
            key
        } else {
            key
        };
        let plain = key.modifiers.is_empty();
        let cancel = key.code == KeyCode::Esc || is_control_char(key, 'c');
        let mut action = UiAction::Continue;
        match &mut panel {
            Panel::List {
                selected,
                search,
                prompt,
                help,
            } => {
                if let Some(active) = prompt.take() {
                    (*prompt, action) = self.names_prompt_key(active, key, help);
                    if prompt.is_none() {
                        *selected = (*selected).min(self.name_rows().len().saturating_sub(1));
                    }
                    self.dialog = Some(Dialog::Annotations(panel));
                    return action;
                }
                if cancel {
                    return UiAction::Continue;
                }
                let rows = self.name_rows();
                let last = rows.len().saturating_sub(1);
                *selected = (*selected).min(last);
                let current = rows.get(*selected);
                let bindings = self.annotation_bindings(current);
                let typed = match (key.code, key.modifiers) {
                    (KeyCode::Char(character), KeyModifiers::NONE | KeyModifiers::SHIFT)
                        if !unsafe_terminal_character(character) =>
                    {
                        Some(character)
                    }
                    _ => None,
                };
                // The rows inside the frame, which leaves three rows above and four below.
                let page = usize::from(self.viewport_area.height.saturating_sub(8).max(1));
                let moved = match (key.code, key.modifiers) {
                    (KeyCode::Up, KeyModifiers::NONE) => Some(selected.saturating_sub(1)),
                    (KeyCode::Down, KeyModifiers::NONE) => Some((*selected + 1).min(last)),
                    (KeyCode::PageUp, KeyModifiers::NONE) => Some(selected.saturating_sub(page)),
                    (KeyCode::PageDown, KeyModifiers::NONE) => {
                        Some(selected.saturating_add(page).min(last))
                    }
                    (KeyCode::Home, KeyModifiers::NONE) => Some(0),
                    (KeyCode::End, KeyModifiers::NONE) => Some(last),
                    _ => None,
                };
                if let Some(row) = moved {
                    *selected = row;
                    search.clear();
                } else if let Some(character) = typed {
                    // HIEW 8.63 shows the letters under the list while they
                    // match and forgets them at the first one that does not.
                    let mut next = search.clone();
                    next.push(character);
                    match first_match(&rows, &next) {
                        Some(row) if next.chars().count() <= SEARCH_CELLS => {
                            *search = next;
                            *selected = row;
                        }
                        _ => search.clear(),
                    }
                } else if key.code == KeyCode::Backspace && plain {
                    search.pop();
                    *selected = first_match(&rows, search).unwrap_or(0);
                } else if key.code == KeyCode::Enter && plain {
                    if let Some(row) = current {
                        match self.dispatch_checked(Command::GotoAnnotation(row.id)) {
                            Ok(_) => {
                                self.top = self.editor.cursor().get();
                                self.hex_unaligned = false;
                                return UiAction::Continue;
                            }
                            Err(error) => *prompt = Some(ListPrompt::Message(error.to_string())),
                        }
                    }
                } else if key.code == KeyCode::Delete && plain {
                    // H22-01: Delete removes the selected entry at once.
                    if let Some(row) = current {
                        search.clear();
                        if let Err(error) = self.dispatch_checked(Command::RemoveAnnotation(row.id))
                        {
                            *prompt = Some(ListPrompt::Message(error.to_string()));
                        }
                    }
                } else if let Some(Ok(command)) = modal_keys::action(&bindings, key) {
                    search.clear();
                    match command {
                        ListAction::Help => {
                            *help = Some(Help::new(HelpTopic::Names).with_bindings(&bindings));
                        }
                        ListAction::Shown => {
                            self.names_view.shown = match self.names_view.shown {
                                Shown::All => Shown::Names,
                                Shown::Names => Shown::Comments,
                                Shown::Comments => Shown::All,
                            };
                        }
                        ListAction::Order(order) => self.names_view.order = order,
                        ListAction::Shift => {
                            let mut input = Field::inserting("+0".chars().collect());
                            input.replace_on_next_input();
                            *prompt = Some(ListPrompt::Shift(input));
                        }
                        ListAction::Clear if self.annotation_visit.dirty => {
                            *prompt = Some(ListPrompt::Clear);
                        }
                        ListAction::Clear => {
                            if let Err(error) = self.clear_names() {
                                *prompt = Some(ListPrompt::Message(error));
                            }
                        }
                        ListAction::Filter => {
                            let mut input =
                                Field::inserting(self.names_view.filter.chars().collect());
                            input.replace_on_next_input();
                            *prompt = Some(ListPrompt::Filter(input));
                        }
                        ListAction::Transfer(direction, extension) => {
                            let file = self.names_file(direction, extension);
                            self.dialog = Some(Dialog::NameTransfer(Box::new(file)));
                            return UiAction::Continue;
                        }
                        ListAction::Bookmarks => {
                            let enabled = self.editor.persistent_bookmarks().is_none();
                            self.editor.set_bookmark_persistence(enabled);
                            self.annotation_visit.dirty = true;
                            self.notice(if enabled {
                                "Bookmarks are saved with the names"
                            } else {
                                "Bookmarks are no longer saved"
                            });
                        }
                        ListAction::Reconcile => {
                            self.dialog = Some(Dialog::Annotations(Panel::Reconcile {
                                selected: *selected,
                            }));
                            return UiAction::Continue;
                        }
                        ListAction::Reattach => {
                            if let Some(row) = current
                                && let Err(error) =
                                    self.dispatch_checked(Command::RetargetAnnotation(row.id))
                            {
                                *prompt = Some(ListPrompt::Message(error.to_string()));
                            }
                        }
                    }
                    *selected = (*selected).min(self.name_rows().len().saturating_sub(1));
                }
            }
            Panel::Text {
                kind,
                domain,
                id,
                input,
                error,
                help,
            } => {
                if cancel {
                    return UiAction::Continue;
                }
                // HIEW 8.63's name prompt has no function keys.
                let functions = *kind != TextAnnotation::Name;
                match (key.code, key.modifiers) {
                    _ if functions && modal_keys::action(HELP_KEYS, key).is_some() => {
                        let domain = [
                            DOMAIN.disabled_if(id.is_some(), "The saved address domain is fixed")
                        ];
                        *help = Some(Help::new(HelpTopic::NameText).with_bindings(&domain));
                    }
                    _ if functions
                        && id.is_none()
                        && modal_keys::action(&[DOMAIN], key).is_some() =>
                    {
                        *domain = match domain {
                            AnnotationDomain::File => AnnotationDomain::Virtual,
                            AnnotationDomain::Virtual => AnnotationDomain::Slice,
                            AnnotationDomain::Slice => AnnotationDomain::File,
                        };
                        error.clear();
                    }
                    (KeyCode::Enter, KeyModifiers::NONE) => {
                        let command = match *id {
                            Some(saved) if input.values().is_empty() => {
                                Command::RemoveAnnotation(saved)
                            }
                            _ => Command::SetAnnotationText {
                                kind: *kind,
                                domain: *domain,
                                text: AnnotationText::new(&input.text()).expect("bounded field"),
                                id: *id,
                            },
                        };
                        match self.dispatch_checked(command) {
                            Ok(_) => {
                                self.hint("Annotation staged. Ctrl-F10 saves.");
                                return UiAction::Continue;
                            }
                            Err(problem) => *error = problem.to_string(),
                        }
                    }
                    _ if input.edits(key) => error.clear(),
                    (KeyCode::Char(character), KeyModifiers::NONE | KeyModifiers::SHIFT)
                        if !unsafe_terminal_character(character) =>
                    {
                        *error = input
                            .type_char(character, MAX_ANNOTATION_TEXT)
                            .err()
                            .unwrap_or_default()
                            .into();
                    }
                    _ => {}
                }
            }
            Panel::Color { attribute, help } => {
                if cancel {
                    return UiAction::Continue;
                }
                let (high, low) = (*attribute & 0xF0, *attribute & 0x0F);
                match (key.code, key.modifiers) {
                    _ if modal_keys::action(HELP_KEYS, key).is_some() => {
                        *help = Some(Help::new(HelpTopic::MarkColor));
                    }
                    // Each arrow wraps within its four bits, as in HIEW.
                    (KeyCode::Up, KeyModifiers::NONE) => *attribute = high.wrapping_sub(0x10) | low,
                    (KeyCode::Down, KeyModifiers::NONE) => {
                        *attribute = high.wrapping_add(0x10) | low;
                    }
                    (KeyCode::Left, KeyModifiers::NONE) => *attribute = high | ((low + 15) & 0x0F),
                    (KeyCode::Right, KeyModifiers::NONE) => *attribute = high | ((low + 1) & 0x0F),
                    // HIEW 8.63 also applies the palette on Page Up.
                    (KeyCode::Enter | KeyCode::PageUp, KeyModifiers::NONE) => {
                        let chosen = *attribute;
                        let color = SavedColor::from_attribute(chosen);
                        match self.dispatch_checked(Command::SetAnnotationColor(color)) {
                            Ok(_) => {
                                self.mark_attribute = chosen;
                                self.hint("Color mark staged. Ctrl-F10 saves.");
                            }
                            Err(error) => self.notice(error.to_string()),
                        }
                        return UiAction::Continue;
                    }
                    _ => {}
                }
            }
            Panel::Reconcile { selected } if cancel || plain => {
                if key.code == KeyCode::Char('y') && !cancel {
                    self.annotation_visit.stale = false;
                    self.annotation_visit.dirty = true;
                    panel =
                        Panel::message(*selected, "Ctrl-F5 moves the selected entry to the cursor");
                } else if cancel || key.code == KeyCode::Char('n') {
                    panel = Panel::list(*selected);
                }
            }
            Panel::Leave(next) => {
                if cancel {
                    return UiAction::Continue;
                }
                if key.code == KeyCode::Char('d') && plain {
                    return UiAction::DiscardAnnotations(std::mem::replace(
                        next,
                        Box::new(UiAction::Continue),
                    ));
                }
                if key.code == KeyCode::Char('s') && plain {
                    return UiAction::SaveAnnotationsAndLeave(std::mem::replace(
                        next,
                        Box::new(UiAction::Continue),
                    ));
                }
            }
            _ => {}
        }
        self.dialog = Some(Dialog::Annotations(panel));
        action
    }

    /// A key in a window over Names. `Ok` holds the window that stays open;
    /// `Err` an action for the main loop, with Names open again.
    fn names_prompt_key(
        &mut self,
        prompt: ListPrompt,
        key: KeyEvent,
        help: &mut Option<Help>,
    ) -> (Option<ListPrompt>, UiAction) {
        let cancel = key.code == KeyCode::Esc || is_control_char(key, 'c');
        let enter = key.code == KeyCode::Enter && key.modifiers.is_empty();
        let next = match prompt {
            // HIEW 8.63 closes a message with any key and does nothing else.
            ListPrompt::Message(_) => None,
            ListPrompt::Clear => match key.code {
                KeyCode::Char('y' | 'Y') => return (None, UiAction::SaveAndClearNames),
                // Escape answers No: HIEW 8.63 clears the names either way.
                KeyCode::Char('n' | 'N') | KeyCode::Esc => {
                    self.clear_names().err().map(ListPrompt::Message)
                }
                _ => Some(ListPrompt::Clear),
            },
            ListPrompt::Filter(_) | ListPrompt::Shift(_) if cancel => None,
            ListPrompt::Filter(input) if enter => {
                self.names_view.filter = input.text();
                None
            }
            ListPrompt::Shift(input) if enter => {
                let local = self.names_local();
                Some(ListPrompt::Message(match parse_distance(&input.text()) {
                    None => "Invalid number".into(),
                    Some(delta) => match self.editor.shift_annotation_texts(delta, local) {
                        Ok(count) => {
                            if count != 0 {
                                self.annotation_visit.dirty = true;
                            }
                            format!("{count} names has been shifted")
                        }
                        Err(error) => error.to_string(),
                    },
                }))
            }
            ListPrompt::Filter(input) if modal_keys::action(HELP_KEYS, key).is_some() => {
                *help = Some(Help::new(HelpTopic::NamesFilter));
                Some(ListPrompt::Filter(input))
            }
            mut prompt => {
                let limit = prompt.field_limit().unwrap_or_default();
                if let Some(input) = prompt.field()
                    && !input.edits(key)
                    && let (KeyCode::Char(character), KeyModifiers::NONE | KeyModifiers::SHIFT) =
                        (key.code, key.modifiers)
                    && !unsafe_terminal_character(character)
                {
                    let _ = input.type_char(character, limit);
                }
                Some(prompt)
            }
        };
        (next, UiAction::Continue)
    }

    pub(super) fn render_annotations(
        &self,
        frame: &mut Frame<'_>,
        area: Rect,
        panel: &Panel,
    ) -> Rect {
        let surface = match panel {
            Panel::List { .. } => {
                let marker = match self.names_view.shown {
                    Shown::All => "═+;",
                    Shown::Names => "═-;",
                    Shown::Comments => "═;;",
                };
                centered_table(
                    frame,
                    area,
                    area.width.saturating_sub(8).max(36),
                    area.height.saturating_sub(4).max(10),
                    Line::from(marker),
                    Line::from(escaped_text(&self.names_view.filter)).centered(),
                )
            }
            Panel::Text {
                kind: TextAnnotation::Name,
                id,
                ..
            } => {
                let target = id
                    .and_then(|id| self.editor.annotation_range(id))
                    .map_or(self.editor.cursor(), |range| range.offset)
                    .get();
                let title = if target > u64::from(u32::MAX) {
                    format!(" Name at offset {target:016X} ")
                } else {
                    format!(" Name at offset {target:08X} ")
                };
                // Ten columns narrower than the screen, as in HIEW 8.63.
                dialog_surface_layout(
                    frame,
                    area,
                    area.width.saturating_sub(10).max(36),
                    5,
                    Line::from(title).centered(),
                    PANEL,
                )
            }
            Panel::Text {
                kind,
                domain,
                error,
                ..
            } => {
                let label = match domain {
                    AnnotationDomain::File => "File offset",
                    AnnotationDomain::Virtual => "Virtual address",
                    AnnotationDomain::Slice => "Slice offset",
                };
                centered_table(
                    frame,
                    area,
                    area.width.saturating_sub(10).max(36),
                    if error.is_empty() { 5 } else { 6 },
                    Line::from(format!(" {kind:?}   {label} ")).centered(),
                    Line::from(" Enter Apply   F1 Help   Esc Cancel ").centered(),
                )
            }
            Panel::Color { attribute, .. } => palette_surface(
                frame,
                area,
                Line::from(self.mark_palette_title()).centered(),
                Line::styled(format!("Color: {attribute:02X}"), dos_style(*attribute)).centered(),
            ),
            Panel::Reconcile { .. } => {
                dialog_surface_layout(frame, area, 72, 7, "Reconcile annotation revision", PANEL)
            }
            Panel::Leave(_) => {
                dialog_surface_layout(frame, area, 72, 6, "Unsaved annotations", PANEL)
            }
        };
        let body = surface.content;
        let line = |frame: &mut Frame<'_>, index, text: &str, style| {
            if index < body.height {
                frame.render_widget(Paragraph::new(text).style(style), row(body, index));
            }
        };
        match panel {
            Panel::List {
                selected,
                search,
                prompt,
                ..
            } => {
                let rows = self.name_rows();
                let visible = usize::from(body.height.max(1));
                let start = (*selected + 1).saturating_sub(visible);
                let wide = rows
                    .iter()
                    .any(|row| row.address.0.unsigned_abs() > u128::from(u32::MAX));
                for (index, entry) in rows.iter().enumerate().skip(start).take(visible) {
                    let marker = self.title_address_marker(entry.address.1);
                    let address = display_address(entry.address.0, marker, wide);
                    let kind = if entry.comment { ';' } else { ' ' };
                    let style = if index == *selected {
                        FOCUSED_ROW
                    } else if entry.stale {
                        HEADER.fg(Color::Gray)
                    } else {
                        HEADER.fg(Color::Blue)
                    };
                    // HIEW 8.63 starts the row with the address marker.
                    let text = format!("{address} {kind}{}", entry.text);
                    line(frame, (index - start) as u16, &text, style);
                }
                // The typed letters go on the row below the frame.
                let field = Rect::new(
                    body.x,
                    body.bottom().saturating_add(1),
                    body.width.min(SEARCH_CELLS as u16),
                    1,
                )
                .intersection(area);
                if !search.is_empty() && !field.is_empty() {
                    let fill = "░".repeat(SEARCH_CELLS.saturating_sub(search.chars().count()));
                    frame.render_widget(
                        Paragraph::new(format!("{}{fill}", escaped_text(search))).style(HEADER),
                        field,
                    );
                }
                match prompt {
                    Some(ListPrompt::Filter(input)) => {
                        let body = dimmed_dialog_layout(
                            frame,
                            area,
                            48,
                            5,
                            Line::from("Enter filter").centered(),
                            PANEL,
                        )
                        .content;
                        render_prompt_field(frame, body, input);
                    }
                    Some(ListPrompt::Shift(input)) => {
                        let title = if self.names_local() {
                            " Shift locals "
                        } else {
                            " Shift globals "
                        };
                        let body = dimmed_dialog_layout(
                            frame,
                            area,
                            23,
                            5,
                            Line::from(title).centered(),
                            PANEL,
                        )
                        .content;
                        render_prompt_field(frame, body, input);
                    }
                    Some(ListPrompt::Clear) => {
                        render_dimmed_question(frame, area, "Names are changed. Save to file ?");
                    }
                    Some(ListPrompt::Message(text)) => {
                        render_message(frame, area, &escaped_text(text));
                    }
                    None => {}
                }
            }
            Panel::Text {
                kind: TextAnnotation::Name,
                input,
                error,
                ..
            } => {
                // A shaded field with one blank cell on each side.
                let field = row(body, 0).inner(ratatui::layout::Margin::new(1, 0));
                if body.height > 0 {
                    render_edit_field(
                        frame,
                        field,
                        &input.text(),
                        Some(input.caret()),
                        ACTIVE_SEARCH_FIELD,
                        true,
                    );
                }
                if !error.is_empty() {
                    let notice = row(area, area.height.saturating_sub(2));
                    frame.render_widget(ratatui::widgets::Clear, notice);
                    frame.render_widget(
                        Paragraph::new(escaped_text(error))
                            .style(super::render::BASE.fg(Color::Yellow)),
                        notice,
                    );
                }
            }
            Panel::Text {
                input, error, help, ..
            } => {
                if body.height > 0 {
                    render_edit_field(
                        frame,
                        row(body, 0),
                        &input.text(),
                        help.is_none().then(|| input.caret()),
                        ACTIVE_SEARCH_FIELD,
                        false,
                    );
                }
                line(frame, 1, &escaped_text(error), HEADER);
            }
            Panel::Color { .. } => {
                let table = self.text.encoding.hex_table();
                let columns: String = (0..16).map(|low| format!("{low:02X} ")).collect();
                line(frame, 0, &format!("    {columns}"), PANEL);
                for high in 0..16u8 {
                    let glyphs: String = (0..16u8)
                        .map(|low| format!("  {}", table.byte_glyph(high << 4 | low)))
                        .collect();
                    line(
                        frame,
                        u16::from(high) + 1,
                        &format!(" {high:X}0{glyphs} "),
                        PANEL,
                    );
                }
            }
            Panel::Reconcile { .. } => {
                line(
                    frame,
                    0,
                    "The sidecar describes another file revision.",
                    PANEL,
                );
                line(
                    frame,
                    1,
                    "Keep its entries stale for manual reattachment.",
                    PANEL,
                );
                line(
                    frame,
                    2,
                    "Saved bookmarks from that revision will be omitted.",
                    PANEL,
                );
                line(frame, 3, "Y Continue   N Cancel", PANEL);
            }
            Panel::Leave(_) => {
                line(
                    frame,
                    0,
                    "The current annotation changes are only in memory.",
                    PANEL,
                );
                line(
                    frame,
                    1,
                    "S Save and continue   D Discard and continue   Esc Stay",
                    PANEL,
                );
            }
        }
        surface.close
    }

    /// The user's name and comment at the cursor, then the label of a visible
    /// extension mark. The extension's ID keeps its text apart from the user's.
    pub(super) fn cursor_notes(&self) -> CursorNotes {
        let mut notes = CursorNotes::default();
        if self.editor.is_editing() {
            return notes;
        }
        let offset = self.editor.cursor().get();
        for entry in self.editor.annotations().entries().iter().rev() {
            if entry.anchor.offset == offset
                && entry
                    .anchor
                    .resolve(self.editor.document().len(), self.editor.executable())
                    .is_some()
            {
                let text = |text: &str| format!("{}{}", owner_prefix(entry), escaped_text(text));
                match &entry.value {
                    AnnotationValue::Name(name) if notes.name.is_none() => {
                        notes.name = Some(text(name));
                    }
                    AnnotationValue::Comment(comment) if notes.comment.is_none() => {
                        notes.comment = Some(format!("; {}", text(comment)));
                    }
                    _ => {}
                }
            }
            if notes.name.is_some() && notes.comment.is_some() {
                break;
            }
        }
        notes.mark = self
            .editor
            .extension_label(self.editor.cursor())
            .map(|(owner, label)| format!("[{owner}] {}", escaped_text(label)));
        notes
    }

    /// HIEW 8.63 prints the name and comment of the byte under the cursor over
    /// the Hex rows, black on gray, from the column after the row address. The
    /// two rows start four rows below the cursor, or four rows above it when
    /// they would pass the last row. The text stops two cells before the edge.
    pub(super) fn render_hex_notes(
        &self,
        frame: &mut Frame<'_>,
        body: Rect,
        column: usize,
        notes: &CursorNotes,
    ) {
        let lines: Vec<&str> = [notes.name.as_deref(), notes.comment.as_deref()]
            .into_iter()
            .flatten()
            .collect();
        if lines.is_empty() {
            return;
        }
        let Some(cursor) = self.editor.cursor().get().checked_sub(self.top) else {
            return;
        };
        let cursor_row = cursor / self.bytes_per_row.max(1) as u64;
        let height = u64::from(body.height);
        if cursor_row >= height {
            return;
        }
        let first = if cursor_row + 5 < height {
            cursor_row + 4
        } else if let Some(row) = cursor_row.checked_sub(4) {
            row
        } else {
            return;
        };
        let end = body.width.saturating_sub(2);
        let Some(room) = u16::try_from(column)
            .ok()
            .and_then(|column| end.checked_sub(column))
            .filter(|room| *room > 0)
        else {
            return;
        };
        for (index, line) in lines.into_iter().enumerate() {
            let y = first + index as u64;
            if y >= height {
                break;
            }
            let text: String = line.chars().take(usize::from(room)).collect();
            let width = text.chars().count() as u16;
            frame.render_widget(
                Paragraph::new(text).style(PANEL),
                Rect::new(body.x + (end - room), body.y + y as u16, width, 1),
            );
        }
    }

    /// The palette shows the characters of the Hex table and names it.
    fn mark_palette_title(&self) -> String {
        match self.text.encoding.hex_table() {
            HexTable::Mapping(table) => table.name().to_owned(),
            _ => "As Is".to_owned(),
        }
    }

    pub(super) fn annotation_save_message(&mut self, message: String) {
        if let Some(Dialog::Annotations(Panel::List { prompt, .. })) = &mut self.dialog {
            *prompt = Some(ListPrompt::Message(message));
        } else {
            self.notice(escaped_text(&message));
        }
    }
}

/// The name and comment of the byte under the cursor, and the label of a
/// visible extension mark there.
#[derive(Default)]
pub(super) struct CursorNotes {
    name: Option<String>,
    comment: Option<String>,
    mark: Option<String>,
}

impl CursorNotes {
    /// The extension mark alone. Hex shows the name and comment over its rows.
    pub(super) fn mark(&self) -> Option<String> {
        self.mark.clone()
    }

    /// Everything on one status line, as Text and Decode show it.
    pub(super) fn joined(&self) -> Option<String> {
        let parts: Vec<&str> = [&self.name, &self.comment, &self.mark]
            .into_iter()
            .flatten()
            .map(String::as_str)
            .collect();
        (!parts.is_empty()).then(|| parts.join("  "))
    }
}

/// Names the extension an entry came from, as its marks do.
fn owner_prefix(entry: &Annotation) -> String {
    entry
        .owner
        .as_ref()
        .map_or_else(String::new, |owner| format!("[{owner}] "))
}

/// A user color first; otherwise an underline for a visible extension mark, in
/// the color the extension chose.
/// The field of a Names prompt, one cell inside the frame and filled with
/// shaded cells after the text, with the caret on it.
fn render_prompt_field(frame: &mut Frame<'_>, body: Rect, input: &Field<char>) {
    if body.height == 0 || body.width <= 2 {
        return;
    }
    let field = Rect::new(body.x + 1, body.y, body.width - 2, 1);
    let shown: String = escaped_text(&input.text())
        .chars()
        .take(usize::from(field.width))
        .collect();
    let fill = "░".repeat(usize::from(field.width).saturating_sub(shown.chars().count()));
    frame.render_widget(
        Paragraph::new(format!("{shown}{fill}")).style(ACTIVE_SEARCH_FIELD),
        field,
    );
    let caret = u16::try_from(input.caret()).unwrap_or(u16::MAX);
    frame.set_cursor_position((field.x.saturating_add(caret.min(field.width)), field.y));
}

/// Whether `text` matches a Names filter: `*` stands for any run of
/// characters and `?` for one. Letters match in either case, and an empty
/// filter matches everything.
fn wildcard_match(pattern: &str, text: &str) -> bool {
    let pattern: Vec<char> = pattern.chars().map(|c| c.to_ascii_lowercase()).collect();
    let text: Vec<char> = text.chars().map(|c| c.to_ascii_lowercase()).collect();
    if pattern.is_empty() {
        return true;
    }
    let (mut p, mut t) = (0, 0);
    let mut star = None;
    while t < text.len() {
        if pattern.get(p).is_some_and(|&c| c == '?' || c == text[t]) {
            p += 1;
            t += 1;
        } else if pattern.get(p) == Some(&'*') {
            star = Some((p, t));
            p += 1;
        } else if let Some((at, from)) = star {
            // Let the last star take one more character.
            p = at + 1;
            t = from + 1;
            star = Some((at, from + 1));
        } else {
            return false;
        }
    }
    pattern[p..].iter().all(|&c| c == '*')
}

/// The first row whose text starts with `prefix`, in either case.
fn first_match(rows: &[NameRow], prefix: &str) -> Option<usize> {
    rows.iter().position(|row| {
        let mut text = row.text.chars();
        prefix
            .chars()
            .all(|c| text.next().is_some_and(|t| t.eq_ignore_ascii_case(&c)))
    })
}

/// A signed hexadecimal distance, such as `+0`, `2` or `-10`.
fn parse_distance(text: &str) -> Option<i64> {
    let text = text.trim();
    let (negative, digits) = match text.strip_prefix('-') {
        Some(digits) => (true, digits),
        None => (false, text.strip_prefix('+').unwrap_or(text)),
    };
    if digits.is_empty() || !digits.chars().all(|c| c.is_ascii_hexdigit()) {
        return None;
    }
    let magnitude = u64::from_str_radix(digits, 16).ok()?;
    if negative {
        0i64.checked_sub_unsigned(magnitude)
    } else {
        i64::try_from(magnitude).ok()
    }
}

pub(super) fn byte_mark_style<S: ByteSource>(
    editor: &Editor<S>,
    style: Style,
    position: FileOffset,
) -> Style {
    match editor.annotation_color(position) {
        // Light cyan is also the normal byte foreground in all three views.
        Some(SavedColor::Named(MarkColor::Cyan)) => HEADER,
        Some(SavedColor::Named(color)) => mark_style(style, color),
        // A palette attribute sets both colors, as HIEW draws it.
        Some(SavedColor::Attribute(attribute)) => dos_style(attribute),
        None if editor.extension_mark(position) => {
            let color = editor.extension_color(position);
            color
                .map_or(style, |color| mark_style(style, color))
                .add_modifier(Modifier::UNDERLINED)
        }
        None => style,
    }
}

pub(super) fn mark_style(style: Style, color: MarkColor) -> Style {
    style.fg(match color {
        MarkColor::Yellow => Color::LightYellow,
        MarkColor::Cyan => Color::LightCyan,
        MarkColor::Green => Color::LightGreen,
        MarkColor::Magenta => Color::LightMagenta,
    })
}

pub(super) fn load(
    ui: &mut Ui<FileSource>,
    terminal: &mut ratatui::Terminal<super::EditorBackend<impl Write>>,
    guard: &mut super::TerminalGuard,
    deferred: &mut std::collections::VecDeque<KeyEvent>,
) -> io::Result<()> {
    ui.annotation_visit.checked = true;
    let source = ui.editor.document().source();
    let path = storage::sidecar_path(source.path());
    match std::fs::symlink_metadata(path) {
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(()),
        _ => {}
    }
    let result = revision_work(terminal, guard, deferred, |canceled| {
        storage::load(source, canceled)
    })?;
    match result {
        Some(Ok(Some(loaded))) => {
            let storage::Metadata {
                mut annotations,
                bookmarks,
                text_profile,
            } = loaded.metadata;
            ui.annotation_visit.stamp = loaded.stamp;
            ui.annotation_visit.stale = loaded.stale;
            if loaded.stale {
                annotations.mark_stale();
                ui.notice("Stale annotations. Open Names with F12 in Hex or Decode, then Ctrl-F4.");
            } else {
                if let Some(bookmarks) = bookmarks
                    && let Err(error) = ui.editor.restore_bookmarks(bookmarks)
                {
                    ui.notice(error.to_string());
                }
                if let Some(profile) = text_profile {
                    ui.text.encoding.restore_annotation_profile(profile);
                }
            }
            if let Err(error) = ui.editor.replace_annotations(annotations) {
                ui.notice(error.to_string());
            }
        }
        None => ui.notice("Annotation verification canceled. Reopen to load the sidecar."),
        Some(Ok(None)) => {}
        Some(Err(error)) => ui.notice(format!("Annotation sidecar ignored: {error}")),
    }
    Ok(())
}

pub(super) fn save(
    ui: &mut Ui<FileSource>,
    terminal: &mut ratatui::Terminal<super::EditorBackend<impl Write>>,
    guard: &mut super::TerminalGuard,
    deferred: &mut std::collections::VecDeque<KeyEvent>,
) -> io::Result<Result<(), String>> {
    if ui.annotation_visit.stale {
        return Ok(Err(
            "Use F12 then Ctrl-F4 to reconcile the stale sidecar".into()
        ));
    }
    if ui.editor.is_editing() || ui.editor.document().is_dirty() {
        return Ok(Err("Finish editing before saving annotations".into()));
    }
    let source = ui.editor.document().source();
    let revision = match revision_work(terminal, guard, deferred, |canceled| {
        storage::Revision::capture(source, canceled)
    })? {
        Some(Ok(revision)) => revision,
        Some(Err(error)) => return Ok(Err(error.to_string())),
        None => return Ok(Err("Annotation save canceled".into())),
    };
    let metadata = storage::Metadata {
        annotations: ui.editor.annotations().clone(),
        bookmarks: ui.editor.persistent_bookmarks().cloned(),
        text_profile: ui
            .editor
            .persistent_bookmarks()
            .map(|_| ui.text.encoding.annotation_profile()),
    };
    let result = storage::save(source, &ui.annotation_visit.stamp, revision, &metadata);
    Ok(match result {
        Ok(publication) => {
            ui.annotation_visit.stamp = publication.stamp;
            ui.annotation_visit.dirty = false;
            publication.sync_error.map_or(Ok(()), |error| {
                Err(format!(
                    "Sidecar was replaced, but directory sync failed: {error}"
                ))
            })
        }
        Err(error) => Err(error.to_string()),
    })
}

fn revision_work<T: Send>(
    terminal: &mut ratatui::Terminal<super::EditorBackend<impl Write>>,
    guard: &mut super::TerminalGuard,
    deferred: &mut std::collections::VecDeque<KeyEvent>,
    operation: impl FnOnce(&dyn Fn() -> bool) -> io::Result<T> + Send,
) -> io::Result<Option<io::Result<T>>> {
    use super::render::{FilePreparation, render_file_preparation};
    let resumed = std::cell::Cell::new(false);
    guard.set_input_caret(false)?;
    terminal
        .draw(|frame| render_file_preparation(frame, None, FilePreparation::Annotations, false))?;
    let result = super::save::prepare_cancellable_with_events(
        |canceled| operation(&|| canceled.load(std::sync::atomic::Ordering::Acquire)),
        |timeout| guard.poll_worker_event(timeout, &resumed),
        |canceled| {
            super::redraw_after_worker_resume(terminal, &resumed)?;
            terminal.draw(|frame| {
                render_file_preparation(frame, None, FilePreparation::Annotations, canceled)
            })?;
            Ok(())
        },
        deferred,
    )?;
    super::redraw_after_worker_resume(terminal, &resumed)?;
    Ok(result)
}
