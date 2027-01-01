use std::collections::{BTreeMap, BTreeSet};
use std::io::{self, Write};

use hiewbie::file::{FileSource, annotations as storage};
use hiewbie_core::annotations::{
    Annotation, AnnotationAnchor, AnnotationDialog, AnnotationDomain, AnnotationText,
    AnnotationValue, Annotations, MAX_ANNOTATION_TEXT, MarkColor, SavedColor, TextAnnotation,
    name_transfer::{ImportedNames, NamePreview},
};
use hiewbie_core::symbols::undecorated_name;
use hiewbie_core::{ByteSource, Command, Editor, FileName, FileOffset};
use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use ratatui::layout::Rect;
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::{Frame, widgets::Paragraph};

use super::field::{Field, check_paste};
use super::help::{Help, HelpTopic};
use super::modal_keys::{self, Bar, Binding, HELP_KEYS};
use super::name_transfer::{Prompt, PromptAction, Request, Transfer};
use super::render::{
    ACTIVE_SEARCH_FIELD, FOCUSED_ROW, HEADER, PANEL, centered_offset_menu, centered_table,
    dialog_surface_layout, dimmed_dialog_at, dimmed_dialog_layout, dos_style, palette_surface,
    popup, render_answers, render_dimmed_question, render_edit_field, render_message,
    render_plain_question, render_question, row,
};
use super::symbol_info::SymbolInfo;
use super::text_encoding::HexTable;
use super::{
    AnalysisPreparation, Dialog, NamesFor, Ui, UiAction, escaped_text, is_control_char,
    unsafe_terminal_character,
};
use crate::settings::cursor::CaretMode;
use hiewbie_core::listing::display_address;

/// The two cells before the color name of a color mark in Names.
const SWATCH: &str = "■■";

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
    /// The names and comments as the sidecar, F10 Load or F11 Store left
    /// them. F8 asks to save the names when they differ.
    stored: Vec<(AnnotationAnchor, AnnotationValue)>,
    /// The Names file that F10 Load or F11 Store used last, for the sidecar.
    names_file: Option<storage::NamesFile>,
    /// The same as the sidecar holds it.
    saved_names_file: Option<storage::NamesFile>,
}

/// The names and comments that a HIEW Names file holds.
fn texts(annotations: &Annotations) -> Vec<(AnnotationAnchor, AnnotationValue)> {
    annotations
        .entries()
        .iter()
        .filter(|entry| entry.value.text().is_some())
        .map(|entry| (entry.anchor, entry.value.clone()))
        .collect()
}

impl Visit {
    /// Takes the current names and comments as the saved ones.
    pub(super) fn stored(&mut self, annotations: &Annotations) {
        self.stored = texts(annotations);
    }

    pub(super) fn is_stale(&self) -> bool {
        self.stale
    }

    #[cfg(test)]
    pub(super) fn names_file(&self) -> Option<&storage::NamesFile> {
        self.names_file.as_ref()
    }

