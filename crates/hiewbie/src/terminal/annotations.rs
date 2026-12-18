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

use super::field::{Field, check_paste};
use super::help::{Help, HelpTopic};
use super::modal_keys::{self, Bar, Binding, HELP_KEYS};
use super::name_transfer::{self, Direction};
use super::render::{
    ACTIVE_SEARCH_FIELD, FOCUSED_ROW, HEADER, PANEL, centered_table, dialog_surface_layout,
    dos_style, palette_surface, render_edit_field, row,
};
use super::text_encoding::HexTable;
use super::{Dialog, Ui, UiAction, escaped_text, is_control_char, unsafe_terminal_character};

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
}

pub(super) enum Panel {
    List {
        selected: usize,
        message: String,
        help: Option<Help>,
    },
    Text {
        kind: TextAnnotation,
        domain: AnnotationDomain,
        id: Option<u64>,
        input: Field<char>,
        list: Option<usize>,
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

impl Panel {
    pub(super) fn list(selected: usize, message: impl Into<String>) -> Self {
        Self::List {
            selected,
            message: message.into(),
            help: None,
        }
    }

    pub(super) fn has_caret(&self) -> bool {
        matches!(self, Self::Text { help: None, .. })
    }

    pub(super) fn paste_limit(&self) -> Option<usize> {
        self.has_caret().then_some(MAX_ANNOTATION_TEXT)
    }

    pub(super) fn paste(&mut self, data: Result<&str, &'static str>) {
        if let Self::Text {
            input,
            error,
            help: None,
            ..
        } = self
        {
            *error = data
                .and_then(|text| {
                    check_paste(text, MAX_ANNOTATION_TEXT)?;
                    input.put_text(text, MAX_ANNOTATION_TEXT)
                })
                .err()
                .unwrap_or_default()
                .into();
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

#[derive(Clone, Copy)]
enum ListAction {
    Help,
    Save,
    Bookmarks,
    Reconcile,
    Edit,
    Transfer(Direction),
}

const DOMAIN: Binding<()> =
    Binding::new(2, "Domain", ()).documented("Cycle file, virtual, and slice addresses");
const TEXT_KEYS: &[Binding<()>] = &[Binding::help_key(()), DOMAIN];

impl<S: ByteSource> Ui<S> {
    pub(super) fn open_annotations(&mut self, dialog: AnnotationDialog) {
        self.dialog = Some(Dialog::Annotations(match dialog {
            AnnotationDialog::List => Panel::list(0, ""),
            AnnotationDialog::Text(kind) => self.annotation_text_panel(kind, None, None),
            AnnotationDialog::Color => Panel::Color {
                attribute: self.mark_attribute,
                help: None,
            },
        }));
    }

    fn annotation_text_panel(
        &self,
        kind: TextAnnotation,
        id: Option<u64>,
        list: Option<usize>,
    ) -> Panel {
        let saved = self.editor.annotations().entries().iter().find(|entry| {
            if let Some(id) = id {
                return id == entry.id;
            }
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
            list,
            error: String::new(),
            help: None,
        }
    }

    fn annotation_bindings(&self, selected: usize) -> [Binding<ListAction>; 7] {
        let entries = self.editor.annotations().entries();
        let editable = entries
            .get(selected.min(entries.len().saturating_sub(1)))
            .is_some_and(|entry| {
                matches!(
                    entry.value,
                    AnnotationValue::Name(_) | AnnotationValue::Comment(_)
                )
            });
        let stale = self.annotation_visit.is_stale();
        let transfer_unavailable = "Reconcile the current sidecar before transferring names";
        [
            Binding::help_key(ListAction::Help),
            Binding::new(2, "Save", ListAction::Save).documented("Save the annotation sidecar"),
            Binding::new(3, "Bkmark", ListAction::Bookmarks)
                .documented("Toggle bookmark persistence for this file"),
            Binding::new(4, "Recon", ListAction::Reconcile)
                .documented("Review reconciliation of the stale sidecar")
                .disabled_if(!stale, "The sidecar is current"),
            Binding::new(5, "Edit", ListAction::Edit)
                .documented("Edit the selected name or comment")
                .disabled_if(!editable, "Select a name or comment to edit"),
            Binding::new(12, "Import", ListAction::Transfer(Direction::Import))
                .documented("Open a Names or linker map file for review")
                .disabled_if(stale, transfer_unavailable),
            Binding::new(12, "Export", ListAction::Transfer(Direction::Export))
                .modified(KeyModifiers::SHIFT)
                .documented("Open the Names export path")
                .disabled_if(stale, transfer_unavailable),
        ]
    }

    pub(super) fn render_annotation_functions(
        &self,
        frame: &mut Frame<'_>,
        area: Rect,
        panel: &Panel,
    ) {
        match panel {
            Panel::List { selected, .. } => {
                let modifiers = self
                    .held_modifiers
                    .intersection(KeyModifiers::SHIFT | KeyModifiers::CONTROL | KeyModifiers::ALT);
                modal_keys::render_layer(
                    frame,
                    area,
                    &self.annotation_bindings(*selected),
                    Bar::Wide,
                    modifiers,
                );
            }
            // HIEW 8.63 leaves every slot blank under its name prompt.
            Panel::Text {
                kind: TextAnnotation::Name,
                ..
            } => modal_keys::render(frame, area, &[] as &[Binding<()>], Bar::Wide),
            Panel::Text { id, .. } => {
                let keys = if id.is_none() { TEXT_KEYS } else { HELP_KEYS };
                modal_keys::render(frame, area, keys, Bar::Wide);
            }
            _ => modal_keys::render(frame, area, &[] as &[Binding<()>], Bar::Wide),
        }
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
        match &mut panel {
            Panel::List {
                selected,
                message,
                help,
            } => {
                if cancel {
                    return UiAction::Continue;
                }
                let entries = self.editor.annotations().entries();
                let last = entries.len().saturating_sub(1);
                *selected = (*selected).min(last);
                let current = entries.get(*selected);
                let bindings = self.annotation_bindings(*selected);
                match (key.code, key.modifiers) {
                    (KeyCode::Up, KeyModifiers::NONE) => *selected = selected.saturating_sub(1),
                    (KeyCode::Down, KeyModifiers::NONE) => *selected = (*selected + 1).min(last),
                    (KeyCode::PageUp, KeyModifiers::NONE) => *selected = selected.saturating_sub(8),
                    (KeyCode::PageDown, KeyModifiers::NONE) => {
                        *selected = (*selected + 8).min(last)
                    }
                    (KeyCode::Home, KeyModifiers::NONE) => *selected = 0,
                    (KeyCode::End, KeyModifiers::NONE) => *selected = last,
                    (KeyCode::Enter, KeyModifiers::NONE) => {
                        if let Some(entry) = current {
                            match self.dispatch_checked(Command::GotoAnnotation(entry.id)) {
                                Ok(_) => {
                                    self.top = self.editor.cursor().get();
                                    self.hex_unaligned = false;
                                    return UiAction::Continue;
                                }
                                Err(error) => *message = error.to_string(),
                            }
                        }
                    }
                    _ if let Some(command) = modal_keys::action(&bindings, key) => match command {
                        Ok(ListAction::Help) => {
                            *help = Some(Help::new(HelpTopic::Names).with_bindings(&bindings));
                        }
                        Ok(ListAction::Transfer(direction)) => {
                            self.dialog = Some(Dialog::NameTransfer(Box::new(
                                name_transfer::Panel::new(direction),
                            )));
                            return UiAction::Continue;
                        }
                        Ok(ListAction::Save) => {
                            self.dialog = Some(Dialog::Annotations(panel));
                            return UiAction::SaveAnnotations;
                        }
                        Ok(ListAction::Bookmarks) => {
                            let enabled = self.editor.persistent_bookmarks().is_none();
                            self.editor.set_bookmark_persistence(enabled);
                            self.annotation_visit.dirty = true;
                        }
                        Ok(ListAction::Reconcile) => {
                            self.dialog = Some(Dialog::Annotations(Panel::Reconcile {
                                selected: *selected,
                            }));
                            return UiAction::Continue;
                        }
                        Ok(ListAction::Edit) => {
                            if let Some(entry) = current {
                                let kind = match entry.value {
                                    AnnotationValue::Name(_) => Some(TextAnnotation::Name),
                                    AnnotationValue::Comment(_) => Some(TextAnnotation::Comment),
                                    AnnotationValue::Color(_) => None,
                                };
                                if let Some(kind) = kind {
                                    self.dialog =
                                        Some(Dialog::Annotations(self.annotation_text_panel(
                                            kind,
                                            Some(entry.id),
                                            Some(*selected),
                                        )));
                                    return UiAction::Continue;
                                }
                            }
                        }
                        Err(reason) => *message = reason.into(),
                    },
                    (KeyCode::Delete | KeyCode::Char('r' | 'R'), KeyModifiers::NONE) => {
                        if let Some(entry) = current {
                            let command = if key.code == KeyCode::Delete {
                                Command::RemoveAnnotation(entry.id)
                            } else {
                                Command::RetargetAnnotation(entry.id)
                            };
                            match self.dispatch_checked(command) {
                                Ok(_) => {
                                    *selected = (*selected).min(
                                        self.editor.annotations().entries().len().saturating_sub(1),
                                    );
                                    message.clear();
                                }
                                Err(error) => *message = error.to_string(),
                            }
                        }
                    }
                    _ => {}
                }
            }
            Panel::Text {
                kind,
                domain,
                id,
                input,
                list,
                error,
                help,
            } => {
                if cancel {
                    self.dialog = list.map(|index| Dialog::Annotations(Panel::list(index, "")));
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
                                let last =
                                    self.editor.annotations().entries().len().saturating_sub(1);
                                self.dialog = list.map(|index| {
                                    Dialog::Annotations(Panel::list(index.min(last), ""))
                                });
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
                    panel = Panel::list(
                        *selected,
                        "Use R to reattach selected entries at the cursor.",
                    );
                } else if cancel || key.code == KeyCode::Char('n') {
                    panel = Panel::list(*selected, "");
                }
            }
            Panel::Leave(action) => {
                if cancel {
                    return UiAction::Continue;
                }
                if key.code == KeyCode::Char('d') && plain {
                    return UiAction::DiscardAnnotations(std::mem::replace(
                        action,
                        Box::new(UiAction::Continue),
                    ));
                }
                if key.code == KeyCode::Char('s') && plain {
                    return UiAction::SaveAnnotationsAndLeave(std::mem::replace(
                        action,
                        Box::new(UiAction::Continue),
                    ));
                }
            }
            _ => {}
        }
        self.dialog = Some(Dialog::Annotations(panel));
        UiAction::Continue
    }

    pub(super) fn render_annotations(
        &self,
        frame: &mut Frame<'_>,
        area: Rect,
        panel: &Panel,
    ) -> Rect {
        let surface = match panel {
            Panel::List { .. } => centered_table(
                frame,
                area,
                area.width.saturating_sub(8).max(36),
                area.height.saturating_sub(4).max(10),
                Line::from(" Names and comments ").centered(),
                Line::from(" F1 Help   Esc Close ").centered(),
            ),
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
                selected, message, ..
            } => {
                let state = if self.annotation_visit.stale {
                    "Stale revision"
                } else if self.annotation_visit.dirty {
                    "Unsaved changes"
                } else {
                    ""
                };
                let policy = if self.editor.persistent_bookmarks().is_some() {
                    "saved"
                } else {
                    "transient"
                };
                let visible = usize::from(body.height.saturating_sub(3).max(1));
                let normal = HEADER.fg(Color::Blue);
                let start = (*selected + 1).saturating_sub(visible);
                let entries = self.editor.annotations().entries();
                if entries.is_empty() {
                    line(frame, 0, "No annotations", normal);
                }
                for (i, entry) in entries.iter().enumerate().skip(start).take(visible) {
                    let anchor = entry.anchor;
                    let prefix = match anchor.domain {
                        AnnotationDomain::File => "FO",
                        AnnotationDomain::Virtual => "VA",
                        AnnotationDomain::Slice => "SL",
                    };
                    let member = anchor
                        .slice
                        .map_or_else(String::new, |slice| format!(" [#{slice}]"));
                    let (kind, value) = match &entry.value {
                        AnnotationValue::Name(text) => (
                            "Name",
                            format!("{}{}", owner_prefix(entry), escaped_text(text)),
                        ),
                        AnnotationValue::Comment(text) => (
                            ";",
                            format!("{}{}", owner_prefix(entry), escaped_text(text)),
                        ),
                        AnnotationValue::Color(color) => {
                            ("", format!("{}  length {:X}", color.label(), anchor.length))
                        }
                    };
                    let stale = if self.editor.annotation_range(entry.id).is_none() {
                        " Stale"
                    } else {
                        ""
                    };
                    let style = if i == *selected { FOCUSED_ROW } else { normal };
                    let label = format!("{prefix} {:X}{member}{stale}  {kind}", anchor.address);
                    line(
                        frame,
                        (i - start) as u16,
                        &format!("{label:>10} {value}"),
                        style,
                    );
                }
                let last = visible as u16;
                line(
                    frame,
                    last,
                    &format!("Bookmarks {policy}    {state}"),
                    HEADER,
                );
                line(
                    frame,
                    last.saturating_add(1),
                    &escaped_text(message),
                    HEADER,
                );
                line(
                    frame,
                    last.saturating_add(2),
                    "Enter Go   Del Remove   R Reattach",
                    HEADER,
                );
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
        if let Some(Dialog::Annotations(Panel::List {
            message: status, ..
        })) = &mut self.dialog
        {
            *status = message;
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
                ui.notice("Stale annotations. Open Names with F12 in Hex or Decode to reconcile.");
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
        return Ok(Err("Use F12 then F4 to reconcile the stale sidecar".into()));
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