    /// Whether Ctrl+F10 has something to write. The path of a Names file
    /// alone does not ask to be saved on exit.
    pub(super) fn needs_save(&self) -> bool {
        self.dirty || self.names_file != self.saved_names_file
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

/// The kinds of entry that Names lists. Ctrl+F2 cycles them, and the top
/// frame names the kind after HIEW's marker (H22-15).
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub(super) enum Kinds {
    #[default]
    All,
    /// Names and comments, without color marks.
    Names,
    Colors,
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
    kinds: Kinds,
    order: Order,
    filter: String,
    /// The path entered last for `.names` files and for NAMET files.
    paths: [Option<String>; 2],
    /// The names of the file at the addresses that the user named, by which
    /// F9 and the typed letters find a row too.
    file_names: BTreeMap<FileOffset, Vec<FileName>>,
    /// What `file_names` was read for.
    read: Option<NamesKey>,
}

/// The file revision, whether the file is raw, the member of a universal file
/// and the addresses with a name of the user.
type NamesKey = (
    u64,
    bool,
    Option<hiewbie_core::formats::FileRange>,
    BTreeSet<FileOffset>,
);

pub(super) enum Panel {
    List {
        /// The selected row of the shown entries.
        selected: usize,
        /// The first shown row.
        top: usize,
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
        /// The names of the file at the address, above the field.
        file_names: Vec<FileName>,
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
    /// A document without a sidecar has HIEW's `<file>.names` (H22-17) or a
    /// linker map beside it.
    Sibling {
        path: std::path::PathBuf,
    },
}

/// A small window over Names.
pub(super) enum ListPrompt {
    Filter(Field<char>),
    /// The distance to move the names and comments at or after an entry.
    Shift {
        input: Field<char>,
        from: u64,
    },
    /// F8 asks whether to save changed names before it clears them.
    Clear,
    /// A red message that any key closes.
    Message(String),
    /// The F6 count. HIEW 8.63 shows the rows as they were until the
    /// message closes.
    Shifted {
        message: String,
        rows: Vec<NameRow>,
    },
    /// The path prompt of the Names file keys.
    File(Box<Prompt>),
    /// F12 Import asks how far to move the records of the file.
    ImportShift {
        input: Field<char>,
        names: Box<ImportedNames>,
    },
    /// The lines that F12 Import skips, then the count of added records. The
    /// records are added when the count closes.
    Imported {
        report: Option<Vec<String>>,
        /// The first report line shown. Hiewbie scrolls a report that does
        /// not fit (H22-16).
        top: usize,
        preview: Box<NamePreview>,
        count: usize,
    },
    /// A failed Names file key. F10 and F11 also show the typed path in a
    /// green box above the message.
    FileError {
        typed: Option<String>,
        message: String,
    },
    /// Every name of the selected address. HIEW 8.63 has no such window.
    Info(Box<SymbolInfo>),
    /// Shift+F12 asks before it replaces a file.
    Overwrite {
        request: Request,
        cancel: bool,
    },
}

impl Panel {
    pub(super) fn list(selected: usize) -> Self {
        Self::List {
            selected,
            top: 0,
            search: String::new(),
            prompt: None,
            help: None,
        }
    }

    fn message(selected: usize, message: impl Into<String>) -> Self {
        Self::List {
            selected,
            top: 0,
            search: String::new(),
            prompt: Some(ListPrompt::Message(message.into())),
            help: None,
        }
    }

    pub(super) fn caret_mode(&self) -> CaretMode {
        match self {
            Self::Text { input, .. }
            | Self::List {
                prompt:
                    Some(
                        ListPrompt::Filter(input)
                        | ListPrompt::Shift { input, .. }
                        | ListPrompt::ImportShift { input, .. },
                    ),
                ..
            } => input.caret_mode(),
            Self::List {
                prompt: Some(ListPrompt::File(prompt)),
                ..
            } => prompt.caret_mode(),
            _ => CaretMode::Overwrite,
        }
    }

    pub(super) fn has_caret(&self) -> bool {
        matches!(
            self,
            Self::Text { .. }
                | Self::List {
                    prompt: Some(
                        ListPrompt::Filter(_)
                            | ListPrompt::Shift { .. }
                            | ListPrompt::ImportShift { .. }
                            | ListPrompt::File(_)
                    ),
                    help: None,
                    ..
                }
        )
    }

    /// The open path prompt of a Names file key.
    pub(super) fn file_prompt(&mut self) -> Option<&mut Prompt> {
        match self {
            Self::List {
                prompt: Some(ListPrompt::File(prompt)),
                ..
            } => Some(prompt),
            _ => None,
        }
    }

    /// Opens a window over the list.
    pub(super) fn set_prompt(&mut self, next: Option<ListPrompt>) {
        if let Self::List { prompt, .. } = self {
            *prompt = next;
        }
    }

    /// Closes the window over the list and returns it.
    pub(super) fn take_prompt(&mut self) -> Option<ListPrompt> {
        match self {
            Self::List { prompt, .. } => prompt.take(),
            _ => None,
        }
    }

    pub(super) fn paste_limit(&self) -> Option<usize> {
        match self {
            Self::Text { .. } => Some(MAX_ANNOTATION_TEXT),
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
            Self::Text { input, error, .. } => {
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
                prompt: Some(ListPrompt::File(prompt)),
                help: None,
                ..
            } => prompt.paste(data),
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
            Self::List { help, .. } | Self::Color { help, .. } => Some(help),
            _ => None,
        }
    }
}

impl ListPrompt {
    fn field(&mut self) -> Option<&mut Field<char>> {
        match self {
            Self::Filter(input) | Self::Shift { input, .. } | Self::ImportShift { input, .. } => {
                Some(input)
            }
            _ => None,
        }
    }

    fn field_limit(&self) -> Option<usize> {
        match self {
            Self::Filter(_) => Some(FILTER_CELLS),
            Self::Shift { .. } | Self::ImportShift { .. } => Some(SHIFT_CELLS),
            Self::File(prompt) => Some(prompt.paste_limit()),
            _ => None,
        }
    }

    /// The distance field of F6 and of F12 Import, `+0` until a key replaces it.
    fn distance() -> Field<char> {
        let mut input = Field::new("+0".chars().collect());
        input.replace_on_next_input();
        input
    }
}

#[derive(Clone, Copy)]
enum ListAction {
    Help,
    Shown,
    Kinds,
    Order(Order),
    Shift,
    Clear,
    Filter,
    /// Open the path prompt of a Names file key.
    Transfer(Transfer),
    Bookmarks,
    Reconcile,
    Reattach,
    Info,
}

/// One row of Names.
#[derive(Clone)]
pub(super) struct NameRow {
    id: u64,
    offset: Option<u64>,
    /// The address as the view shows it, and whether it is mapped.
    address: (i128, bool),
    text: String,
    comment: bool,
    /// The color of a color mark, which the row shows as a swatch.
    color: Option<SavedColor>,
    stale: bool,
    /// The names of the file at the address of a name.
    file_names: Vec<FileName>,
}

impl<S: ByteSource> Ui<S> {
    /// Open a window of F12 or Shift+F12, after the names of the file that it
    /// shows are read.
    pub(super) fn open_annotations(&mut self, dialog: AnnotationDialog) {
        let waiting = match dialog {
            AnnotationDialog::List => (!self.named_offsets().is_empty()).then_some(NamesFor::List),
            AnnotationDialog::Text(TextAnnotation::Name) => Some(NamesFor::Name),
            AnnotationDialog::Text(TextAnnotation::Comment) | AnnotationDialog::Color => None,
        };
        if waiting.is_none_or(|waiting| !self.wait_for_names(waiting)) {
            self.show_annotations(dialog);
        }
    }

    /// Let the worker read the symbol tables first, unless that was done.
    pub(super) fn wait_for_names(&mut self, waiting: NamesFor) -> bool {
        let wait = self.cooperative_analysis && self.editor.analysis_preparation_needed(true);
        if wait {
            self.analysis_canceled_generation = None;
            self.analysis_preparation = Some(AnalysisPreparation::Names(waiting));
        }
        wait
    }

    /// Go on with what waited for the names of the file.
    pub(super) fn complete_names_preparation(&mut self, waiting: NamesFor) {
        match waiting {
            NamesFor::List => self.show_annotations(AnnotationDialog::List),
            NamesFor::OpenList => {}
            NamesFor::Name => {
                self.show_annotations(AnnotationDialog::Text(TextAnnotation::Name));
            }
            NamesFor::Goto => {
                let prompt = self
                    .dialog
                    .take_if(|dialog| matches!(dialog, Dialog::Input(_)));
                if let Some(Dialog::Input(input)) = prompt {
                    self.submit_goto(input);
                }
            }
        }
    }

    /// Names that a key of the open list brought need the symbol tables too.
    /// After Esc the list stays without the names of the file.
    pub(super) fn prepare_open_names(&mut self) {
        let generation = self.editor.document().generation();
        if self.analysis_canceled_generation != Some(generation)
            && matches!(self.dialog, Some(Dialog::Annotations(Panel::List { .. })))
            && !self.named_offsets().is_empty()
        {
            self.wait_for_names(NamesFor::OpenList);
        }
    }

    fn show_annotations(&mut self, dialog: AnnotationDialog) {
        if matches!(dialog, AnnotationDialog::List) {
            self.read_file_names();
        }
        self.dialog = Some(Dialog::Annotations(match dialog {
            AnnotationDialog::List => {
                // HIEW 8.63 selects the entry at the cursor, or else the first.
                let cursor = self.editor.cursor().get();
                let selected = self
                    .name_rows()
                    .iter()
                    .position(|row| !row.stale && row.offset == Some(cursor))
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

    /// The places that have a name of the user or of an extension.
    fn named_offsets(&self) -> BTreeSet<FileOffset> {
        self.editor
            .annotations()
            .entries()
            .iter()
            .filter(|entry| matches!(entry.value, AnnotationValue::Name(_)))
            .filter_map(|entry| self.editor.annotation_range(entry.id))
            .map(|range| range.offset)
            .collect()
    }

    /// Take the names of the file at the addresses of the entries, unless
    /// that was done.
    pub(super) fn read_file_names(&mut self) {
        let wanted = self.named_offsets();
        let unread = self.cooperative_analysis && self.editor.analysis_preparation_needed(true);
        if wanted.is_empty() || unread {
            self.names_view.file_names.clear();
            self.names_view.read = None;
            return;
        }
        self.editor.refresh_symbols();
        let key = (
            self.editor.document().generation(),
            self.editor.decode_context().raw,
            self.editor.executable().map(|image| image.slice),
            wanted,
        );
        if self.names_view.read.as_ref() != Some(&key) {
            self.names_view.file_names = self.editor.file_names(&key.3);
            self.names_view.read = Some(key);
        }
    }

    fn annotation_text_panel(&mut self, kind: TextAnnotation) -> Panel {
        let cursor = self.editor.cursor();
        let file_names = match kind {
            TextAnnotation::Name => self.editor.file_names(&BTreeSet::from([cursor])),
            TextAnnotation::Comment => BTreeMap::new(),
        };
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
        let mut input = Field::new(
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
            file_names: file_names.into_values().flatten().collect(),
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
                let (comment, color, text) = match &entry.value {
                    AnnotationValue::Name(text) => (
                        false,
                        None,
                        format!("{}{}", owner_prefix(entry), escaped_text(text)),
                    ),
                    AnnotationValue::Comment(text) => (
                        true,
                        None,
                        format!("{}{}", owner_prefix(entry), escaped_text(text)),
                    ),
                    AnnotationValue::Color(color) => (
                        false,
                        Some(*color),
                        format!("{}  length {:X}", color.label(), entry.anchor.length),
                    ),
                };
                let shown = match view.shown {
                    Shown::All => true,
                    Shown::Names => !comment,
                    Shown::Comments => comment,
                };
                let kind = match view.kinds {
                    Kinds::All => true,
                    Kinds::Names => color.is_none(),
                    Kinds::Colors => color.is_some(),
                };
                let offset = entry.anchor.offset;
                let file_names = offset
                    .filter(|_| matches!(entry.value, AnnotationValue::Name(_)))
                    .and_then(|offset| view.file_names.get(&FileOffset::new(offset)))
                    .cloned()
                    .unwrap_or_default();
                let matches = |text: &str| wildcard_match(&view.filter, text);
                if !shown
                    || !kind
                    || !matches(&text) && !file_names.iter().any(|name| matches(&name.text))
                {
                    return None;
                }
                let address = match offset {
                    Some(offset) if offset < length => {
                        self.editor.presentation_address(FileOffset::new(offset))
                    }
                    Some(offset) => (i128::from(offset), false),
                    None => {
                        let address = entry.anchor.address;
                        let shown = self.editor.unit_address(address, true);
                        (i128::from(shown.unwrap_or(address)), true)
                    }
                };
                Some(NameRow {
                    id: entry.id,
                    offset,
                    address,
                    text,
                    comment,
                    color,
                    stale: self.editor.annotation_range(entry.id).is_none()
                        && entry
                            .anchor
                            .virtual_only(self.editor.executable())
                            .is_none(),
                    file_names,
                })
            })
            .collect();
        match view.order {
            // HIEW 8.63 ignores the letter case.
            Order::Name => rows.sort_by_cached_key(|row| row.text.to_ascii_lowercase()),
            Order::Global => rows.sort_by_key(|row| row.offset),
            Order::Local => rows.sort_by_key(|row| row.address.0),
        }
        rows
    }

    /// The window with every name of a row of Names.
    fn name_info(&self, row: &NameRow) -> SymbolInfo {
        let title = match (row.color, row.comment) {
            (Some(_), _) => " Color ",
            (None, true) => " Comment ",
            (None, false) => " Name ",
        };
        let marker = self.title_address_marker(row.address.1);
        let shown = |address: i128, marker| {
            let wide = address.unsigned_abs() > u128::from(u32::MAX);
            display_address(address, marker, wide).trim().to_owned()
        };
        let offset = row
            .offset
            .filter(|_| row.address.1)
            .map(|offset| shown(offset.into(), ' '));
        let mut entries = self.editor.annotations().entries().iter();
        let source = entries.find(|entry| entry.id == row.id);
        let mut rows = vec![
            ("Text", row.text.clone()),
            ("Source", source.map(Annotation::source).unwrap_or_default()),
            ("Address", shown(row.address.0, marker)),
            ("Offset", offset.unwrap_or_default()),
        ];
        for name in &row.file_names {
            rows.push((name.kind.label(), escaped_text(&name.text)));
            rows.push(("C++", undecorated_name(&name.text).unwrap_or_default()));
        }
        SymbolInfo::new(title, rows)
    }

    /// Bytes of one address of the list, which Shift counts in: a `unit=`
    /// decoder shows words.
    fn names_unit(&self, local: bool) -> i64 {
        let shown =
            self.editor.display_base().delta() == 0 && self.editor.unit_address(0, local).is_some();
        let unit = if shown { self.editor.address_unit() } else { 1 };
        i64::try_from(unit).unwrap_or(1)
    }

    /// Whether Names shows local addresses, so that F3 sorts and F6 shifts them.
    fn names_local(&self) -> bool {
        let length = self.editor.document().len();
        self.editor
            .annotations()
            .entries()
            .iter()
            .any(|entry| match entry.anchor.offset {
                Some(offset) => {
                    let offset = FileOffset::new(offset);
                    offset.get() < length && self.editor.presentation_address(offset).1
                }
                None => entry
                    .anchor
                    .virtual_only(self.editor.executable())
                    .is_some(),
            })
    }

    fn annotation_bindings(&self, selected: Option<&NameRow>) -> [Binding<ListAction>; 17] {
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
                .documented("Move the names and comments from the selected one on by a distance")
                .disabled_if(!texts || selected.is_none(), no_texts),
            Binding::new(8, "Clear", ListAction::Clear)
                .documented("Remove every name and comment")
                .disabled_if(!texts, no_texts),
            Binding::new(9, "Filter", ListAction::Filter)
                .documented("Filter with * and ?; names also match by the file's names"),
            Binding::new(10, "Load", ListAction::Transfer(Transfer::Load))
                .documented("Replace the names and comments with a HIEW .names file")
                .disabled_if(stale, transfer_unavailable),
            Binding::new(11, "Store", ListAction::Transfer(Transfer::Store))
                .documented("Write the names and comments to a HIEW .names file")
                .disabled_if(
                    stale || !texts,
                    if stale {
                        transfer_unavailable
                    } else {
                        no_texts
                    },
                ),
            Binding::new(12, "Import", ListAction::Transfer(Transfer::Import))
                .documented("Add the names and comments of a NAMET file or review a linker map")
                .disabled_if(stale, transfer_unavailable),
            Binding::new(12, "Export", ListAction::Transfer(Transfer::Export))
                .modified(KeyModifiers::SHIFT)
                .documented("Write the names and comments to a NAMET or linker map file")
                .disabled_if(stale, transfer_unavailable),
            // H22-15: HIEW 8.63 leaves the Ctrl layer of Names blank.
            Binding::new(2, "Colors", ListAction::Kinds)
                .modified(KeyModifiers::CONTROL)
                .documented("Show all entries, names and comments only, or color marks only"),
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
            Binding::new(6, "Info", ListAction::Info)
                .modified(KeyModifiers::CONTROL)
                .documented("Show the entry with its source; for a name, the file's names")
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
            Panel::List {
                prompt: Some(ListPrompt::Filter(_)),
                ..
            } => modal_keys::render(frame, area, HELP_KEYS, Bar::Wide),
            Panel::List {
                prompt: Some(ListPrompt::File(prompt)),
                ..
            } => modal_keys::render(frame, area, prompt.functions(), Bar::Wide),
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

    fn names_prompt(&self, transfer: Transfer) -> ListPrompt {
        let remembered = self.names_view.paths[transfer.memory()].as_deref();
        ListPrompt::File(Box::new(Prompt::new(
            transfer,
            remembered,
            &self.source_path,
            std::env::current_dir().ok(),
        )))
    }

    /// Whether the names and comments differ from the ones the sidecar, F10
    /// Load or F11 Store left, so that F8 asks to save them first.
    pub(super) fn names_changed(&self) -> bool {
        texts(self.editor.annotations()) != self.annotation_visit.stored
    }

    /// Records the current names and comments as saved.
    pub(super) fn names_stored(&mut self) {
        self.annotation_visit.stored(self.editor.annotations());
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
                top,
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
                *top = shown_top(*selected, *top, page);
                // HIEW 8.63 turns a page of rows: Page Down selects the last
                // shown row, Page Up the first.
                let moved = match (key.code, key.modifiers) {
                    (KeyCode::Up, KeyModifiers::NONE) => Some(selected.saturating_sub(1)),
                    (KeyCode::Down, KeyModifiers::NONE) => Some((*selected + 1).min(last)),
                    (KeyCode::PageUp, KeyModifiers::NONE) => {
                        *top = top.saturating_sub(page);
                        Some(*top)
                    }
                    (KeyCode::PageDown, KeyModifiers::NONE) => {
                        *top = (*top + page).min(rows.len().saturating_sub(page));
                        Some((*top + page - 1).min(last))
                    }
                    (KeyCode::Home, KeyModifiers::NONE) => Some(0),
                    (KeyCode::End, KeyModifiers::NONE) => Some(last),
                    _ => None,
                };
                if let Some(row) = moved {
                    *selected = row;
                    *top = shown_top(*selected, *top, page);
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
                        ListAction::Kinds => {
                            self.names_view.kinds = match self.names_view.kinds {
                                Kinds::All => Kinds::Names,
                                Kinds::Names => Kinds::Colors,
                                Kinds::Colors => Kinds::All,
                            };
                        }
                        ListAction::Order(order) => self.names_view.order = order,
                        ListAction::Shift => {
                            if let Some(row) = current {
                                *prompt = Some(ListPrompt::Shift {
                                    input: ListPrompt::distance(),
                                    from: row.id,
                                });
                            }
                        }
                        ListAction::Clear if self.names_changed() => {
                            *prompt = Some(ListPrompt::Clear);
                        }
                        ListAction::Clear => {
                            if let Err(error) = self.clear_names() {
                                *prompt = Some(ListPrompt::Message(error));
                            }
                        }
                        ListAction::Filter => {
                            let mut input = Field::new(self.names_view.filter.chars().collect());
                            input.replace_on_next_input();
                            *prompt = Some(ListPrompt::Filter(input));
                        }
                        ListAction::Transfer(transfer) => {
                            *prompt = Some(self.names_prompt(transfer));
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
                        ListAction::Info => {
                            if let Some(row) = current {
                                *prompt = Some(ListPrompt::Info(Box::new(self.name_info(row))));
                            }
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
                ..
            } => {
                if cancel {
                    return UiAction::Continue;
                }
                // HIEW 8.63's name and comment prompts have no function keys.
                match (key.code, key.modifiers) {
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
            Panel::Sibling { path } => match super::save::agrees(key) {
                Some(true) => return UiAction::ImportSiblingNames(std::mem::take(path)),
                Some(false) => return UiAction::Continue,
                None => {}
            },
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
            ListPrompt::Message(_) | ListPrompt::Shifted { .. } | ListPrompt::FileError { .. } => {
                None
            }
            ListPrompt::Info(info) => info.key(key).map(|info| ListPrompt::Info(Box::new(info))),
            ListPrompt::Clear => match key.code {
                // HIEW 8.63 offers F11 Store, which clears the names after it.
                KeyCode::Char('y' | 'Y') => {
                    let mut prompt = self.names_prompt(Transfer::Store);
                    if let ListPrompt::File(prompt) = &mut prompt {
                        prompt.then_clear = true;
                    }
                    Some(prompt)
                }
                // Escape answers No: HIEW 8.63 clears the names either way.
                KeyCode::Char('n' | 'N') | KeyCode::Esc => {
                    self.clear_names().err().map(ListPrompt::Message)
                }
                _ => Some(ListPrompt::Clear),
            },
            ListPrompt::File(mut prompt) => match prompt.key(key) {
                PromptAction::Continue => Some(ListPrompt::File(prompt)),
                // Escape at the store that F8 offered still clears the names.
                PromptAction::Cancel if prompt.then_clear => {
                    self.clear_names().err().map(ListPrompt::Message)
                }
                PromptAction::Cancel => None,
                PromptAction::Browse => {
                    return (Some(ListPrompt::File(prompt)), UiAction::BrowseNamesFile);
                }
                PromptAction::Submit(request) => {
                    self.names_view.paths[request.transfer.memory()] = Some(request.typed.clone());
                    return (None, UiAction::NamesFile(request));
                }
            },
            ListPrompt::Overwrite { request, cancel } => match key.code {
                KeyCode::Up | KeyCode::Down => Some(ListPrompt::Overwrite {
                    request,
                    cancel: !cancel,
                }),
                KeyCode::Enter if !cancel => {
                    return (
                        None,
                        UiAction::NamesFile(Request {
                            replace: true,
                            ..request
                        }),
                    );
                }
                KeyCode::Enter | KeyCode::Esc => None,
                _ => Some(ListPrompt::Overwrite { request, cancel }),
            },
            // HIEW 8.63 keeps the report open at a function key.
            prompt @ ListPrompt::Imported {
                report: Some(_), ..
            } if matches!(key.code, KeyCode::F(_)) => Some(prompt),
            // H22-16: the movement keys scroll a report that does not fit.
            ListPrompt::Imported {
                report: Some(report),
                top,
                preview,
                count,
            } if key.modifiers.is_empty()
                && report.len() > report_room(self.viewport_area.height)
                && matches!(
                    key.code,
                    KeyCode::Up
                        | KeyCode::Down
                        | KeyCode::PageUp
                        | KeyCode::PageDown
                        | KeyCode::Home
                        | KeyCode::End
                ) =>
            {
                let room = report_room(self.viewport_area.height);
                let last = report.len() - room;
                let page = room.saturating_sub(1).max(1);
                let top = match key.code {
                    KeyCode::Up => top.saturating_sub(1),
                    KeyCode::Down => top + 1,
                    KeyCode::PageUp => top.saturating_sub(page),
                    KeyCode::PageDown => top + page,
                    KeyCode::Home => 0,
                    _ => last,
                }
                .min(last);
                Some(ListPrompt::Imported {
                    report: Some(report),
                    top,
                    preview,
                    count,
                })
            }
            ListPrompt::Imported {
                report: Some(_),
                preview,
                count,
                ..
            } if count != 0 => Some(ListPrompt::Imported {
                report: None,
                top: 0,
                preview,
                count,
            }),
            // The main loop adds the records and closes the window.
            prompt @ ListPrompt::Imported { .. } => {
                return (Some(prompt), UiAction::KeepImportedNames);
            }
            ListPrompt::Filter(_) | ListPrompt::Shift { .. } | ListPrompt::ImportShift { .. }
                if cancel =>
            {
                None
            }
            ListPrompt::Filter(input) if enter => {
                self.names_view.filter = input.text();
                None
            }
            ListPrompt::Shift { input, from } if enter => {
                let local = self.names_local();
                let unit = self.names_unit(local);
                let rows = self.name_rows();
                let distance = parse_distance(&input.text()).and_then(|d| d.checked_mul(unit));
                Some(match distance {
                    None => ListPrompt::Message("Invalid number".into()),
                    Some(delta) => match self.editor.shift_annotation_texts(delta, local, from) {
                        Ok(count) => {
                            if count != 0 {
                                self.annotation_visit.dirty = true;
                            }
                            ListPrompt::Shifted {
                                message: format!("{count} names has been shifted"),
                                rows,
                            }
                        }
                        Err(error) => ListPrompt::Message(error.to_string()),
                    },
                })
            }
            ListPrompt::ImportShift { input, names } if enter => {
                return match parse_distance(&input.text()) {
                    None => (
                        Some(ListPrompt::Message("Invalid number".into())),
                        UiAction::Continue,
                    ),
                    // The main loop takes the records from the window.
                    Some(delta) => (
                        Some(ListPrompt::ImportShift { input, names }),
                        UiAction::ImportNames(delta),
                    ),
                };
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
                let kinds = match self.names_view.kinds {
                    Kinds::All => "",
                    Kinds::Names => "═ Names ",
                    Kinds::Colors => "═ Colors ",
                };
                centered_table(
                    frame,
                    area,
                    area.width.saturating_sub(8).max(36),
                    area.height.saturating_sub(4).max(10),
                    Line::from(format!("{marker}{kinds}")),
                    Line::from(escaped_text(&self.names_view.filter)).centered(),
                )
            }
            Panel::Text {
                kind,
                id,
                file_names,
                ..
            } => {
                let target = id
                    .and_then(|id| self.editor.annotation_range(id))
                    .map_or(self.editor.cursor(), |range| range.offset);
                let title = format!(" {kind:?} at offset {} ", self.title_address(target).trim());
                // Ten columns narrower than the screen, as in HIEW 8.63.
                dialog_surface_layout(
                    frame,
                    area,
                    area.width.saturating_sub(10).max(36),
                    5 + Self::file_name_lines(file_names),
                    Line::from(title).centered(),
                    PANEL,
                )
            }
            Panel::Color { attribute, .. } => palette_surface(
                frame,
                area,
                Line::from(self.mark_palette_title()).centered(),
                Line::styled(format!("Color: {attribute:02X}"), dos_style(*attribute)).centered(),
            ),
            Panel::Reconcile { .. } => {
                return render_question(
                    frame,
                    area,
                    &[
                        "The sidecar describes another file revision.",
                        "Keep its entries for manual reattachment ?",
                        "Its saved bookmarks will be omitted.",
                    ],
                );
            }
            Panel::Leave(_) => {
                return render_answers(
                    frame,
                    area,
                    &["Unsaved annotations"],
                    "(S)ave or (D)iscard ?",
                );
            }
            Panel::Sibling { path } => {
                let file = path
                    .file_name()
                    .map(|name| escaped_text(&name.to_string_lossy()))
                    .unwrap_or_default();
                // The frame and its shadow take eight cells of the row.
                let question = "Import names from ";
                let room = usize::from(area.width.max(48) - 8) - question.len();
                let question = format!("{question}{}", super::symbols::arrowed(&file, room));
                return render_plain_question(frame, area, &[&question]);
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
                top,
                search,
                prompt,
                ..
            } => {
                let rows = match prompt {
                    Some(ListPrompt::Shifted { rows, .. }) => rows.clone(),
                    _ => self.name_rows(),
                };
                let visible = usize::from(body.height.max(1));
                let start = shown_top(*selected, *top, visible);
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
                    let label = if entry.offset.is_none() {
                        "[virtual] "
                    } else {
                        ""
                    };
                    let text = format!("{address} {kind}{label}{}", entry.text);
                    let at = (index - start) as u16;
                    match entry.color {
                        // H22-15: a swatch in the mark's palette attribute
                        // before its color name.
                        Some(color) if at < body.height => {
                            let spans = vec![
                                Span::raw(format!("{address} {kind}")),
                                Span::styled(SWATCH, dos_style(color.attribute())),
                                Span::raw(format!(" {}", entry.text)),
                            ];
                            frame.render_widget(
                                Paragraph::new(Line::from(spans)).style(style),
                                row(body, at),
                            );
                        }
                        _ => line(frame, at, &text, style),
                    }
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
                    Some(ListPrompt::Shift { input, .. }) => {
                        let title = if self.names_local() {
                            " Shift locals "
                        } else {
                            " Shift globals "
                        };
                        render_distance(frame, area, title, input);
                    }
                    Some(ListPrompt::ImportShift { input, .. }) => {
                        render_distance(frame, area, " Shift offsets ", input);
                    }
                    Some(ListPrompt::File(prompt)) => {
                        prompt.render(frame, area);
                    }
                    Some(ListPrompt::Imported {
                        report: Some(report),
                        top,
                        ..
                    }) => render_import_report(frame, area, report, *top),
                    Some(ListPrompt::Imported { count, .. }) => {
                        render_message(frame, area, &format!("{count} names are imported"));
                    }
                    Some(ListPrompt::FileError { typed, message }) => {
                        if let Some(typed) = typed {
                            render_file_box(frame, area, &escaped_text(typed));
                        }
                        render_message(frame, area, &escaped_text(message));
                    }
                    Some(ListPrompt::Overwrite { cancel, .. }) => {
                        render_overwrite_menu(frame, area, *cancel);
                    }
                    Some(ListPrompt::Info(info)) => info.render(frame, area),
                    Some(ListPrompt::Clear) => {
                        render_dimmed_question(frame, area, "Names are changed. Save to file ?");
                    }
                    Some(ListPrompt::Message(text) | ListPrompt::Shifted { message: text, .. }) => {
                        render_message(frame, area, &escaped_text(text));
                    }
                    None => {}
                }
            }
            Panel::Text {
                input,
                error,
                file_names,
                ..
            } => {
                // The field stays in a low window, and the names give way.
                let above = Self::file_name_lines(file_names).min(body.height.saturating_sub(1));
                if above > 0 {
                    let room = usize::from(body.width.saturating_sub(2));
                    let shown = usize::from(above) - 1;
                    for (index, name) in file_names.iter().take(shown).enumerate() {
                        let text = format!("{}: {}", name.kind.label(), escaped_text(&name.text));
                        let text = super::symbols::arrowed(&text, room);
                        line(frame, index as u16, &format!(" {text}"), PANEL);
                    }
                    line(frame, above - 1, " User-defined name:", PANEL);
                }
                // A shaded field with one blank cell on each side.
                let field = row(body, above).inner(ratatui::layout::Margin::new(1, 0));
                if body.height > above {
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
            Panel::Reconcile { .. } | Panel::Leave(_) | Panel::Sibling { .. } => {}
        }
        surface.close
    }

    /// The lines above the field of a name: up to three names of the file and
    /// the label of the field. HIEW's window has the field alone.
    fn file_name_lines(names: &[FileName]) -> u16 {
        match names.len() {
            0 => 0,
            count => count.min(3) as u16 + 1,
        }
    }

    /// The user's name and comment at the cursor, then the label of a visible
    /// extension mark. The extension's ID keeps its text apart from the user's.
    pub(super) fn cursor_notes(&self) -> CursorNotes {
        let mut notes = CursorNotes::default();
        // HIEW 8.63 also shows the name of an export or a Mach-O symbol in Hex,
        // edit included.
        if self.editor.mode() == hiewbie_core::ViewMode::Hex
            && let Some(export) = self.editor.cursor_name()
        {
            notes.name = Some(escaped_text(&export.text));
        }
        if self.editor.is_editing() && self.editor.mode() != hiewbie_core::ViewMode::Hex {
            return notes;
        }
        let export = notes.name.take();
        let offset = self.editor.cursor().get();
        for entry in self.editor.annotations().entries().iter().rev() {
            if entry.anchor.offset == Some(offset)
                && entry
                    .anchor
                    .resolve(self.editor.document().len(), self.editor.executable())
                    .is_some()
            {
                let text = |text: &str| format!("{}{}", owner_prefix(entry), escaped_text(text));
                match &entry.value {
                    AnnotationValue::Name(name) if notes.name.is_none() => {
                        notes.name = Some(text(name));
                        notes.owned_name = entry.owner.is_some();
                    }
                    AnnotationValue::Comment(comment) if notes.comment.is_none() => {
                        notes.comment = Some(text(comment));
                    }
                    _ => {}
                }
            }
            if notes.name.is_some() && notes.comment.is_some() {
                break;
            }
        }
        notes.name = notes.name.or(export);
        if self.editor.is_editing() {
            return notes;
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
        let comment = notes.comment.as_ref().map(|text| format!("; {text}"));
        let lines: Vec<&str> = [notes.name.as_deref(), comment.as_deref()]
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
    /// An extension supplied the name.
    owned_name: bool,
    comment: Option<String>,
    mark: Option<String>,
}

impl CursorNotes {
    /// Drop what Decode shows on the rows themselves. As in HIEW, a name
    /// inside an instruction has no place on the screen. The bottom row keeps
    /// only what an extension added.
    pub(super) fn drop_code_rows(&mut self) {
        self.comment = None;
        self.name = self.name.take().filter(|_| self.owned_name);
    }

    /// Hex displays its name and comment over the document.
    pub(super) fn status_line(&self, hex: bool) -> Option<Line<'_>> {
        if hex {
            return self.mark.as_deref().map(Line::from);
        }
        let mut spans = Vec::new();
        if let Some(name) = self.name.as_deref() {
            spans.push(Span::raw(name));
        }
        if let Some(comment) = self.comment.as_deref() {
            spans.push(Span::raw(if spans.is_empty() { "; " } else { "  ; " }));
            spans.push(Span::raw(comment));
        }
        if let Some(mark) = self.mark.as_deref() {
            if !spans.is_empty() {
                spans.push(Span::raw("  "));
            }
            spans.push(Span::raw(mark));
        }
        (!spans.is_empty()).then(|| Line::from(spans))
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
/// The 23 by 5 distance prompt of F6 and of F12 Import.
fn render_distance(frame: &mut Frame<'_>, area: Rect, title: &str, input: &Field<char>) {
    let body =
        dimmed_dialog_layout(frame, area, 23, 5, Line::from(title).centered(), PANEL).content;
    render_prompt_field(frame, body, input);
}

/// HIEW 8.63 keeps the typed path of F10 and F11 in a green box three rows
/// above the red message of a failure.
fn render_file_box(frame: &mut Frame<'_>, area: Rect, path: &str) {
    let style = Style::new().fg(Color::LightYellow).bg(Color::Green);
    let length = u16::try_from(path.chars().count()).unwrap_or(u16::MAX);
    let mut surface = popup(area, length.saturating_add(16), 5);
    surface.y = surface.y.saturating_sub(3).max(area.y);
    let body = dimmed_dialog_at(frame, area, surface, "", style).content;
    frame.render_widget(Paragraph::new(path).centered().style(style), row(body, 0));
}

/// The report lines that fit on a screen of this height.
fn report_room(height: u16) -> usize {
    usize::from(height.saturating_sub(8).max(1))
}

/// The first line, the number of lines shown and the number below them for
/// a report of `len` lines in `room` rows. The last row counts the lines
/// below, as in HIEW 8.63, unless the rest fits.
fn report_window(len: usize, room: usize, top: usize) -> (usize, usize, usize) {
    if len <= room {
        return (0, len, 0);
    }
    let top = top.min(len - room);
    if top == len - room {
        (top, room, 0)
    } else {
        let shown = room - 1;
        (top, shown, len - top - shown)
    }
}

/// The lines that F12 Import skipped, in a window eight columns narrower than
/// the screen. When they do not fit, the last row counts the lines below the
/// shown ones and the bottom frame shows the range (H22-16).
fn render_import_report(frame: &mut Frame<'_>, area: Rect, report: &[String], top: usize) {
    let room = report_room(area.height);
    let (top, shown, below) = report_window(report.len(), room, top);
    let mut lines: Vec<String> = report[top..top + shown]
        .iter()
        .map(|line| escaped_text(line))
        .collect();
    if below != 0 {
        lines.push(format!("...and more ({below})..."));
    }
    let height = u16::try_from(lines.len())
        .unwrap_or(u16::MAX)
        .saturating_add(4);
    let mut surface = popup(area, area.width.saturating_sub(8), height);
    // HIEW 8.63 puts the odd spare row above the window.
    if !area.height.saturating_sub(surface.height).is_multiple_of(2)
        && surface.bottom() < area.bottom()
    {
        surface.y += 1;
    }
    let body = dimmed_dialog_at(frame, area, surface, "", PANEL).content;
    for (index, text) in lines.iter().enumerate() {
        let index = u16::try_from(index).unwrap_or(u16::MAX);
        if index < body.height {
            let line = row(body, index).inner(ratatui::layout::Margin::new(1, 0));
            frame.render_widget(Paragraph::new(text.as_str()).style(PANEL), line);
        }
    }
    if report.len() > room {
        let range = format!(" {}-{} of {} ", top + 1, top + shown, report.len());
        let frame_row = Rect::new(body.x, body.bottom(), body.width, 1).intersection(area);
        if !frame_row.is_empty() {
            frame.render_widget(Paragraph::new(range).centered().style(PANEL), frame_row);
        }
    }
}

/// HIEW 8.63's question before Shift+F12 replaces a file.
fn render_overwrite_menu(frame: &mut Frame<'_>, area: Rect, cancel: bool) {
    let body = centered_offset_menu(frame, area, 31, 6, Line::from(" File already exists... "))
        .content
        .inner(ratatui::layout::Margin::new(1, 0));
    for (index, (item, chosen)) in [("Overwrite", !cancel), ("Cancel", cancel)]
        .into_iter()
        .enumerate()
    {
        let style = if chosen {
            FOCUSED_ROW
        } else {
            HEADER.fg(Color::Blue)
        };
        frame.render_widget(
            Paragraph::new(item).centered().style(style),
            row(body, index as u16),
        );
    }
}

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
/// The first shown row of a page that keeps `selected` in view.
fn shown_top(selected: usize, top: usize, page: usize) -> usize {
    if selected < top {
        selected
    } else if selected >= top + page {
        selected + 1 - page
    } else {
        top
    }
}

/// The first row whose text starts with the letters, or else the first one
/// where a name of the file does.
fn first_match(rows: &[NameRow], prefix: &str) -> Option<usize> {
    let starts = |text: &str| {
        let mut text = text.chars();
        prefix
            .chars()
            .all(|c| text.next().is_some_and(|t| t.eq_ignore_ascii_case(&c)))
    };
    rows.iter().position(|row| starts(&row.text)).or_else(|| {
        rows.iter()
            .position(|row| row.file_names.iter().any(|name| starts(&name.text)))
    })
}

/// A signed hexadecimal distance, such as `+0`, `2` or `-10`.
/// A distance as HIEW 8.63 reads it: hexadecimal, or decimal with a `t`
/// after the digits, with an optional sign.
fn parse_distance(text: &str) -> Option<i64> {
    let text = text.trim();
    let (negative, digits) = match text.strip_prefix('-') {
        Some(digits) => (true, digits),
        None => (false, text.strip_prefix('+').unwrap_or(text)),
    };
    let (digits, radix) = match digits.strip_suffix(['t', 'T']) {
        Some(decimal) => (decimal, 10),
        None => (digits, 16),
    };
    if digits.is_empty() || !digits.chars().all(|c| c.is_digit(radix)) {
        return None;
    }
    let magnitude = u64::from_str_radix(digits, radix).ok()?;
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

impl Ui<FileSource> {
    fn set_names_window(&mut self, window: Option<ListPrompt>) {
        match &mut self.dialog {
            Some(Dialog::Annotations(panel @ Panel::List { .. })) => panel.set_prompt(window),
            _ => {
                let mut panel = Panel::list(0);
                panel.set_prompt(window);
                self.dialog = Some(Dialog::Annotations(panel));
            }
        }
    }

    fn take_names_window(&mut self) -> Option<ListPrompt> {
        match &mut self.dialog {
            Some(Dialog::Annotations(panel)) => panel.take_prompt(),
            _ => None,
        }
    }

    /// Carries out Enter in the path prompt of a Names file key. `read` holds
    /// the file that F10 and F12 read.
    pub(super) fn names_file(
        &mut self,
        request: Request,
        read: Option<Result<Vec<u8>, hiewbie::file::SaveError>>,
    ) {
        use hiewbie::file::{SaveError, name_transfer as files};
        use hiewbie_core::annotations::name_transfer::{
            NameFormat, parse, parse_linker_map, parse_namet_report,
        };
        let typed = request.typed.clone();
        let window = match (request.transfer, read) {
            (Transfer::Load, Some(read)) => {
                let failure = |message: String| ListPrompt::FileError {
                    typed: Some(typed.clone()),
                    message,
                };
                match read {
                    Err(_) => Some(failure("Couldn't open file".into())),
                    Ok(bytes) => match parse(&bytes, NameFormat::BinaryNames) {
                        Err(_) => Some(failure("Invalid data".into())),
                        Ok(names) => match self.load_names(names) {
                            Ok(()) => {
                                self.keep_names_file(&request.path);
                                None
                            }
                            Err(message) => Some(failure(message)),
                        },
                    },
                }
            }
            (Transfer::Import, Some(read)) => match read {
                Err(_) => Some(ListPrompt::Message(format!("Couldn't open file {typed}"))),
                Ok(bytes) => match files::map_format(&request.path) {
                    Some(_) => {
                        let preview = parse_linker_map(&bytes)
                            .map_err(|error| error.to_string())
                            .and_then(|names| {
                                self.editor
                                    .document()
                                    .source()
                                    .check_unchanged()
                                    .map_err(|error| error.to_string())?;
                                self.editor.preview_name_transfer(names)
                            });
                        match preview {
                            Ok(preview) => {
                                let panel = super::name_transfer::Panel::review(preview);
                                self.dialog = Some(Dialog::NameTransfer(Box::new(panel)));
                                return;
                            }
                            Err(error) => Some(ListPrompt::Message(error)),
                        }
                    }
                    None => Some(match parse_namet_report(&bytes) {
                        Ok(names) => ListPrompt::ImportShift {
                            input: ListPrompt::distance(),
                            names: Box::new(names),
                        },
                        Err(error) => ListPrompt::Message(error.to_string()),
                    }),
                },
            },
            (Transfer::Store, _) => {
                let written = self
                    .editor
                    .export_names(NameFormat::BinaryNames)
                    .and_then(|bytes| {
                        files::write_names(
                            self.editor.document().source(),
                            &request.path,
                            &bytes,
                            true,
                        )
                        .map_err(|error| match error {
                            SaveError::Io(_) => "Couldn't create/open file".into(),
                            error => error.to_string(),
                        })
                    });
                match written {
                    Err(message) => Some(ListPrompt::FileError {
                        typed: Some(typed),
                        message,
                    }),
                    Ok(()) => {
                        self.keep_names_file(&request.path);
                        self.names_stored();
                        if request.then_clear {
                            self.clear_names().err().map(ListPrompt::Message)
                        } else {
                            None
                        }
                    }
                }
            }
            (Transfer::Export, _) => {
                let exists = std::fs::symlink_metadata(&request.path).is_ok();
                if exists && !request.replace {
                    Some(ListPrompt::Overwrite {
                        request,
                        cancel: false,
                    })
                } else {
                    let format = files::map_format(&request.path).unwrap_or(NameFormat::Namet);
                    self.editor
                        .export_names(format)
                        .and_then(|bytes| {
                            files::write_names(
                                self.editor.document().source(),
                                &request.path,
                                &bytes,
                                request.replace,
                            )
                            .map_err(|error| match error {
                                SaveError::Io(_) => "Couldn't open file".into(),
                                error => error.to_string(),
                            })
                        })
                        .err()
                        .map(ListPrompt::Message)
                }
            }
            (Transfer::Load | Transfer::Import, None) => None,
        };
        self.set_names_window(window);
    }

    /// Remembers the Names file of F10 Load or F11 Store for the sidecar.
    fn keep_names_file(&mut self, path: &std::path::Path) {
        self.annotation_visit.names_file = storage::names_file(&self.source_path, path);
    }

    /// F10 Load replaces the names and comments, and keeps the color marks.
    fn load_names(&mut self, names: ImportedNames) -> Result<(), String> {
        use hiewbie_core::annotations::name_transfer::ImportChoice;
        self.editor
            .document()
            .source()
            .check_unchanged()
            .map_err(|error| error.to_string())?;
        let preview = self.editor.preview_name_transfer(names)?;
        let changed = if preview.rows().len() == 0 {
            self.editor
                .clear_annotation_texts()
                .map_err(|error| error.to_string())?
                != 0
        } else {
            self.editor
                .apply_name_transfer(&preview, ImportChoice::Replace)
                .map_err(|error| error.to_string())?
        };
        self.annotation_visit.dirty |= changed;
        self.names_stored();
        Ok(())
    }

    /// The Shift offsets of F12 Import: move the records, then report the
    /// lines that the import skips and count the rest.
    pub(super) fn import_names(&mut self, delta: i64) {
        let Some(ListPrompt::ImportShift { mut names, .. }) = self.take_names_window() else {
            return;
        };
        let preview = names
            .shift(delta)
            .map_err(|error| error.to_string())
            .and_then(|()| {
                self.editor
                    .document()
                    .source()
                    .check_unchanged()
                    .map_err(|error| error.to_string())?;
                self.editor.preview_name_transfer(*names)
            });
        let window = match preview {
            Err(error) => Some(ListPrompt::Message(error)),
            Ok(preview) => {
                use hiewbie_core::annotations::name_transfer::ImportProblemKind;
                let report: Vec<String> = preview
                    .report()
                    .into_iter()
                    .map(|problem| {
                        let kind = match problem.kind {
                            ImportProblemKind::Syntax => "Syntax",
                            ImportProblemKind::Collision => "Collision",
                        };
                        format!("{kind} on line {}: {}", problem.line, problem.text)
                    })
                    .collect();
                let count = preview.kept_count();
                (count != 0 || !report.is_empty()).then(|| ListPrompt::Imported {
                    report: (!report.is_empty()).then_some(report),
                    top: 0,
                    preview: Box::new(preview),
                    count,
                })
            }
        };
        self.set_names_window(window);
    }

    /// Adds the records of F12 Import when its count closes.
    pub(super) fn keep_imported_names(&mut self) {
        use hiewbie_core::annotations::name_transfer::ImportChoice;
        let selected = self.selected_entry();
        let Some(ListPrompt::Imported { preview, .. }) = self.take_names_window() else {
            return;
        };
        let result = self
            .editor
            .document()
            .source()
            .check_unchanged()
            .map_err(|error| error.to_string())
            .and_then(|_| {
                self.editor
                    .apply_name_transfer(&preview, ImportChoice::Keep)
                    .map_err(|error| error.to_string())
            });
        match result {
            Ok(changed) => {
                self.annotation_visit.dirty |= changed;
                self.keep_selected_entry(selected);
            }
            Err(error) => self.set_names_window(Some(ListPrompt::Message(error))),
        }
    }

    /// Proposes the Names file of the sidecar in F10 and F11. Nothing is read
    /// from it, and a missing file is reported by F10.
    pub(super) fn restore_names_file(&mut self, names: Option<storage::NamesFile>) {
        let path = names
            .as_ref()
            .and_then(|names| storage::names_path(&self.source_path, names));
        self.names_view.paths[Transfer::Load.memory()] =
            path.and_then(|path| path.to_str().map(str::to_owned));
        self.annotation_visit.names_file.clone_from(&names);
        self.annotation_visit.saved_names_file = names;
    }

    /// The file beside the document to import names from now: HIEW's
    /// `<file>.names`, or else the linker map `<file>.map` of a PE file.
    /// Asking opens the question and returns `None`; the answer comes back
    /// as `UiAction::ImportSiblingNames`.
    pub(super) fn offer_sibling_names(&mut self) -> Option<std::path::PathBuf> {
        use crate::settings::AutoloadNames;
        let source = self.editor.document().source();
        let device = source.device_capabilities().is_some();
        let document = source.path().to_path_buf();
        for (extension, mode) in [("names", self.autoload_names), ("map", self.autoload_map)] {
            let import = |path| (mode != AutoloadNames::Never).then_some(path);
            let Some(path) = sibling_file(&document, extension, device).and_then(import) else {
                continue;
            };
            if is_map(&path) && !self.is_pe() {
                continue;
            }
            if mode == AutoloadNames::Always {
                return Some(path);
            }
            // An open-time alert keeps the screen; the question waits for the
            // next visit.
            if self.dialog.is_none() {
                self.dialog = Some(Dialog::Annotations(Panel::Sibling { path }));
            }
            return None;
        }
        None
    }

    /// Whether the document has a PE signature. The offer comes before the
    /// analysis of the document.
    fn is_pe(&mut self) -> bool {
        let document = self.editor.document_mut();
        let mut read = |offset: u64, bytes: &mut [u8]| {
            document
                .read_source_at(FileOffset::new(offset), bytes)
                .is_ok_and(|count| count == bytes.len())
        };
        let (mut dos, mut signature) = ([0; 64], [0; 4]);
        read(0, &mut dos)
            && dos.starts_with(b"MZ")
            && read(
                u32::from_le_bytes([dos[60], dos[61], dos[62], dos[63]]).into(),
                &mut signature,
            )
            && signature == *b"PE\0\0"
    }

    /// Replaces the names and comments with the bytes of a sibling `.names`
    /// file and counts them.
    pub(super) fn load_sibling_names(
        &mut self,
        read: Result<Vec<u8>, hiewbie::file::SaveError>,
    ) -> Result<usize, String> {
        use hiewbie_core::annotations::name_transfer::{NameFormat, parse};
        let bytes = read.map_err(|_| "Couldn't open file".to_owned())?;
        let names =
            parse(&bytes, NameFormat::BinaryNames).map_err(|_| "Invalid data".to_owned())?;
        self.load_names(names)?;
        Ok(texts(self.editor.annotations()).len())
    }

    /// Adds the names of a sibling linker map. Returns how many it added and
    /// how many rows it left out. Nobody reviews this import, so a map of
    /// another build is refused, and a shared address takes its first name.
    pub(super) fn load_sibling_map(
        &mut self,
        read: Result<Vec<u8>, hiewbie::file::SaveError>,
    ) -> Result<(usize, usize), String> {
        use hiewbie_core::annotations::name_transfer::{ImportChoice, parse_linker_map};
        let bytes = read.map_err(|_| "Couldn't open file".to_owned())?;
        let names = parse_linker_map(&bytes).map_err(|error| error.to_string())?;
        self.editor
            .document()
            .source()
            .check_unchanged()
            .map_err(|error| error.to_string())?;
        let mut preview = self.editor.preview_name_transfer(names)?;
        if preview.is_other_build() {
            return Err("The map is from another build of this file".into());
        }
        preview.select_first_aliases();
        let changed = self
            .editor
            .apply_name_transfer(&preview, ImportChoice::Keep)
            .map_err(|error| error.to_string())?;
        self.annotation_visit.dirty |= changed;
        self.names_stored();
        Ok((
            preview.kept_count() + preview.selected_alias_count(),
            preview.skipped_map_names().len() - preview.selected_alias_count(),
        ))
    }

    /// The entry selected in Names, by its ID.
    fn selected_entry(&self) -> Option<u64> {
        match &self.dialog {
            Some(Dialog::Annotations(Panel::List { selected, .. })) => {
                self.name_rows().get(*selected).map(|row| row.id)
            }
            _ => None,
        }
    }

    /// HIEW 8.63 keeps the selection on the same entry when an import adds
    /// rows before it.
    fn keep_selected_entry(&mut self, id: Option<u64>) {
        let Some(index) = id.and_then(|id| self.name_rows().iter().position(|row| row.id == id))
        else {
            return;
        };
        if let Some(Dialog::Annotations(Panel::List { selected, .. })) = &mut self.dialog {
            *selected = index;
        }
    }
}

pub(super) fn load(
    ui: &mut Ui<FileSource>,
    terminal: &mut ratatui::Terminal<super::EditorBackend<impl Write>>,
    guard: &mut super::TerminalGuard,
    deferred: &mut super::save::DeferredInputs,
) -> io::Result<()> {
    ui.annotation_visit.checked = true;
    let source = ui.editor.document().source();
    let path = storage::sidecar_path(source.path());
    match std::fs::symlink_metadata(path) {
        Err(error) if error.kind() == io::ErrorKind::NotFound => {
            return offer_sibling_names(ui, terminal, guard, deferred);
        }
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
                names_file,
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
                ui.restore_names_file(names_file);
            }
            if let Err(error) = ui.editor.replace_annotations(annotations) {
                ui.notice(error.to_string());
            }
            ui.names_stored();
        }
        None => ui.notice("Annotation verification canceled. Reopen to load the sidecar."),
        Some(Ok(None)) => {}
        Some(Err(error)) => ui.notice(format!("Annotation sidecar ignored: {error}")),
    }
    Ok(())
}

/// A file beside a document with another extension, unless that is the
/// document or the document is a device.
pub(super) fn sibling_file(
    document: &std::path::Path,
    extension: &str,
    device: bool,
) -> Option<std::path::PathBuf> {
    let path = document.with_extension(extension);
    (!device
        && path != document
        && std::fs::symlink_metadata(&path).is_ok_and(|metadata| metadata.is_file()))
    .then_some(path)
}

/// Whether a sibling file is the linker map.
fn is_map(path: &std::path::Path) -> bool {
    path.extension().is_some_and(|extension| extension == "map")
}

/// H22-17: a document without a sidecar imports `<file>.names`, asks about
/// it, or leaves it, as the profile says. A linker map does the same.
fn offer_sibling_names(
    ui: &mut Ui<FileSource>,
    terminal: &mut ratatui::Terminal<super::EditorBackend<impl Write>>,
    guard: &mut super::TerminalGuard,
    deferred: &mut super::save::DeferredInputs,
) -> io::Result<()> {
    match ui.offer_sibling_names() {
        Some(path) => import_sibling_names(ui, terminal, guard, deferred, &path),
        None => Ok(()),
    }
}

/// Replaces the names and comments with a sibling `.names` file, or adds the
/// names of a sibling linker map, and keeps them in the sidecar. The sibling
/// file stays as it is.
pub(super) fn import_sibling_names(
    ui: &mut Ui<FileSource>,
    terminal: &mut ratatui::Terminal<super::EditorBackend<impl Write>>,
    guard: &mut super::TerminalGuard,
    deferred: &mut super::save::DeferredInputs,
    path: &std::path::Path,
) -> io::Result<()> {
    // The notice escapes the name.
    let file = path
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_default();
    let read = super::prepare_file(
        terminal,
        guard,
        super::render::FilePreparation::Names,
        None,
        || hiewbie::file::name_transfer::read_names_file(path),
    )?;
    let loaded = if is_map(path) {
        ui.load_sibling_map(read)
    } else {
        ui.load_sibling_names(read).map(|count| (count, 0))
    };
    let (count, left) = match loaded {
        Ok(loaded) => loaded,
        Err(error) => {
            ui.notice(format!("{file}: {error}"));
            return Ok(());
        }
    };
    let file = if left == 0 {
        file
    } else {
        format!("{file}, {left} left out")
    };
    match save(ui, terminal, guard, deferred)? {
        Ok(()) => ui.notice(format!("{count} names are imported from {file}")),
        Err(error) => ui.notice(format!(
            "{count} names are imported from {file} but not saved: {error}"
        )),
    }
    Ok(())
}

pub(super) fn save(
    ui: &mut Ui<FileSource>,
    terminal: &mut ratatui::Terminal<super::EditorBackend<impl Write>>,
    guard: &mut super::TerminalGuard,
    deferred: &mut super::save::DeferredInputs,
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
        names_file: ui.annotation_visit.names_file.clone(),
    };
    let result = storage::save(source, &ui.annotation_visit.stamp, revision, &metadata);
    Ok(match result {
        Ok(publication) => {
            ui.annotation_visit.stamp = publication.stamp;
            ui.annotation_visit.dirty = false;
            ui.annotation_visit.saved_names_file = metadata.names_file;
            publication.sync_error.map_or(Ok(()), |error| {
                Err(format!(
                    "Sidecar was replaced, but directory sync failed: {error}"
                ))
            })
        }
        Err(error) => Err(error.to_string()),
    })
}

pub(super) fn revision_work<T: Send>(
    terminal: &mut ratatui::Terminal<super::EditorBackend<impl Write>>,
    guard: &mut super::TerminalGuard,
    deferred: &mut super::save::DeferredInputs,
    operation: impl FnOnce(&dyn Fn() -> bool) -> io::Result<T> + Send,
) -> io::Result<Option<io::Result<T>>> {
    use super::render::{FilePreparation, render_file_preparation};
    let resumed = std::cell::Cell::new(false);
    guard.set_input_caret(None)?;
    terminal
        .draw(|frame| render_file_preparation(frame, None, FilePreparation::Annotations, false))?;
    let result = super::save::prepare_cancellable_with_events(
        |canceled| operation(&|| canceled.load(std::sync::atomic::Ordering::Acquire)),
        |timeout| guard.poll_worker_input(timeout, &resumed),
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
